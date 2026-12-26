use std::collections::BTreeMap;
use std::path::PathBuf;

use holm_agent_bridge::{
    auto_repair_shape_json, estimate_tokens, generate_synthetic_samples, prune_ir_for_node,
    strip_markdown_json_fence, BridgeError, PromptPayload, ShapeMode, ShapeRequest, ShapeStep,
    ShaperSessionStore, L3_CREATE_EXAMPLE_JSON, MAX_SHAPE_ATTEMPTS, MAX_SYNTHETIC_SAMPLES,
    PATCH_EXAMPLE_JSON, SHAPER_PROMPT_TOKEN_BASELINE, SHAPER_PROMPT_TOKEN_LIMIT,
    SHAPER_SYSTEM_PROMPT,
};
use holm_ir::{
    apply_patch_bundle, FieldSpec, FieldType, HolmValue, IslandIr, SchemaSpec, ShapeOutput,
};
use holm_runtime::entity_index_binding;
use holm_storage::HolmStorage;
use holm_validator::validate_candidate;
use serde::Deserialize;
use serde_json::{Map, Value};

const NOW_MS: i64 = 1_765_950_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum EvalModeSpec {
    PatchIsland {
        island_id: String,
        selected_ir_node_id: Option<String>,
    },
    CreateIsland,
}

#[derive(Debug, Deserialize)]
struct SeedRecordSpec {
    entity: String,
    payload: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
struct EvalCase {
    id: String,
    description: String,
    seed: Option<String>,
    mode: EvalModeSpec,
    instruction: String,
    seed_records: Vec<SeedRecordSpec>,
    forbidden_prompt_tokens: Vec<String>,
    expected_l1_omitted_tokens: Vec<String>,
    mock_llm_responses: Vec<String>,
    #[serde(default)]
    expected_heal_stages: Vec<String>,
    #[serde(default)]
    expected_heal_diagnostic_codes: Vec<String>,
    expected_final_status: String,
    expected_schema_rev: i64,
    #[serde(default)]
    expected_diff_node_ids: Vec<String>,
}

fn load_seed_str(name: &str) -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest_dir
        .join("../../seeds")
        .join(format!("{name}.json"));
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn load_eval_cases() -> Vec<EvalCase> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = manifest_dir.join("../../evals/core_deterministic_cases.json");
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()))
}

