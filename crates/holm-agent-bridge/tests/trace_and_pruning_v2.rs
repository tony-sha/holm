//! WS-A Direction 3 §1.3.3 / §1.4.4 / §5.1:
//! - P1-1: L1 pruning retains `SegmentedControl.state_key`;
//! - P1-5: `step_shape_with_trace` populates attempt / prompt / context bytes / repairs / codes;
//! - state machine: five distinct failures then success on attempt 6; trace completeness.

use std::path::PathBuf;

use holm_agent_bridge::{
    prune_ir_for_node, ShapeMode, ShapeRequest, ShapeStep, ShaperSessionStore,
    L3_CREATE_EXAMPLE_JSON,
};
use holm_ir::IslandIr;
use holm_storage::HolmStorage;

const NOW_MS: i64 = 1_765_950_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

#[test]
fn refinement_trace_resets_round_budget_and_commits_one_revision() {
    let storage = HolmStorage::open_in_memory().unwrap();
    install_seed(&storage, "caffeine_tracker");
    let store = ShaperSessionStore::new();
    let ShapeStep::NeedLlm { session_id, .. } = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::PatchIsland {
                    island_id: "caffeine_tracker".into(),
                    selected_ir_node_id: Some("card_active_mg".into()),
                },
                instruction: "合成首轮".into(),
            },
        )
        .unwrap()
    else {
        panic!("need LLM");
    };
    let output = r#"{"kind":"patch","summary":"修改标题","ops":[{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"label":"合成标题"}}]}"#;
    assert!(matches!(
        store
            .step_shape(&storage, &session_id, output, NOW_MS, TZ_OFFSET_SECS)
            .unwrap(),
        ShapeStep::ReadyForPreview { .. }
    ));
    let ShapeStep::NeedLlm {
        user_prompt,
        attempt,
        ..
    } = store
        .refine_shape(&session_id, "合成微调", Some("card_active_mg"))
        .unwrap()
    else {
        panic!("need refine");
    };
    assert_eq!(attempt, 1);
    assert!(user_prompt.contains("previous_instructions"));
    assert!(
        !user_prompt.contains("\n  \""),
        "refine payload stays compact"
    );
    for attempt in 1..=5 {
        let failure = format!(
            r#"{{"kind":"patch","summary":"x","ops":[{{"op":"ui.remove_node","view_id":"home","node_id":"missing_{attempt}"}}]}}"#
        );
        let traced = store
            .step_shape_with_trace(&storage, &session_id, &failure, NOW_MS, TZ_OFFSET_SECS)
            .unwrap();
        assert_eq!(traced.trace.attempt, attempt);
        assert!(traced.trace.ir_context_bytes > 0);
        assert!(!traced.trace.diagnostics.is_empty());
        assert!(
            matches!(traced.step, ShapeStep::NeedLlm {attempt: next, ..} if next == attempt + 1)
        );
    }
    let traced = store
        .step_shape_with_trace(
            &storage,
            &session_id,
            &format!("```json\n{output}\n```"),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .unwrap();
    assert_eq!(traced.trace.attempt, 6);
    assert!(traced
        .trace
        .repairs
        .iter()
        .any(|repair| repair.code == "strip_code_fence"));
    assert!(matches!(traced.step, ShapeStep::ReadyForPreview { .. }));
    store.refine_shape(&session_id, "下一轮取消", None).unwrap();
    store.cancel_refine(&session_id);
    store
        .commit_shape(&storage, &session_id, NOW_MS + 1)
        .unwrap();
    assert_eq!(storage.list_revisions("caffeine_tracker").unwrap().len(), 2);
}

fn load_seed_str(name: &str) -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(
        manifest_dir
            .join("../../seeds")
            .join(format!("{name}.json")),
    )
    .unwrap_or_else(|e| panic!("seed {name}: {e}"))
}

