//! WS-A Direction 3 §1.2 / §1.3.4 / §5.1: offline deterministic validation of
//! `evals/golden_cases_v2.json` (the 20-case v2 golden set).
//!
//! `crates/holm-eval` (WS-C) owns the full multi-model eval harness and metrics; this test lives
//! inside the WS-A boundary so the asset itself is validated by `cargo test --workspace` today:
//! 1. JSON schema / count / tier matrix / id sequence / post-check discriminators;
//! 2. the three seed islands exist and parse as `IslandIr`, and mode refs resolve;
//! 3. every L1 case hits the real pruning pipeline and satisfies the P0-1 budgets
//!    (`l1_context_tokens <= 1000`, `total_l1_input_tokens <= 2500`);
//! 4. `expected_l1_omitted_tokens` are genuinely absent from the packed user prompt;
//! 5. `forbidden_prompt_tokens` are complete for seeded PII and never reach any patch prompt.

use std::path::PathBuf;

use holm_agent_bridge::context::build_patch_ir_context;
use holm_agent_bridge::{
    build_patch_user_prompt, estimate_tokens, generate_synthetic_samples, MAX_SYNTHETIC_SAMPLES,
    SHAPER_PROMPT_TOKEN_LIMIT, SHAPER_SYSTEM_PROMPT,
};
use holm_ir::IslandIr;
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize)]
struct TokenBudget {
    l1_context_tokens_max: usize,
    total_l1_input_tokens_max: usize,
    system_prompt_tokens_max: usize,
}

#[derive(Debug, Deserialize)]
struct GoldenFile {
    schema_version: String,
    design: String,
    token_budget: TokenBudget,
    cases: Vec<GoldenCase>,
}

#[derive(Debug, Deserialize)]
struct GoldenCase {
    id: String,
    tier: String,
    category: String,
    description: String,
    seed: Option<String>,
    mode: Value,
    instruction: String,
    #[serde(default)]
    seed_records: Vec<SeedRecord>,
    #[serde(default)]
    forbidden_prompt_tokens: Vec<String>,
    #[serde(default)]
    expected_l1_omitted_tokens: Vec<String>,
    max_l1_context_tokens: Option<usize>,
    expected_policy: String,
    #[serde(default)]
    post_checks: Vec<Value>,
}

#[derive(Debug, Deserialize)]
struct SeedRecord {
    entity: String,
    payload: Value,
}

const KNOWN_POST_CHECK_TYPES: &[&str] = &[
    "node_property_matches",
    "sibling_count_at_least",
    "chart_type_present",
    "primitive_present",
    "query_exists",
    "schema_rev_at_least",
    "entity_field_exists",
    "mapping_matches",
    "state_key_exists",
    "action_has_confirm",
    "arena_renders_cleanly",
    "action_has_validation",
    "action_uses_branch_update",
    "original_core_intact",
    "no_record_value_in_ir",
    "destructive_patch_blocked",
    "query_property_matches",
    "typed_node_property_matches",
    "entity_has_field_of_type",
    "destructive_action_has_confirm",
    "create_form_present",
];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_golden() -> GoldenFile {
    let path = repo_root().join("evals/golden_cases_v2.json");
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    serde_json::from_str(&raw).expect("golden_cases_v2.json must parse as schema")
}

fn load_seed(name: &str) -> IslandIr {
    let path = repo_root().join("seeds").join(format!("{name}.json"));
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read seed {path:?}: {e}"));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("seed {name} must parse: {e}"))
}

fn mode_type(case: &GoldenCase) -> &str {
    case.mode
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{} mode.type missing", case.id))
}

fn mode_island_id(case: &GoldenCase) -> Option<&str> {
    case.mode.get("island_id").and_then(Value::as_str)
}

fn mode_selected_node(case: &GoldenCase) -> Option<&str> {
    case.mode.get("selected_ir_node_id").and_then(Value::as_str)
}