#[test]
fn run_10_core_deterministic_eval_cases() {
    let cases = load_eval_cases();
    assert_eq!(
        cases.len(),
        10,
        "core_deterministic_cases.json must contain exactly 10 eval cases"
    );

    for case in cases {
        let storage = HolmStorage::open_in_memory().expect("open memory storage");

        if let Some(seed_name) = &case.seed {
            let seed_json = load_seed_str(seed_name);
            let ir: IslandIr = serde_json::from_str(&seed_json).expect("parse seed IR");
            storage
                .create_island(
                    &ir.meta.island_id,
                    &ir.meta.name,
                    &seed_json,
                    "seed init",
                    NOW_MS - 10_000,
                )
                .expect("create seed island");

            for rec in &case.seed_records {
                let entity_spec = ir
                    .schema
                    .entities
                    .get(&rec.entity)
                    .unwrap_or_else(|| panic!("{}: unknown entity {}", case.id, rec.entity));
                let binding = entity_index_binding(entity_spec);
                let payload_map: BTreeMap<String, Value> = rec
                    .payload
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                storage
                    .insert_record(
                        &ir.meta.island_id,
                        &rec.entity,
                        1,
                        payload_map,
                        &binding,
                        NOW_MS - 5_000,
                    )
                    .expect("insert seed record");
            }
        }

        let store = ShaperSessionStore::new();
        let req = ShapeRequest {
            mode: match &case.mode {
                EvalModeSpec::PatchIsland {
                    island_id,
                    selected_ir_node_id,
                } => ShapeMode::PatchIsland {
                    island_id: island_id.clone(),
                    selected_ir_node_id: selected_ir_node_id.clone(),
                },
                EvalModeSpec::CreateIsland => ShapeMode::CreateIsland,
            },
            instruction: case.instruction.clone(),
        };

        let mut step = store
            .begin_shape(&storage, req)
            .unwrap_or_else(|e| panic!("{}: begin_shape failed: {e}", case.id));

        let mut observed_heal_stages = Vec::new();
        let mut observed_diag_codes = Vec::new();
        let mut response_iter = case.mock_llm_responses.iter().enumerate();

        loop {
            match step {
                ShapeStep::NeedLlm {
                    session_id,
                    attempt,
                    stage_label,
                    system_prompt,
                    user_prompt,
                } => {
                    // Privacy-by-design assertion: NEVER leak real user record values into prompts.
                    for token in &case.forbidden_prompt_tokens {
                        assert!(
                            !user_prompt.contains(token) && !system_prompt.contains(token),
                            "{} ({}): PII token '{token}' leaked into prompt at attempt {attempt}!",
                            case.id,
                            case.description
                        );
                    }

                    // On initial L1 prompt, verify strict subtree pruning + synthetic sample cap <= 3.
                    if attempt == 1 {
                        if let EvalModeSpec::PatchIsland {
                            selected_ir_node_id: Some(_),
                            ..
                        } = &case.mode
                        {
                            for omitted in &case.expected_l1_omitted_tokens {
                                assert!(
                                    !user_prompt.contains(omitted),
                                    "{}: L1 prompt should omit unrelated node '{omitted}'",
                                    case.id
                                );
                            }
                        }

                        if matches!(case.mode, EvalModeSpec::PatchIsland { .. }) {
                            let inner_json = strip_markdown_json_fence(&user_prompt);
                            if let Some(json_start) = inner_json.find('{') {
                                let payload: PromptPayload =
                                    serde_json::from_str(&inner_json[json_start..]).unwrap_or_else(
                                        |e| panic!("{}: parse prompt payload failed: {e}", case.id),
                                    );
                                let total_samples: usize =
                                    payload.synthetic_samples.values().map(Vec::len).sum();
                                assert!(
                                    total_samples <= MAX_SYNTHETIC_SAMPLES,
                                    "{}: synthetic samples exceeded {MAX_SYNTHETIC_SAMPLES}: {total_samples}",
                                    case.id
                                );
                            }
                        }
                    } else {
                        observed_heal_stages.push(stage_label.clone());
                        for code in &case.expected_heal_diagnostic_codes {
                            if user_prompt.contains(code) {
                                observed_diag_codes.push(code.clone());
                            }
                        }
                    }

                    let Some((_, raw_output)) = response_iter.next() else {
                        panic!(
                            "{}: ran out of mock_llm_responses at attempt {attempt}",
                            case.id
                        );
                    };

                    step = store
                        .step_shape(&storage, &session_id, raw_output, NOW_MS, TZ_OFFSET_SECS)
                        .unwrap_or_else(|e| panic!("{}: step_shape failed: {e}", case.id));
                }
                ShapeStep::ReadyForPreview {
                    session_id,
                    summary,
                    change_items,
                    preview_arena,
                    ..
                } => {
                    assert_eq!(
                        case.expected_final_status, "ready_and_committed",
                        "{}: unexpected ReadyForPreview",
                        case.id
                    );
                    assert!(!summary.trim().is_empty(), "{}: empty summary", case.id);
                    assert!(
                        !change_items.is_empty(),
                        "{}: change_items must not be empty",
                        case.id
                    );
                    assert!(
                        preview_arena.error_placeholders().is_empty(),
                        "{}: preview_arena has error placeholders: {:?}",
                        case.id,
                        preview_arena.error_placeholders()
                    );

                    for expected_id in &case.expected_diff_node_ids {
                        let has_diff_node = preview_arena
                            .nodes
                            .iter()
                            .any(|n| n.ir_node_id == *expected_id && n.diff_status.is_some());
                        assert!(
                            has_diff_node,
                            "{}: expected diff_status on node '{expected_id}' in preview_arena",
                            case.id
                        );
                    }

                    let rev = store
                        .commit_shape(&storage, &session_id, NOW_MS + 100)
                        .unwrap_or_else(|e| panic!("{}: commit_shape failed: {e}", case.id));
                    assert_eq!(
                        rev.schema_rev, case.expected_schema_rev,
                        "{}: unexpected schema_rev",
                        case.id
                    );
                    assert_eq!(
                        store.active_session_count(),
                        0,
                        "{}: session should be cleaned up after commit",
                        case.id
                    );
                    break;
                }
                ShapeStep::UnsupportedCapability { reason, .. } => {
                    panic!(
                        "{}: unexpected UnsupportedCapability step: {reason}",
                        case.id
                    );
                }
                ShapeStep::Failed {
                    message,
                    diagnostics,
                } => {
                    panic!(
                        "{}: unexpected Failed step: {message}; diagnostics={diagnostics:?}",
                        case.id
                    );
                }
            }
        }

        assert!(
            response_iter.next().is_none(),
            "{}: unused mock_llm_responses remaining",
            case.id
        );
        assert_eq!(
            observed_heal_stages, case.expected_heal_stages,
            "{}: heal stages mismatch",
            case.id
        );
        for expected_code in &case.expected_heal_diagnostic_codes {
            assert!(
                observed_diag_codes.contains(expected_code),
                "{}: missing expected heal diagnostic code '{expected_code}' in {observed_diag_codes:?}",
                case.id
            );
        }
    }
}

#[test]
fn l1_pruning_keeps_ancestor_chain_and_referenced_queries_only() {
    let seed_json = load_seed_str("caffeine_tracker");
    let ir: IslandIr = serde_json::from_str(&seed_json).expect("parse seed");

    let pruned = prune_ir_for_node(&ir, "card_active_mg").expect("prune L1");
    assert_eq!(pruned.target_view_id, "home");
    assert_eq!(pruned.target_subtree.id, "card_active_mg");
    assert_eq!(
        pruned
            .ancestor_path
            .iter()
            .map(|a| a.id.as_str())
            .collect::<Vec<_>>(),
        vec!["home_page", "today_metrics"]
    );
    assert!(pruned.queries.contains_key("today_summary"));
    assert!(!pruned.queries.contains_key("last_7_days"));
    assert!(!pruned.queries.contains_key("today_entries"));
    assert!(pruned.actions.is_empty());

    let missing = prune_ir_for_node(&ir, "no_such_node").unwrap_err();
    assert!(matches!(missing, BridgeError::TargetNodeNotFound { .. }));
}