fn install_seed(storage: &HolmStorage, name: &str) -> IslandIr {
    let raw = load_seed_str(name);
    let ir: IslandIr = serde_json::from_str(&raw).expect("parse seed");
    storage
        .create_island(&ir.meta.island_id, &ir.meta.name, &raw, "seed", NOW_MS)
        .expect("create island");
    ir
}

// ---------------------------------------------------------------------------
// P1-1: collect_node_refs must include SegmentedControl.state_key
// ---------------------------------------------------------------------------

#[test]
fn l1_pruning_retains_segmented_control_state_key() {
    let ir: IslandIr = serde_json::from_str(
        r#"{
          "ir_version":"0.5",
          "meta":{"island_id":"seg_prune","name":"分段裁剪","icon":"drop.fill","accent":"cyan"},
          "schema":{"entities":{}},
          "state":{
            "kind_filter":{"field_type":"text","default":"all"},
            "unrelated_key":{"field_type":"text","default":"x"}
          },
          "queries":{},
          "views":{
            "home":{"id":"home","type":"page","title":"首页","children":[
              {"id":"seg_kind","type":"segmented_control","state_key":"kind_filter","options":[
                {"value":"all","label":"全部"},
                {"value":"expense","label":"支出"}
              ]}
            ]}
          },
          "actions":{}
        }"#,
    )
    .unwrap();

    let pruned = prune_ir_for_node(&ir, "seg_kind").expect("prune segmented node");
    assert!(
        pruned.state.contains_key("kind_filter"),
        "SegmentedControl.state_key must survive L1 pruning: {:?}",
        pruned.state.keys().collect::<Vec<_>>()
    );
    // The unrelated state key must still be pruned away (targeted context, not full island).
    assert!(
        !pruned.state.contains_key("unrelated_key"),
        "unrelated state key should be pruned"
    );
    assert_eq!(pruned.selected_ir_node_id, "seg_kind");
}

#[test]
fn l1_pruning_retains_search_bar_state_key_parity() {
    // Regression: SearchBar and SegmentedControl share the state_key extraction path.
    let ir: IslandIr = serde_json::from_str(
        r#"{
          "ir_version":"0.5",
          "meta":{"island_id":"search_prune","name":"搜索裁剪","icon":"magnifyingglass","accent":"cyan"},
          "schema":{"entities":{}},
          "state":{"search":{"field_type":"text","default":""}},
          "queries":{},
          "views":{"home":{"id":"home","type":"page","title":"首页","children":[
            {"id":"sb","type":"search_bar","state_key":"search","placeholder":"搜索"}
          ]}},
          "actions":{}
        }"#,
    )
    .unwrap();
    let pruned = prune_ir_for_node(&ir, "sb").expect("prune search bar");
    assert!(pruned.state.contains_key("search"));
}

#[test]
fn l1_action_brief_keeps_structure_and_drops_prose_and_feedback() {
    // P0-1 budget: L1 actions are token-lean structural briefs. Bindings live in the target
    // subtree and full action bodies stay in the head IR / L2 context, so prose and pure
    // feedback steps (haptic/toast/dismiss) must not survive the L1 projection.
    let ir: IslandIr = serde_json::from_str(&load_seed_str("habit_pulse")).expect("parse seed");
    let pruned = prune_ir_for_node(&ir, "list_checkins").expect("prune list");

    let brief = pruned
        .actions
        .get("toggle_today_checkin")
        .expect("referenced branch action retained as brief");
    let json = serde_json::to_string(brief).expect("serialize brief");
    assert!(
        json.contains("\"op\":\"branch\""),
        "branch shape retained: {json}"
    );
    assert!(
        json.contains("insert_record"),
        "structural insert retained: {json}"
    );
    assert!(
        json.contains("state.selected_habit"),
        "data mapping retained: {json}"
    );
    assert!(!json.contains("toast"), "feedback op dropped: {json}");
    assert!(!json.contains("haptic"), "feedback op dropped: {json}");
    assert!(
        !json.contains("今日打卡成功"),
        "user-facing prose dropped: {json}"
    );

    let delete_brief = pruned.actions.get("delete_checkin").expect("delete brief");
    assert_eq!(delete_brief.confirm_destructive, Some(true));
    let delete_json = serde_json::to_string(delete_brief).unwrap();
    assert!(delete_json.contains("delete_record"));
    assert!(
        !delete_json.contains("删除后连续天数"),
        "confirm copy dropped"
    );
}