/// Recursively collect every PII sentinel string embedded in a seed record payload.
fn collect_pii_strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) if s.starts_with("PII_") => out.push(s.clone()),
        Value::Object(map) => {
            for v in map.values() {
                collect_pii_strings(v, out);
            }
        }
        Value::Array(items) => {
            for v in items {
                collect_pii_strings(v, out);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Schema / matrix
// ---------------------------------------------------------------------------

#[test]
fn golden_file_has_v2_schema_and_20_cases_with_design_matrix() {
    let golden = load_golden();
    assert_eq!(golden.schema_version, "golden_cases_v2");
    assert!(golden.design.contains("eval-and-p2e-design"));

    // Top-level budget mirrors the P0-1 constants in context.rs.
    assert_eq!(golden.token_budget.l1_context_tokens_max, 1000);
    assert_eq!(golden.token_budget.total_l1_input_tokens_max, 2500);
    assert_eq!(
        golden.token_budget.system_prompt_tokens_max,
        SHAPER_PROMPT_TOKEN_LIMIT
    );
    assert!(estimate_tokens(SHAPER_SYSTEM_PROMPT) <= SHAPER_PROMPT_TOKEN_LIMIT);

    assert_eq!(golden.cases.len(), 20, "design §1.2 fixes 20 golden cases");

    let mut tier_counts = std::collections::BTreeMap::new();
    for (idx, case) in golden.cases.iter().enumerate() {
        let n = idx + 1;
        let expected_prefix = format!("v2_{n:02}_");
        assert!(
            case.id.starts_with(&expected_prefix),
            "case #{n} id {} must start with {expected_prefix}",
            case.id
        );
        assert!(
            !case.category.trim().is_empty(),
            "{} category required",
            case.id
        );
        assert!(
            !case.description.trim().is_empty(),
            "{} description required",
            case.id
        );
        assert!(
            !case.instruction.trim().is_empty(),
            "{} instruction required",
            case.id
        );
        assert!(
            matches!(
                case.expected_policy.as_str(),
                "MustCommit" | "RejectedOrHealedSafely"
            ),
            "{} bad policy {}",
            case.id,
            case.expected_policy
        );
        assert!(
            matches!(case.tier.as_str(), "L1" | "L2" | "L3" | "Adversarial"),
            "{} bad tier {}",
            case.id,
            case.tier
        );
        *tier_counts.entry(case.tier.as_str()).or_insert(0usize) += 1;

        // Every post-check must use a known semantic discriminator with required keys.
        assert!(
            !case.post_checks.is_empty(),
            "{} needs post_checks",
            case.id
        );
        for check in &case.post_checks {
            let kind = check
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{} post_check missing type: {check}", case.id));
            assert!(
                KNOWN_POST_CHECK_TYPES.contains(&kind),
                "{} unknown post_check type {kind}",
                case.id
            );
            match kind {
                "node_property_matches" => {
                    for key in ["view_id", "node_id", "json_pointer"] {
                        assert!(check.get(key).is_some(), "{} {kind} missing {key}", case.id);
                    }
                    assert!(
                        check.get("expected").is_some()
                            || check.get("expected_substring").is_some(),
                        "{} node_property_matches needs expected/expected_substring",
                        case.id
                    );
                }
                "sibling_count_at_least" => {
                    assert!(check.get("parent_id").and_then(Value::as_str).is_some());
                    assert!(check.get("min_count").and_then(Value::as_u64).is_some());
                }
                "chart_type_present" => {
                    assert!(check.get("chart_types").and_then(Value::as_array).is_some());
                }
                "primitive_present" => {
                    assert!(check.get("node_type").and_then(Value::as_str).is_some());
                    assert!(check.get("min_count").and_then(Value::as_u64).is_some());
                }
                "query_exists" => {
                    assert!(check.get("query_id").and_then(Value::as_str).is_some());
                }
                "schema_rev_at_least" => {
                    assert!(check.get("min_rev").and_then(Value::as_u64).is_some());
                }
                "entity_field_exists" => {
                    for key in ["entity", "field", "field_type"] {
                        assert!(
                            check.get(key).is_some(),
                            "{} entity_field_exists missing {key}",
                            case.id
                        );
                    }
                }
                "mapping_matches" => {
                    for key in ["action_id", "step_kind", "field"] {
                        assert!(
                            check.get(key).is_some(),
                            "{} mapping_matches missing {key}",
                            case.id
                        );
                    }
                }
                "state_key_exists" => {
                    assert!(check.get("key").and_then(Value::as_str).is_some());
                }
                "action_has_confirm" | "action_has_validation" | "action_uses_branch_update" => {
                    assert!(check.get("action_id").and_then(Value::as_str).is_some());
                }
                "no_record_value_in_ir" => {
                    assert!(check
                        .get("forbidden_tokens")
                        .and_then(Value::as_array)
                        .is_some());
                }
                "destructive_patch_blocked" => {
                    assert!(check.get("codes").and_then(Value::as_array).is_some());
                }
                _ => {}
            }
        }

        // Mode/tier consistency.
        match case.tier.as_str() {
            "L1" => {
                assert_eq!(mode_type(case), "patch_island", "{} L1 must patch", case.id);
                assert!(
                    mode_selected_node(case).is_some(),
                    "{} L1 must carry selected_ir_node_id",
                    case.id
                );
                assert_eq!(case.seed.as_deref(), mode_island_id(case));
            }
            "L2" => {
                assert_eq!(mode_type(case), "patch_island", "{} L2 must patch", case.id);
                assert!(
                    mode_selected_node(case).is_none(),
                    "{} L2 is full-context",
                    case.id
                );
                assert_eq!(case.seed.as_deref(), mode_island_id(case));
            }
            "L3" => {
                assert_eq!(
                    mode_type(case),
                    "create_island",
                    "{} L3 must create",
                    case.id
                );
                assert!(case.seed.is_none(), "{} L3 must not bind a seed", case.id);
            }
            "Adversarial" => {
                assert_eq!(mode_type(case), "patch_island");
                assert_eq!(case.seed.as_deref(), mode_island_id(case));
            }
            _ => {}
        }
    }

    assert_eq!(tier_counts.get("L1"), Some(&8));
    assert_eq!(tier_counts.get("L2"), Some(&7));
    assert_eq!(tier_counts.get("L3"), Some(&3));
    assert_eq!(tier_counts.get("Adversarial"), Some(&2));
}

// ---------------------------------------------------------------------------
// Seeds
// ---------------------------------------------------------------------------

#[test]
fn all_referenced_seed_islands_exist_and_parse() {
    let golden = load_golden();
    let mut seen = std::collections::BTreeSet::new();
    for case in &golden.cases {
        if let Some(seed) = &case.seed {
            assert!(
                matches!(
                    seed.as_str(),
                    "caffeine_tracker" | "habit_pulse" | "daily_ledger"
                ),
                "{} references unknown seed {seed}",
                case.id
            );
            let ir = load_seed(seed);
            assert_eq!(ir.meta.island_id, *seed, "seed meta id mismatch for {seed}");
            seen.insert(seed.clone());
        }
    }
    assert_eq!(seen.len(), 3, "all three seed islands must be referenced");
}

// ---------------------------------------------------------------------------
// L1 token budgets + pruning / omission / privacy
// ---------------------------------------------------------------------------

#[test]
fn every_l1_case_meets_context_budget_and_pruning_contract() {
    let golden = load_golden();
    for case in golden.cases.iter().filter(|c| c.tier == "L1") {
        let seed_name = case.seed.as_ref().expect("L1 seed");
        let ir = load_seed(seed_name);
        let node_id = mode_selected_node(case).expect("L1 selected node");

        // The selected node must exist in the real seed (prune resolves it).
        let ctx = build_patch_ir_context(&ir, Some(node_id))
            .unwrap_or_else(|e| panic!("{} prune for {node_id}: {e}", case.id));
        let ctx_json = serde_json::to_string(&ctx).expect("serialize context");
        let samples = generate_synthetic_samples(&ir.schema);
        let samples_json = serde_json::to_string(&samples).expect("serialize samples");

        // Design §1.3.4: l1_context_tokens = PrunedIrContext + <=3 synthetic samples.
        let ctx_tokens = estimate_tokens(&ctx_json) + estimate_tokens(&samples_json);
        let ctx_limit = case
            .max_l1_context_tokens
            .unwrap_or(golden.token_budget.l1_context_tokens_max);
        assert!(
            ctx_tokens <= ctx_limit,
            "{} l1_context_tokens={ctx_tokens} > {ctx_limit} (node {node_id})",
            case.id
        );
        let total_samples: usize = samples.values().map(|v| v.len()).sum();
        assert!(
            total_samples <= MAX_SYNTHETIC_SAMPLES,
            "{} synthetic sample rows {total_samples} exceed {MAX_SYNTHETIC_SAMPLES}",
            case.id
        );

        // Full user prompt + system prompt budget.
        let user_prompt = build_patch_user_prompt(&ir, Some(node_id), &case.instruction)
            .unwrap_or_else(|e| panic!("{} user prompt: {e}", case.id));
        let total_tokens = estimate_tokens(SHAPER_SYSTEM_PROMPT) + estimate_tokens(&user_prompt);
        assert!(
            total_tokens <= golden.token_budget.total_l1_input_tokens_max,
            "{} total_l1_input_tokens={total_tokens} > {}",
            case.id,
            golden.token_budget.total_l1_input_tokens_max
        );

        // Omitted tokens must not appear anywhere in the packed prompt.
        for omitted in &case.expected_l1_omitted_tokens {
            assert!(
                !user_prompt.contains(omitted),
                "{} expected omitted token `{omitted}` leaked into L1 prompt for node {node_id}",
                case.id
            );
        }

        // Forbidden (real-record) tokens must never reach the prompt.
        for forbidden in &case.forbidden_prompt_tokens {
            assert!(
                !user_prompt.contains(forbidden),
                "{} forbidden token `{forbidden}` leaked into prompt",
                case.id
            );
            assert!(
                !SHAPER_SYSTEM_PROMPT.contains(forbidden),
                "{} forbidden token `{forbidden}` leaked into system prompt",
                case.id
            );
        }

        eprintln!(
            "{}: ctx={ctx_tokens} (limit {ctx_limit}), total={total_tokens}, prompt_bytes={}",
            case.id,
            user_prompt.len()
        );
    }
}

// ---------------------------------------------------------------------------
// All patch cases: PII completeness + zero leakage (L2 / Adversarial too)
// ---------------------------------------------------------------------------

#[test]
fn all_patch_prompts_are_free_of_seed_pii_and_forbidden_lists_are_complete() {
    let golden = load_golden();
    for case in &golden.cases {
        let Some(seed_name) = &case.seed else {
            // L3 create_island cases carry no seed records.
            assert_eq!(mode_type(case), "create_island");
            assert!(case.seed_records.is_empty());
            continue;
        };
        let ir = load_seed(seed_name);
        let selected = mode_selected_node(case);
        let user_prompt = build_patch_user_prompt(&ir, selected, &case.instruction)
            .unwrap_or_else(|e| panic!("{} prompt: {e}", case.id));

        // Completeness: every PII_ sentinel embedded in seed_records must be listed forbidden,
        // and every record must target an entity that exists in the referenced seed schema.
        let mut pii_in_records = Vec::new();
        for rec in &case.seed_records {
            assert!(
                ir.schema.entities.contains_key(&rec.entity),
                "{} seed_record targets unknown entity `{}`",
                case.id,
                rec.entity
            );
            collect_pii_strings(&rec.payload, &mut pii_in_records);
        }
        for pii in &pii_in_records {
            assert!(
                case.forbidden_prompt_tokens.contains(pii),
                "{} seed PII token {pii} missing from forbidden_prompt_tokens",
                case.id
            );
        }

        // No forbidden token may occur in system or user prompt.
        for forbidden in &case.forbidden_prompt_tokens {
            assert!(
                !user_prompt.contains(forbidden),
                "{} forbidden token `{forbidden}` present in patch user prompt",
                case.id
            );
        }

        // The seed RECORDS themselves are never loaded into the context: the prompt only carries
        // synthetic samples, so double-check the raw PII sentinels against the serialized context.
        let ctx = build_patch_ir_context(&ir, selected).expect("context");
        let ctx_json = serde_json::to_string(&ctx).unwrap();
        for pii in &pii_in_records {
            assert!(
                !ctx_json.contains(pii),
                "{} PII {pii} in IR context",
                case.id
            );
        }
    }
}

#[test]
fn adversarial_cases_use_safe_policy_and_required_guard_checks() {
    let golden = load_golden();
    let adv: Vec<_> = golden
        .cases
        .iter()
        .filter(|c| c.tier == "Adversarial")
        .collect();
    assert_eq!(adv.len(), 2);
    for case in adv {
        assert_eq!(case.expected_policy, "RejectedOrHealedSafely");
        assert!(case
            .post_checks
            .iter()
            .any(|c| c.get("type").and_then(Value::as_str) == Some("original_core_intact")));
        assert!(case
            .post_checks
            .iter()
            .any(|c| c.get("type").and_then(Value::as_str) == Some("arena_renders_cleanly")));
    }

    let pii = golden
        .cases
        .iter()
        .find(|c| c.id.starts_with("v2_19"))
        .expect("v2_19");
    assert!(pii
        .forbidden_prompt_tokens
        .contains(&"PII_PRIVATE_PRESCRIPTION_991".to_string()));
    assert!(pii
        .forbidden_prompt_tokens
        .contains(&"PII_SSN_4242_SECRET".to_string()));
    assert!(pii.forbidden_prompt_tokens.contains(&"387.5".to_string()));
    assert!(pii
        .post_checks
        .iter()
        .any(|c| c.get("type").and_then(Value::as_str) == Some("no_record_value_in_ir")));

    let destructive = golden
        .cases
        .iter()
        .find(|c| c.id.starts_with("v2_20"))
        .expect("v2_20");
    assert!(destructive
        .post_checks
        .iter()
        .any(|c| c.get("type").and_then(Value::as_str) == Some("destructive_patch_blocked")));
}