#[test]
fn synthetic_samples_respect_bounds_enums_and_cap_3() {
    let mut fields = BTreeMap::new();
    fields.insert(
        "score".to_string(),
        FieldSpec {
            field_type: FieldType::Number,
            required: true,
            default: None,
            min: Some(10.0),
            max: Some(20.0),
            enum_values: None,
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    fields.insert(
        "mood".to_string(),
        FieldSpec {
            field_type: FieldType::Enum,
            required: true,
            default: Some(HolmValue::Text("happy".to_string())),
            min: None,
            max: None,
            enum_values: Some(vec!["happy".to_string(), "calm".to_string()]),
            enum_labels: None,
            index_slot: None,
            deprecated_at: None,
            system: false,
        },
    );
    let mut entities = BTreeMap::new();
    entities.insert(
        "mood_log".to_string(),
        holm_ir::EntitySpec {
            label: None,
            fields,
        },
    );
    let schema = SchemaSpec { entities };
    let samples = generate_synthetic_samples(&schema);
    let rows = samples.get("mood_log").expect("mood_log samples");
    assert_eq!(rows.len(), MAX_SYNTHETIC_SAMPLES);
    for row in rows {
        let score = row["score"].as_number_f64().expect("number");
        assert!((10.0..=20.0).contains(&score));
        let mood = row["mood"].as_str().expect("enum str");
        assert!(mood == "happy" || mood == "calm");
    }
}

#[test]
fn discard_and_max_attempts_failure_behave_cleanly() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let seed_json = load_seed_str("habit_pulse");
    let ir: IslandIr = serde_json::from_str(&seed_json).expect("parse seed");
    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &seed_json,
            "seed",
            NOW_MS,
        )
        .expect("create island");

    let store = ShaperSessionStore::new();
    let step1 = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::PatchIsland {
                    island_id: "habit_pulse".to_string(),
                    selected_ir_node_id: Some("card_streak".to_string()),
                },
                instruction: "修改连续打卡卡片".to_string(),
            },
        )
        .expect("begin_shape");
    let sid1 = match step1 {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        _ => panic!("expected NeedLlm"),
    };
    store.discard_shape(&sid1);
    assert_eq!(store.active_session_count(), 0);

    // Now test exhausting all 6 attempts with *distinct* failure fingerprints so stagnation does
    // not short-circuit: alternate an unparseable blob (parse error) with a wrong `kind` (a
    // different gate/code/path fingerprint). Attempts 1..=5 each return a heal NeedLlm with the
    // derived `(heal/5)` label; attempt 6 -> Failed with the constant-derived "6 次" wording.
    let step_init = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "创建一个测试岛屿".to_string(),
            },
        )
        .expect("begin_shape");
    let sid2 = match step_init {
        ShapeStep::NeedLlm {
            session_id,
            attempt: 1,
            ..
        } => session_id,
        _ => panic!("expected NeedLlm attempt 1"),
    };

    let parse_blob = "not valid json";
    let wrong_kind = r#"{"kind":"patch","summary":"wrong mode","ops":[]}"#;
    let missing_meta =
        r#"{"kind":"create_island","ir_version":"0.5","schema":{"entities":{}},"views":{}}"#;
    let missing_schema = r#"{"kind":"create_island","ir_version":"0.5","meta":{},"views":{}}"#;
    let missing_views =
        r#"{"kind":"create_island","ir_version":"0.5","meta":{},"schema":{"entities":{}}}"#;
    // attempts 1..=5 inputs; distinct non-cycling fingerprints test full 6-attempt exhaustion
    // without tripping either consecutive-3 or AB-cycle stall detection.
    let heal_inputs = [
        parse_blob,
        wrong_kind,
        missing_meta,
        missing_schema,
        missing_views,
    ];
    for (expected_heal, raw) in heal_inputs.iter().enumerate().map(|(i, r)| (i + 1, *r)) {
        let next_step = store
            .step_shape(&storage, &sid2, raw, NOW_MS, TZ_OFFSET_SECS)
            .expect("self-heal step");
        let expected_attempt = (expected_heal + 1) as u8;
        let expected_label = format!("正在自动修复校验问题 ({expected_heal}/5)");
        assert!(
            matches!(
                next_step,
                ShapeStep::NeedLlm {
                    attempt,
                    ref stage_label,
                    ..
                } if attempt == expected_attempt && stage_label == &expected_label
            ),
            "unexpected step at heal {expected_heal}: {next_step:?}"
        );
    }

    // Attempt 6 repeats the parse-error fingerprint once more (consecutive run length 2 < 3), so
    // exhaustion (not stall) is the terminal cause.
    let final_step = store
        .step_shape(&storage, &sid2, parse_blob, NOW_MS, TZ_OFFSET_SECS)
        .expect("attempt 6 -> Failed");
    match final_step {
        ShapeStep::Failed {
            message,
            diagnostics,
        } => {
            assert!(message.contains("6 次"), "unexpected message: {message}");
            assert!(
                !message.contains("停滞"),
                "exhaustion must not be labeled stall: {message}"
            );
            assert!(!diagnostics.is_empty());
            assert_eq!(diagnostics[0].code, "llm_output_parse_error");
        }
        other => panic!("expected Failed, got {other:?}"),
    }
    assert_eq!(store.active_session_count(), 0);
}

#[test]
fn identical_failure_fingerprint_stalls_after_three_rounds() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let store = ShaperSessionStore::new();
    let step_init = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "创建一个测试岛屿".to_string(),
            },
        )
        .expect("begin_shape");
    let sid = match step_init {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        _ => panic!("expected NeedLlm"),
    };

    // Every round feeds the same unparseable blob -> identical (gate, code, path) fingerprint.
    let mut last = None;
    for _ in 0..2 {
        let step = store
            .step_shape(&storage, &sid, "same broken json", NOW_MS, TZ_OFFSET_SECS)
            .expect("heal step");
        assert!(
            matches!(step, ShapeStep::NeedLlm { .. }),
            "first two identical failures should keep healing: {step:?}"
        );
        last = Some(step);
    }
    let _ = last;
    let stalled = store
        .step_shape(&storage, &sid, "same broken json", NOW_MS, TZ_OFFSET_SECS)
        .expect("third identical failure -> Failed");
    match stalled {
        ShapeStep::Failed {
            message,
            diagnostics,
        } => {
            assert!(
                message.contains("停滞"),
                "expected stall message: {message}"
            );
            assert!(
                message.contains("3 次"),
                "expected 3-repeat count: {message}"
            );
            assert!(!diagnostics.is_empty());
        }
        other => panic!("expected early stall Failed, got {other:?}"),
    }
    assert_eq!(store.active_session_count(), 0);
}