// ---------------------------------------------------------------------------
// P1-5: trace completeness
// ---------------------------------------------------------------------------

#[test]
fn trace_on_attempt_one_success_carries_bytes_and_empty_diagnostics() {
    let storage = HolmStorage::open_in_memory().expect("storage");
    let store = ShaperSessionStore::new();
    let step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "创建每日饮水岛".to_string(),
            },
        )
        .expect("begin");
    let sid = match step {
        ShapeStep::NeedLlm {
            session_id,
            attempt,
            ..
        } => {
            assert_eq!(attempt, 1);
            session_id
        }
        other => panic!("NeedLlm expected: {other:?}"),
    };

    let traced = store
        .step_shape_with_trace(
            &storage,
            &sid,
            L3_CREATE_EXAMPLE_JSON,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("trace step");
    assert!(
        matches!(traced.step, ShapeStep::ReadyForPreview { .. }),
        "expected ready, got {:?}",
        traced.step
    );
    let t = traced.trace;
    assert_eq!(t.attempt, 1);
    assert!(t.prompt_bytes > 0, "prompt_bytes must be recorded");
    assert_eq!(t.ir_context_bytes, 0, "L3 has no IR context bytes");
    assert!(t.diagnostics.is_empty(), "success trace has no diagnostics");
    assert!(t.validation_elapsed_ms < 60_000);
}

#[test]
fn trace_on_attempt_one_failure_carries_gate_code_and_prompt_bytes() {
    let storage = HolmStorage::open_in_memory().expect("storage");
    let store = ShaperSessionStore::new();
    let step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "创建测试岛".to_string(),
            },
        )
        .expect("begin");
    let sid = match step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("NeedLlm expected: {other:?}"),
    };

    let traced = store
        .step_shape_with_trace(&storage, &sid, "not valid json", NOW_MS, TZ_OFFSET_SECS)
        .expect("trace step");
    assert!(matches!(traced.step, ShapeStep::NeedLlm { .. }));
    let t = traced.trace;
    assert_eq!(t.attempt, 1);
    assert!(t.prompt_bytes > 0);
    assert_eq!(t.ir_context_bytes, 0);
    assert!(
        t.diagnostics
            .iter()
            .any(|d| d.code == "llm_output_parse_error"),
        "trace must carry parse diagnostic codes: {:?}",
        t.diagnostics
    );
}

#[test]
fn trace_patch_mode_records_positive_ir_context_bytes() {
    let storage = HolmStorage::open_in_memory().expect("storage");
    install_seed(&storage, "caffeine_tracker");
    let store = ShaperSessionStore::new();
    let step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::PatchIsland {
                    island_id: "caffeine_tracker".to_string(),
                    selected_ir_node_id: Some("card_active_mg".to_string()),
                },
                instruction: "改标题".to_string(),
            },
        )
        .expect("begin patch");
    let sid = match step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("NeedLlm expected: {other:?}"),
    };

    // A parse failure still records the patch session's IR context byte size.
    let traced = store
        .step_shape_with_trace(&storage, &sid, "garbage ###", NOW_MS, TZ_OFFSET_SECS)
        .expect("trace");
    assert!(
        traced.trace.ir_context_bytes > 0,
        "L1 pruned context must have non-zero serialized bytes"
    );
    assert!(traced.trace.prompt_bytes > traced.trace.ir_context_bytes);
}

// ---------------------------------------------------------------------------
// §1.4.6 item 4: five failures then success on attempt 6
// ---------------------------------------------------------------------------