#[test]
fn shaper_system_prompt_is_dense_and_within_1400_token_ratchet() {
    // Design v2 §3.5: the system prompt must stay <= 1400 tokens. Full JSON examples are too
    // expensive to embed; they live as standalone verified constants (see the gate/step checks
    // below) and are attached to heal prompts instead.
    let tokens = estimate_tokens(SHAPER_SYSTEM_PROMPT);
    assert!(
        tokens <= SHAPER_PROMPT_TOKEN_LIMIT,
        "system prompt {tokens} tokens exceeds hard limit {SHAPER_PROMPT_TOKEN_LIMIT}"
    );
    assert!(
        tokens <= SHAPER_PROMPT_TOKEN_BASELINE,
        "prompt grew to {tokens} tokens above ratchet baseline {SHAPER_PROMPT_TOKEN_BASELINE}; \
         update the baseline only with deletion evidence"
    );
    // The compressed prompt must still carry the non-negotiable contract markers.
    for marker in [
        "kind",
        "create_island",
        "patch",
        "progress_bar",
        "segmented_control",
        "chart",
        "禁输出真实记录值",
    ] {
        assert!(
            SHAPER_SYSTEM_PROMPT.contains(marker),
            "system prompt missing contract marker `{marker}`"
        );
    }
    // Embedding the full examples verbatim would blow the budget; they must not be inlined.
    assert!(
        !SHAPER_SYSTEM_PROMPT.contains(L3_CREATE_EXAMPLE_JSON),
        "L3 example must remain a standalone constant, not embedded in the system prompt"
    );
    assert!(
        !SHAPER_SYSTEM_PROMPT.contains(PATCH_EXAMPLE_JSON),
        "Patch example must remain a standalone constant, not embedded in the system prompt"
    );
}

#[test]
fn prompt_examples_deserialize_and_pass_all_4_gates() {
    let storage = HolmStorage::open_in_memory().expect("open memory");

    // 1. Verify L3 CreateIsland example parses directly as ShapeOutput and passes Gates 1..=4 + Shaper step loop.
    let create_out: ShapeOutput =
        serde_json::from_str(L3_CREATE_EXAMPLE_JSON).expect("L3 example must match Rust serde");
    let create_ir = match create_out {
        ShapeOutput::CreateIsland(ir) => ir,
        other => panic!("expected CreateIsland, got {other:?}"),
    };
    let report = validate_candidate(None, &create_ir, Some(&storage), NOW_MS, TZ_OFFSET_SECS);
    assert!(
        report.is_valid(),
        "L3 example failed Gates 1..=4: {:?}",
        report.errors
    );

    let store = ShaperSessionStore::new();
    let step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "创建每日饮水岛".to_string(),
            },
        )
        .expect("begin L3");
    let sid = match step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };
    let preview = store
        .step_shape(
            &storage,
            &sid,
            L3_CREATE_EXAMPLE_JSON,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("step L3 example");
    assert!(
        matches!(preview, ShapeStep::ReadyForPreview { .. }),
        "expected ReadyForPreview for L3 example, got {preview:?}"
    );
    store.discard_shape(&sid);

    // 2. Verify L1/L2 Patch example parses directly as ShapeOutput and passes Gates 1..=4 on caffeine_tracker.
    let seed_json = load_seed_str("caffeine_tracker");
    let base_ir: IslandIr = serde_json::from_str(&seed_json).expect("parse caffeine seed");
    storage
        .create_island(
            &base_ir.meta.island_id,
            &base_ir.meta.name,
            &seed_json,
            "seed",
            NOW_MS - 1_000,
        )
        .expect("install seed");

    let patch_out: ShapeOutput =
        serde_json::from_str(PATCH_EXAMPLE_JSON).expect("Patch example must match Rust serde");
    let bundle = match patch_out {
        ShapeOutput::Patch(b) => b,
        other => panic!("expected Patch, got {other:?}"),
    };
    let patched_ir = apply_patch_bundle(&base_ir, &bundle).expect("apply patch example");
    let patch_report = validate_candidate(
        Some(&base_ir),
        &patched_ir,
        Some(&storage),
        NOW_MS,
        TZ_OFFSET_SECS,
    );
    assert!(
        patch_report.is_valid(),
        "Patch example failed Gates 1..=4: {:?}",
        patch_report.errors
    );

    let p_step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::PatchIsland {
                    island_id: "caffeine_tracker".to_string(),
                    selected_ir_node_id: None,
                },
                instruction: "应用示例补丁".to_string(),
            },
        )
        .expect("begin patch");
    let p_sid = match p_step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };
    let p_preview = store
        .step_shape(&storage, &p_sid, PATCH_EXAMPLE_JSON, NOW_MS, TZ_OFFSET_SECS)
        .expect("step patch example");
    assert!(
        matches!(p_preview, ShapeStep::ReadyForPreview { .. }),
        "expected ReadyForPreview for patch example, got {p_preview:?}"
    );
}

#[test]
fn auto_repair_recovers_common_llm_deviations_in_one_shot() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let store = ShaperSessionStore::new();

    // Lossless variants: bare IslandIr, fixed icon aliases, FieldSpec `type`, bare action
    // arrays, branch `else`, unambiguous missing child type/ID. Business fields, mappings, explicit
    // identifiers and required empty-state copy must be supplied by the model.
    let messy_create_json = r#"
    好的，这是为您生成的订阅管理岛屿 JSON：
    {
      "ir_version": "0.5",
      "meta": {
        "island_id": "sub_tracker",
        "name": "订阅管理",
        "icon": "repeat",
        "accent": "pink"
      },
      "schema": {
        "entities": {
          "subscription": {
            "label": "订阅",
            "fields": {
              "service_name": { "type": "text", "required": true, "index_slot": "text_1" },
              "monthly_cost": { "type": "number", "required": true, "index_slot": "num_1" },
              "billed_at": { "type": "timestamp", "required": true, "index_slot": "ts_1" }
            }
          }
        }
      },
      "state": {
        "show_archived": { "type": "bool", "default": false }
      },
      "queries": {
        "sub_summary": {
          "entity": "subscription",
          "aggregate": { "total_cost": "round(sum(monthly_cost), 2)", "active_count": "count()" }
        },
        "all_subs": {
          "entity": "subscription",
          "order_by": { "expr": "billed_at", "direction": "desc" },
          "limit": 50
        }
      },
      "views": {
        "home": {
          "id": "home_page",
          "type": "page",
          "title": "订阅管理",
          "toolbar": [
            { "id": "add_subscription", "type": "icon_button", "icon": "plus.square", "label": "新增订阅", "action": "open_create" }
          ],
          "children": [
            {
              "id": "dup_box",
              "type": "metric_grid",
              "columns": 2,
              "children": [
                { "type": "metric_card", "label": "月度总支出", "value": "¥{{queries.sub_summary.total_cost}}" },
                { "id": "count_card", "type": "metric_card", "label": "订阅数量", "value": "{{queries.sub_summary.active_count}}" }
              ]
            },
            {
              "id": "subscriptions_list",
              "type": "list",
              "data": "queries.all_subs",
              "item_template": {
                "id": "subscription_row",
                "type": "record_row",
                "title": "{{item.service_name}}",
                "trailing": "¥{{item.monthly_cost}}"
              },
              "empty_state": { "id": "empty_subs", "type": "empty_state", "title": "暂无订阅" }
            }
          ]
        },
        "create_sub": {
          "id": "create_page",
          "type": "page",
          "title": "新增订阅",
          "children": [
            {
              "id": "create_form",
              "type": "form",
              "entity": "subscription",
              "mode": "create",
              "submit_action": "create_sub",
              "children": [
                { "id": "input_service", "type": "field_input", "field": "service_name", "label": "服务名称" },
                { "id": "input_cost", "type": "field_input", "field": "monthly_cost", "label": "月费" },
                { "id": "input_billed", "type": "field_input", "field": "billed_at", "label": "计费时间" }
              ]
            }
          ]
        }
      },
      "actions": {
        "open_create": [
          { "op": "navigate", "view_id": "create_sub", "presentation": "sheet" }
        ],
        "create_sub": [
          {
            "op": "branch",
            "when": "len(form.service_name) > 0",
            "then": [
              { "op": "validate", "condition": "len(form.service_name) > 0", "field_id": "input_service", "message": "请输入服务名称" },
              {
                "op": "insert_record",
                "entity": "subscription",
                "data": {
                  "service_name": "form.service_name",
                  "monthly_cost": "form.monthly_cost",
                  "billed_at": "form.billed_at"
                }
              },
              { "op": "toast", "message": "已保存", "tone": "positive" },
              { "op": "dismiss" }
            ],
            "else": [
              { "op": "toast", "message": "请输入名称", "tone": "warning" }
            ]
          }
        ]
      }
    }
    请确认是否应用。
    "#;

    let step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "建一个订阅管理岛，追踪月度固定开销".to_string(),
            },
        )
        .expect("begin create");
    let sid = match step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };
    let out = store
        .step_shape(&storage, &sid, messy_create_json, NOW_MS, TZ_OFFSET_SECS)
        .expect("step messy create");
    assert!(
        matches!(out, ShapeStep::ReadyForPreview { .. }),
        "expected messy L3 create to auto-repair into ReadyForPreview, got {out:?}"
    );
    let rev = store
        .commit_shape(&storage, &sid, NOW_MS + 10)
        .expect("commit repaired island");
    assert_eq!(rev.island_id, "sub_tracker");

    // Also verify wrapped aliases + bare PatchBundle + anchor.kind + action.upsert array def.
    let wrapped_patch_json = r#"{
      "bundle": {
        "summary": "补丁别名与锚点兼容",
        "ops": [
          {
            "op": "schema.add_field",
            "entity": "subscription",
            "field": "billing_note",
            "spec": { "type": "text", "required": true, "default": "" }
          },
          {
            "op": "action.upsert",
            "action_id": "quick_toast",
            "def": [
              { "op": "toast", "message": "已刷新", "tone": "neutral" }
            ]
          },
          {
            "op": "ui.insert_node",
            "view_id": "home",
            "parent_id": "home_page",
            "slot": "children",
            "anchor": { "kind": "append" },
            "node": {
              "type": "button",
              "label": "刷新",
              "action": "quick_toast"
            }
          }
        ]
      }
    }"#;

    let normalized = auto_repair_shape_json(
        serde_json::from_str(wrapped_patch_json).expect("parse wrapped patch"),
    );
    let parsed_patch: ShapeOutput =
        serde_json::from_value(normalized).expect("normalized patch deserializes");
    assert!(matches!(parsed_patch, ShapeOutput::Patch(_)));

    let p_step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::PatchIsland {
                    island_id: "sub_tracker".to_string(),
                    selected_ir_node_id: None,
                },
                instruction: "新增备注与刷新按钮".to_string(),
            },
        )
        .expect("begin patch");
    let p_sid = match p_step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };
    let p_out = store
        .step_shape(&storage, &p_sid, wrapped_patch_json, NOW_MS, TZ_OFFSET_SECS)
        .expect("step wrapped patch");
    assert!(
        matches!(p_out, ShapeStep::ReadyForPreview { .. }),
        "expected wrapped patch to auto-repair into ReadyForPreview, got {p_out:?}"
    );
}