#[test]
fn five_distinct_failures_then_sixth_attempt_succeeds() {
    let storage = HolmStorage::open_in_memory().expect("storage");
    let store = ShaperSessionStore::new();
    let step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "创建每日饮水岛".to_string(),
            },
        )
        .expect("begin");
    let sid = match step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("NeedLlm expected: {other:?}"),
    };

    let parse_blob = "not valid json";
    let wrong_kind = r#"{"kind":"patch","summary":"wrong mode","ops":[]}"#;
    let missing_meta =
        r#"{"kind":"create_island","ir_version":"0.5","schema":{"entities":{}},"views":{}}"#;
    let missing_schema = r#"{"kind":"create_island","ir_version":"0.5","meta":{},"views":{}}"#;
    let missing_views =
        r#"{"kind":"create_island","ir_version":"0.5","meta":{},"schema":{"entities":{}}}"#;
    // Five genuinely distinct non-cycling fingerprints so neither consecutive-3 nor AB-cycle
    // stall detection trips before attempt 6 succeeds.
    let failures = [
        parse_blob,
        wrong_kind,
        missing_meta,
        missing_schema,
        missing_views,
    ];
    for (i, raw) in failures.iter().enumerate() {
        let traced = store
            .step_shape_with_trace(&storage, &sid, raw, NOW_MS, TZ_OFFSET_SECS)
            .expect("heal step");
        assert!(
            matches!(traced.step, ShapeStep::NeedLlm { .. }),
            "failure {i} should request another LLM round: {:?}",
            traced.step
        );
        assert_eq!(traced.trace.attempt, (i + 1) as u8);
    }

    // Attempt 6: canonical valid create -> ReadyForPreview.
    let final_trace = store
        .step_shape_with_trace(
            &storage,
            &sid,
            L3_CREATE_EXAMPLE_JSON,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("sixth attempt");
    assert_eq!(final_trace.trace.attempt, 6);
    assert!(
        matches!(final_trace.step, ShapeStep::ReadyForPreview { .. }),
        "sixth attempt should pass: {:?}",
        final_trace.step
    );

    // The session remains committable.
    let committed = store
        .commit_shape(&storage, &sid, NOW_MS + 10)
        .expect("commit after sixth-attempt success");
    assert_eq!(committed.island_id, "water_tracker");
    assert_eq!(store.active_session_count(), 0);
}

#[test]
fn trace_repairs_are_audited_on_dirty_attempt() {
    let storage = HolmStorage::open_in_memory().expect("storage");
    let store = ShaperSessionStore::new();
    let step = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "建岛".to_string(),
            },
        )
        .expect("begin");
    let sid = match step {
        ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("NeedLlm expected: {other:?}"),
    };
    // Fenced + camelCase + numeric-string drift that the deterministic layer repairs and that
    // ultimately fails a gate (so we observe repairs on a diagnostic trace).
    let dirty = r#"```json
    {"kind":"create_island","ir_version":"0.5",
     "meta":{"island_id":"trace_rep","name":"追踪","icon":"drop.fill","accent":"cyan"},
     "schema":{"entities":{}}, "state":{}, "queries":{},
     "views":{"home":{"id":"home","type":"page","title":"H","children":[
       {"id":"c1","type":"chart","chartType":"Pie","data":"queries.nope","x":"c","y":"total"}
     ]}}, "actions":{}}
    ```"#;
    let traced = store
        .step_shape_with_trace(&storage, &sid, dirty, NOW_MS, TZ_OFFSET_SECS)
        .expect("trace");
    // The fence/key/enum repairs should be audited even though the query ref is invalid.
    let codes: Vec<&str> = traced
        .trace
        .repairs
        .iter()
        .map(|r| r.code.as_str())
        .collect();
    assert!(
        codes.contains(&"strip_code_fence")
            || codes.contains(&"normalize_key_case")
            || codes.contains(&"normalize_enum_value"),
        "expected normalization repairs in trace, got {codes:?}"
    );
    assert!(traced
        .trace
        .diagnostics
        .iter()
        .any(|d| d.code == "unknown_query_ref" || d.code == "unknown_query"));
}