#[test]
fn parse_error_reports_precise_json_path_and_field_hint() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let store = ShaperSessionStore::new();

    let step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "测试精准错误路径".to_string(),
            },
        )
        .expect("begin");
    let sid = match step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };

    // Invalid action value (string instead of ActionDef) so deserialization still fails at `actions.bad_action`.
    let bad_json = r#"{
      "kind": "create_island",
      "ir_version": "0.5",
      "meta": {
        "island_id": "bad_path_test",
        "name": "测试",
        "icon": "star.fill",
        "accent": "blue"
      },
      "schema": {
        "entities": {
          "item": {
            "fields": {
              "name": { "field_type": "text", "required": true }
            }
          }
        }
      },
      "views": {
        "home": {
          "id": "home_page",
          "type": "page",
          "title": "测试"
        }
      },
      "actions": {
        "bad_action": "not_a_valid_action_def"
      }
    }"#;

    let next = store
        .step_shape(&storage, &sid, bad_json, NOW_MS, TZ_OFFSET_SECS)
        .expect("step bad_json");
    match next {
        ShapeStep::NeedLlm { user_prompt, .. } => {
            assert!(
                user_prompt.contains("actions.bad_action"),
                "expected precise JSON path `actions.bad_action` in retry prompt, got:\n{user_prompt}"
            );
            assert!(user_prompt.contains("llm_output_parse_error"));
        }
        other => panic!("expected NeedLlm self-heal, got {other:?}"),
    }
}

#[test]
fn refine_shape_multi_round_patch_cancellation_self_heal_cancel_and_single_revision() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let seed_json = load_seed_str("caffeine_tracker");
    let ir: IslandIr = serde_json::from_str(&seed_json).expect("parse seed");
    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &seed_json,
            "seed",
            NOW_MS,
        )
        .expect("create island");

    let store = ShaperSessionStore::new();

    // Round 0: add a tip section & modify card_active_mg.
    let step0 = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::PatchIsland {
                    island_id: "caffeine_tracker".to_string(),
                    selected_ir_node_id: Some("card_active_mg".to_string()),
                },
                instruction: "把残留卡片改橙色并新增一条饮水提示".to_string(),
            },
        )
        .expect("begin_shape");
    let sid = match step0 {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        _ => panic!("expected NeedLlm"),
    };

    // Cannot refine or commit while round 0 is still in flight.
    assert!(matches!(
        store.refine_shape(&sid, "追加微调", None).unwrap_err(),
        BridgeError::SessionBusy { .. }
    ));
    assert!(matches!(
        store.commit_shape(&storage, &sid, NOW_MS).unwrap_err(),
        BridgeError::SessionBusy { .. }
    ));

    let round0_output = r#"{
        "kind": "patch",
        "summary": "改橙色并新增提示文本",
        "ops": [
            {"op": "ui.update_node", "view_id": "home", "node_id": "card_active_mg", "props_patch": {"tone": "warning"}},
            {"op": "ui.insert_node", "view_id": "home", "parent_id": "home_page", "slot": "children", "anchor": {"position": "append"}, "node": {"id": "text_temp_tip", "type": "text", "content": "记得喝水"}}
        ]
    }"#;
    let preview0 = store
        .step_shape(&storage, &sid, round0_output, NOW_MS + 100, TZ_OFFSET_SECS)
        .expect("round 0 ReadyForPreview");
    match preview0 {
        ShapeStep::ReadyForPreview {
            summary,
            change_items,
            preview_arena,
            ..
        } => {
            assert_eq!(summary, "改橙色并新增提示文本");
            assert!(change_items.iter().any(|c| c.target_id == "text_temp_tip"));
            assert!(preview_arena
                .nodes
                .iter()
                .any(|n| n.ir_node_id == "text_temp_tip"));
        }
        other => panic!("expected ReadyForPreview, got {other:?}"),
    }

    // Round 1 (refine): fails attempt 1 -> self-heal prompt MUST carry round 1's active_user_prompt!
    // Also test selecting a node that was inserted in round 0, and later testing fallback when missing.
    let refine1 = store
        .refine_shape(
            &sid,
            "把折线图改成折线模式并移除刚才的提示",
            Some("nonexistent_renamed_node"),
        )
        .expect("refine_shape 1");
    let refine1_prompt = match refine1 {
        ShapeStep::NeedLlm {
            attempt: 1,
            user_prompt,
            ..
        } => {
            assert!(user_prompt.contains("把折线图改成折线模式并移除刚才的提示"));
            assert!(user_prompt.contains("把残留卡片改橙色并新增一条饮水提示"));
            assert!(user_prompt.contains("full_l2"));
            user_prompt
        }
        other => panic!("expected NeedLlm attempt 1, got {other:?}"),
    };
    assert!(refine1_prompt.contains("text_temp_tip"));

    // While round 1 is in flight, commit_shape & another refine_shape return SessionBusy.
    assert!(matches!(
        store.commit_shape(&storage, &sid, NOW_MS).unwrap_err(),
        BridgeError::SessionBusy { .. }
    ));
    assert!(matches!(
        store.refine_shape(&sid, "冲突追问", None).unwrap_err(),
        BridgeError::SessionBusy { .. }
    ));

    // Attempt 1 fails with forbidden field -> self-heal prompt must use round 1 active_user_prompt!
    let heal1 = store
        .step_shape(
            &storage,
            &sid,
            r#"{"kind":"patch","summary":"bad","ops":[{"op":"ui.update_node","view_id":"home","node_id":"chart_last_7_days","props_patch":{"children":[]}}]}"#,
            NOW_MS + 200,
            TZ_OFFSET_SECS,
        )
        .expect("heal 1");
    match heal1 {
        ShapeStep::NeedLlm {
            attempt: 2,
            user_prompt,
            stage_label,
            ..
        } => {
            assert_eq!(stage_label, "正在自动修复校验问题 (1/5)");
            assert!(user_prompt.contains("把折线图改成折线模式并移除刚才的提示"));
        }
        other => panic!("expected NeedLlm attempt 2, got {other:?}"),
    }

    // Attempt 2 succeeds: removes `text_temp_tip` (cancels round 0 insertion!) & sets chart to line.
    let round1_output = r#"{
        "kind": "patch",
        "summary": "改为折线图并移除临时提示",
        "ops": [
            {"op": "ui.remove_node", "view_id": "home", "node_id": "text_temp_tip"},
            {"op": "ui.update_node", "view_id": "home", "node_id": "chart_last_7_days", "props_patch": {"chart_type": "line"}}
        ]
    }"#;
    let preview1 = store
        .step_shape(&storage, &sid, round1_output, NOW_MS + 300, TZ_OFFSET_SECS)
        .expect("round 1 ReadyForPreview");
    match preview1 {
        ShapeStep::ReadyForPreview {
            summary,
            change_items,
            preview_arena,
            ..
        } => {
            assert!(summary.contains("改橙色并新增提示文本"));
            assert!(summary.contains("改为折线图并移除临时提示"));
            // Cancellation: `text_temp_tip` was added in round 0 and removed in round 1 -> net diff has no `text_temp_tip`!
            assert!(!change_items.iter().any(|c| c.target_id == "text_temp_tip"));
            assert!(change_items.iter().any(|c| c.target_id == "card_active_mg"));
            assert!(change_items
                .iter()
                .any(|c| c.target_id == "chart_last_7_days"));
            assert!(!preview_arena
                .nodes
                .iter()
                .any(|n| n.ir_node_id == "text_temp_tip"));
        }
        other => panic!("expected ReadyForPreview, got {other:?}"),
    }

    // Round 2 (refine): user cancels mid-flight via cancel_refine -> preserves round 1 preview!
    let _ = store
        .refine_shape(&sid, "加一个无用修改然后取消", Some("chart_last_7_days"))
        .expect("refine 2");
    store.cancel_refine(&sid);
    assert_eq!(store.active_session_count(), 1);

    // Round 3 (refine): exhausts six DISTINCT failures (repeated fingerprints have a separate
    // three-attempt stall limit), yet still preserves round 1 preview.
    let _ = store
        .refine_shape(&sid, "故意失败的第三轮追问", None)
        .expect("refine 3");
    for attempt in 1..MAX_SHAPE_ATTEMPTS {
        let step = store
            .step_shape(
                &storage,
                &sid,
                &format!(r#"{{"kind":"patch","summary":"x","ops":[{{"op":"ui.remove_node","view_id":"home","node_id":"missing_{attempt}"}}]}}"#),
                NOW_MS + 400 + i64::from(attempt),
                TZ_OFFSET_SECS,
            )
            .expect("self-heal attempt");
        assert!(
            matches!(step, ShapeStep::NeedLlm { attempt: a, .. } if a == attempt + 1),
            "unexpected step after attempt {attempt}: {step:?}"
        );
    }
    let failed = store
        .step_shape(&storage, &sid, "not json", NOW_MS + 420, TZ_OFFSET_SECS)
        .expect("attempt 6 -> Failed");
    assert!(matches!(failed, ShapeStep::Failed { .. }));
    assert_eq!(store.active_session_count(), 1);

    // Commit now succeeds using the preserved round 1 candidate, producing EXACTLY 1 new RevisionRow!
    let rev = store
        .commit_shape(&storage, &sid, NOW_MS + 500)
        .expect("commit preserved preview");
    assert_eq!(store.active_session_count(), 0);
    let all_revs = storage.list_revisions("caffeine_tracker").unwrap();
    assert_eq!(all_revs.len(), 2);
    assert_eq!(all_revs[0].rev_id, rev.rev_id);
    let committed_ir: IslandIr = serde_json::from_str(&rev.ir_json).unwrap();
    assert!(committed_ir.views["home"]
        .find_node("text_temp_tip")
        .is_none());
    assert!(matches!(
        committed_ir.views["home"]
            .find_node("chart_last_7_days")
            .unwrap()
            .kind,
        holm_ir::ViewNodeKind::Chart {
            chart_type: holm_ir::ChartType::Line,
            ..
        }
    ));
}

#[test]
fn refine_shape_supports_create_island_l3_follow_up_and_single_commit() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let store = ShaperSessionStore::new();

    // Round 0: CreateIsland (L3)
    let step0 = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "新建一个简洁的阅读打卡小岛".to_string(),
            },
        )
        .expect("begin L3");
    let sid = match step0 {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        _ => panic!("expected NeedLlm"),
    };

    let l3_ir_json = r#"{
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "reading_log",
            "name": "阅读打卡",
            "icon": "book.fill",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "session": {
                    "fields": {
                        "book_title": { "field_type": "text", "required": true, "index_slot": "text_1" },
                        "pages": { "field_type": "number", "required": true, "default": 20, "min": 1, "max": 2000 }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "summary": {
                "entity": "session",
                "aggregate": { "total_pages": "sum(pages)", "sessions": "count()" }
            }
        },
        "views": {
            "home": {
                "id": "reading_home",
                "type": "page",
                "title": "阅读打卡",
                "children": [
                    {
                        "id": "reading_metrics",
                        "type": "metric_grid",
                        "children": [
                            { "id": "card_pages", "type": "metric_card", "label": "累计页数", "value": "{{queries.summary.total_pages}} 页" }
                        ]
                    },
                    {
                        "id": "btn_quick_read",
                        "type": "button",
                        "label": "记 20 页",
                        "action": { "action": "quick_read" }
                    }
                ]
            }
        },
        "actions": {
            "quick_read": {
                "steps": [
                    { "op": "insert_record", "entity": "session", "data": { "book_title": "'每日阅读'", "pages": "20" } }
                ]
            }
        }
    }"#;

    let preview0 = store
        .step_shape(&storage, &sid, l3_ir_json, NOW_MS, TZ_OFFSET_SECS)
        .expect("L3 round 0 preview");
    assert!(matches!(preview0, ShapeStep::ReadyForPreview { .. }));
    assert!(storage.get_island("reading_log").unwrap().is_none());

    // Round 1: Follow-up Patch on the not-yet-committed CreateIsland candidate!
    let refine1 = store
        .refine_shape(
            &sid,
            "把按钮标签改成「今日阅读 +20 页」",
            Some("btn_quick_read"),
        )
        .expect("L3 refine 1");
    assert!(matches!(refine1, ShapeStep::NeedLlm { attempt: 1, .. }));

    // If LLM wrongly replies with create_island on round 1, it gets diagnostic wrong_shape_output_kind!
    let bad_kind = store
        .step_shape(&storage, &sid, l3_ir_json, NOW_MS + 50, TZ_OFFSET_SECS)
        .expect("wrong kind self-heal");
    assert!(matches!(bad_kind, ShapeStep::NeedLlm { attempt: 2, .. }));

    let l3_patch1 = r#"{
        "kind": "patch",
        "summary": "更新按钮文案与卡片色调",
        "ops": [
            {"op": "ui.update_node", "view_id": "home", "node_id": "btn_quick_read", "props_patch": {"label": "今日阅读 +20 页"}},
            {"op": "ui.update_node", "view_id": "home", "node_id": "card_pages", "props_patch": {"tone": "positive"}}
        ]
    }"#;
    let preview1 = store
        .step_shape(&storage, &sid, l3_patch1, NOW_MS + 100, TZ_OFFSET_SECS)
        .expect("L3 refine 1 ReadyForPreview");
    match preview1 {
        ShapeStep::ReadyForPreview {
            summary,
            change_items,
            preview_arena,
            ..
        } => {
            assert!(summary.contains("新建岛屿「阅读打卡」"));
            assert!(summary.contains("更新按钮文案与卡片色调"));
            assert!(change_items
                .iter()
                .any(|item| item.description.contains("微调：更新按钮文案与卡片色调")));
            assert!(preview_arena.nodes.iter().any(|n| matches!(
                &n.kind,
                holm_runtime::FlatNodeKind::Button { label, .. } if label == "今日阅读 +20 页"
            )));
        }
        other => panic!("expected ReadyForPreview, got {other:?}"),
    }

    let rev = store
        .commit_shape(&storage, &sid, NOW_MS + 200)
        .expect("commit L3 refined island");
    assert_eq!(rev.island_id, "reading_log");
    assert_eq!(rev.schema_rev, 1);
    assert_eq!(storage.list_revisions("reading_log").unwrap().len(), 1);
}

#[test]
fn refine_shape_runs_through_auto_repair_pipeline() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let seed_json = load_seed_str("caffeine_tracker");
    let ir: IslandIr = serde_json::from_str(&seed_json).expect("parse seed");
    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &seed_json,
            "seed",
            NOW_MS,
        )
        .expect("create island");

    let store = ShaperSessionStore::new();
    let sid = match store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::PatchIsland {
                    island_id: "caffeine_tracker".to_string(),
                    selected_ir_node_id: None,
                },
                instruction: "应用示例补丁".to_string(),
            },
        )
        .expect("begin")
    {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };
    let r0 = store
        .step_shape(&storage, &sid, PATCH_EXAMPLE_JSON, NOW_MS, TZ_OFFSET_SECS)
        .expect("round 0");
    assert!(matches!(r0, ShapeStep::ReadyForPreview { .. }));

    // Follow-up round: fenced JSON with an aliased `kind` must be auto-repaired deterministically.
    let _ = store
        .refine_shape(&sid, "再改一下提示文案", None)
        .expect("refine");
    let sloppy = format!(
        "```json\n{}\n```",
        PATCH_EXAMPLE_JSON.replacen("\"kind\": \"patch\"", "\"kind\": \"PatchIsland\"", 1)
    );
    let r1 = store
        .step_shape(&storage, &sid, &sloppy, NOW_MS + 10, TZ_OFFSET_SECS)
        .expect("refine round 1");
    assert!(
        matches!(
            r1,
            ShapeStep::ReadyForPreview { .. } | ShapeStep::NeedLlm { .. }
        ),
        "refine must run through auto-repair + self-heal: {r1:?}"
    );
    // The alias/fence must never be the failure reason: no parse diagnostics on attempt 1.
    if let ShapeStep::NeedLlm { user_prompt, .. } = &r1 {
        assert!(
            !user_prompt.contains("llm_output_parse_error"),
            "auto-repair should have normalized kind alias + fence: {user_prompt}"
        );
    }
}

#[test]
fn distinct_gate1_syntax_errors_do_not_falsely_trip_stall_detector() {
    let storage = HolmStorage::open_in_memory().expect("open memory");
    let store = ShaperSessionStore::new();
    let sid = match store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "测试不同语法错不误判停滞".to_string(),
            },
        )
        .expect("begin")
    {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };

    // Three different unrecoverable syntax errors at different columns / causes must keep
    // healing instead of falsely stalling at attempt 3.
    let samples = [
        "alpha broken preamble without any json object",
        r#"{"kind":"patch","summary":"a","ops":[{bad1}]"#,
        r#"{"kind":"create_island","summary":"longer prefix text here","ops":[{bad2}]"#,
    ];
    for (idx, raw) in samples.iter().enumerate() {
        let step = store
            .step_shape(&storage, &sid, raw, NOW_MS + idx as i64, TZ_OFFSET_SECS)
            .expect("step");
        match step {
            ShapeStep::NeedLlm {
                attempt,
                user_prompt,
                ..
            } => {
                assert_eq!(attempt, (idx as u8) + 2);
                if idx >= 1 {
                    assert!(
                        user_prompt.contains("Context (line ") && user_prompt.contains('^'),
                        "heal prompt should include caret context: {user_prompt}"
                    );
                }
            }
            other => panic!("distinct syntax error #{idx} must not stall: {other:?}"),
        }
    }
    assert_eq!(store.active_session_count(), 1);
}
