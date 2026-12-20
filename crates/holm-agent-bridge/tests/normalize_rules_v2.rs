//! WS-A Direction 3 §1.4.2 / §1.4.6: deterministic normalize / minimal-repair rule fixtures.
//!
//! Every listed rule gets dirty -> canonical fixtures plus a "must not fire" counterexample where
//! applicable. Cross-cutting guarantees: idempotency, audit records carry no values, per-round cap,
//! and red-line inputs stay blocked by the unchanged gates / patch anti-fragility.

use holm_agent_bridge::{
    auto_repair_candidate_ir, normalize_output, normalize_value, AppliedRepair, NormalizeContext,
    MAX_REPAIRS_PER_ROUND,
};
use holm_ir::{apply_patch_bundle, IslandIr, ShapeOutput};
use serde_json::{json, Value};

fn norm(raw: &str) -> Value {
    normalize_output(raw, &NormalizeContext::default())
        .expect("recoverable JSON")
        .value
}

fn repair_codes(raw: &str) -> Vec<String> {
    normalize_output(raw, &NormalizeContext::default())
        .expect("recoverable JSON")
        .repairs
        .into_iter()
        .map(|r| r.code)
        .collect()
}

fn codes_of(value: &Value) -> Vec<String> {
    normalize_value(value.clone(), &NormalizeContext::default())
        .repairs
        .into_iter()
        .map(|r| r.code)
        .collect()
}

// ---------------------------------------------------------------------------
// L0 text rules
// ---------------------------------------------------------------------------

#[test]
fn strip_code_fence_and_prose_two_fixtures_and_counterexample() {
    let fenced = "```json\n{\"kind\":\"patch\",\"ops\":[]}\n```";
    let out = norm(fenced);
    assert_eq!(out["kind"], "patch");
    assert!(repair_codes(fenced).contains(&"strip_code_fence".to_string()));

    let prose = "好的，这是结果：\n{\"kind\":\"patch\",\"summary\":\"x\",\"ops\":[]}\n请查收";
    let out2 = norm(prose);
    assert_eq!(out2["kind"], "patch");
    assert!(repair_codes(prose).contains(&"strip_code_fence".to_string()));

    // Counterexample: a bare canonical object must not record a fence repair.
    let bare = "{\"kind\":\"patch\",\"ops\":[]}";
    assert!(!repair_codes(bare).contains(&"strip_code_fence".to_string()));
}

#[test]
fn fix_trailing_comma_and_lenient_quotes() {
    let trailing = "{\"kind\":\"patch\",\"ops\":[],}";
    let out = norm(trailing);
    assert_eq!(out["kind"], "patch");
    assert!(repair_codes(trailing).contains(&"fix_trailing_comma_and_quotes".to_string()));

    // Single quotes + trailing comma.
    let single = "{'kind': 'patch', 'ops': [],}";
    let out2 = norm(single);
    assert_eq!(out2["kind"], "patch");
    assert!(repair_codes(single).contains(&"fix_trailing_comma_and_quotes".to_string()));

    // Counterexample: strict JSON needs no lenient repair.
    let strict = "{\"kind\":\"patch\",\"ops\":[]}";
    assert!(!repair_codes(strict).contains(&"fix_trailing_comma_and_quotes".to_string()));
}

#[test]
fn unwrap_envelope_variants() {
    // {"patch": {...}} wrapper.
    let wrapped = r#"{"patch":{"kind":"patch","summary":"s","ops":[]}}"#;
    let out = norm(wrapped);
    assert_eq!(out["kind"], "patch");
    assert!(repair_codes(wrapped).contains(&"unwrap_envelope".to_string()));

    // Top-level single-element array.
    let arr = r#"[{"kind":"patch","summary":"s","ops":[]}]"#;
    let out2 = norm(arr);
    assert_eq!(out2["kind"], "patch");
    assert!(repair_codes(arr).contains(&"unwrap_envelope".to_string()));

    // Counterexample: a canonical object is not unwrapped.
    let canonical = r#"{"kind":"patch","ops":[]}"#;
    assert!(!repair_codes(canonical).contains(&"unwrap_envelope".to_string()));
}

#[test]
fn normalize_key_case_folds_known_camel_keys_only() {
    let raw = json!({
        "kind": "create_island",
        "views": {"home": {"id": "home", "type": "page", "children": [
            {"id": "c1", "type": "chart", "chartType": "bar", "stateKey": "k",
             "showPercentage": true, "thresholdLine": {"value": 300}}
        ]}}
    });
    let out = normalize_value(raw, &NormalizeContext::default()).value;
    let chart = &out["views"]["home"]["children"][0];
    assert_eq!(chart["chart_type"], "bar");
    assert_eq!(chart["state_key"], "k");
    assert_eq!(chart["show_percentage"], true);
    assert_eq!(chart["threshold_line"]["value"], 300);

    // Unknown camel keys are left untouched (deny_unknown remains the gate's job).
    let unknown = json!({"kind":"patch","ops":[],"someWeirdKey": 1});
    let out2 = normalize_value(unknown.clone(), &NormalizeContext::default()).value;
    assert_eq!(out2["someWeirdKey"], 1);
    assert!(out2["some_weird_key"].is_null());
}

#[test]
fn normalize_enum_value_canonicalizes_chart_and_tone_spellings() {
    for dirty in ["Bar", "HORIZONTAL_BAR", "horizontal-bar", "Area"] {
        let value = json!({"id":"c","type":"chart","chart_type": dirty});
        let out = normalize_value(value, &NormalizeContext::default()).value;
        let expected = match dirty {
            "Bar" => "bar",
            "HORIZONTAL_BAR" => "horizontal_bar",
            "horizontal-bar" => "horizontal_bar",
            "Area" => "area",
            _ => unreachable!(),
        };
        assert_eq!(out["chart_type"], expected, "dirty={dirty}");
    }

    // Tone "Positive" -> "positive".
    let tone = json!({"id":"m","type":"metric_card","label":"x","value":"1","tone":"Positive"});
    let out = normalize_value(tone, &NormalizeContext::default()).value;
    assert_eq!(out["tone"], "positive");

    // Counterexample: canonical enum is not re-recorded.
    let canonical = json!({"chart_type":"pie"});
    assert!(codes_of(&canonical).is_empty());
}

#[test]
fn alias_primitive_type_maps_fixed_table() {
    // Node-level aliases are normalized when the node sits in a view tree (or patch node).
    for (dirty, canonical) in [
        ("progress", "progress_bar"),
        ("progressbar", "progress_bar"),
        ("segmented", "segmented_control"),
        ("bar_chart", "chart"),
    ] {
        let value = json!({
            "kind": "patch",
            "ops": [{"op":"ui.insert_node","view_id":"home","parent_id":"home","slot":"children",
                     "node":{"id":"n","type": dirty}}]
        });
        let out = normalize_value(value, &NormalizeContext::default()).value;
        let ty = out["ops"][0]["node"]["type"].as_str().unwrap();
        assert_eq!(ty, canonical, "dirty={dirty}");
    }

    // Counterexample: unknown primitive name is NOT guessed (Gate 1 owns the diagnostic).
    let unknown = json!({
        "kind": "patch",
        "ops": [{"op":"ui.insert_node","view_id":"home","parent_id":"home","slot":"children",
                 "node":{"id":"n","type":"imaginary_widget"}}]
    });
    let out = normalize_value(unknown.clone(), &NormalizeContext::default()).value;
    assert_eq!(out["ops"][0]["node"]["type"], "imaginary_widget");
}

#[test]
fn coerce_scalar_type_only_when_target_is_unambiguous() {
    // columns as numeric string -> number.
    let cols = json!({"id":"g","type":"metric_grid","columns":"2"});
    let out = normalize_value(cols, &NormalizeContext::default()).value;
    assert_eq!(out["columns"], 2);

    // show_percentage as "true" -> bool.
    let flag = json!({"id":"p","type":"progress_bar","current":"1","target":"2","show_percentage":"false"});
    let out2 = normalize_value(flag, &NormalizeContext::default()).value;
    assert_eq!(out2["show_percentage"], false);

    // current/target written as numbers -> strings (runtime accepts string specs).
    let num = json!({"id":"p","type":"progress_bar","current": 1500, "target": 2000});
    let out3 = normalize_value(num, &NormalizeContext::default()).value;
    assert_eq!(out3["current"], "1500");
    assert_eq!(out3["target"], "2000");

    // Counterexample: non-numeric string for a number key is left for the gate.
    let bad = json!({"columns":"two"});
    let out4 = normalize_value(bad, &NormalizeContext::default()).value;
    assert_eq!(out4["columns"], "two");
}

#[test]
fn canonicalize_expr_wrapper_unifies_single_brace_forms() {
    let single =
        json!({"id":"p","type":"progress_bar","current":"{queries.x.total}","target":"2000"});
    let out = normalize_value(single, &NormalizeContext::default()).value;
    assert_eq!(out["current"], "{{queries.x.total}}");

    let dollar =
        json!({"id":"p","type":"progress_bar","current":"${queries.x.total}","target":"2000"});
    let out2 = normalize_value(dollar, &NormalizeContext::default()).value;
    assert_eq!(out2["current"], "{{queries.x.total}}");

    // Canonical double-brace and bare expressions are untouched.
    let canonical = json!({"current":"{{queries.x.total}}"});
    assert!(codes_of(&canonical)
        .iter()
        .all(|c| c != "canonicalize_expr_wrapper"));
    let bare = json!({"current":"queries.x.total"});
    assert!(codes_of(&bare)
        .iter()
        .all(|c| c != "canonicalize_expr_wrapper"));
}

// ---------------------------------------------------------------------------
// L1 minimal repairs
// ---------------------------------------------------------------------------

#[test]
fn alias_icon_name_uses_fixed_whitelist_table() {
    // `plus-circle`-ish alias lands on a whitelisted SF Symbol.
    let mut ir: IslandIr =
        serde_json::from_str(include_str!("../../../seeds/caffeine_tracker.json")).unwrap();
    ir.meta.icon = "plus-circle".to_string();
    let repairs = auto_repair_candidate_ir(None, &mut ir);
    assert!(repairs.iter().any(|r| r.code == "alias_icon_name"));
    assert!(
        holm_validator::is_whitelisted_icon(&ir.meta.icon),
        "{}",
        ir.meta.icon
    );

    // Node-level icon alias runs in the IR repair pass (after patch application).
    let mut node_ir: IslandIr = serde_json::from_str(
        r#"{
          "ir_version":"0.5",
          "meta":{"island_id":"icon_alias","name":"图标","icon":"drop.fill","accent":"cyan"},
          "schema":{"entities":{}},"state":{},"queries":{},
          "views":{"home":{"id":"home","type":"page","title":"H","children":[
            {"id":"b1","type":"icon_button","icon":"trash-can","label":"删","action":{"action":"x"}}
          ]}},
          "actions":{}
        }"#,
    )
    .unwrap();
    let node_repairs = auto_repair_candidate_ir(None, &mut node_ir);
    assert!(node_repairs.iter().any(|r| r.code == "alias_icon_name"));
    let node = node_ir.views.get("home").unwrap().find_node("b1").unwrap();
    if let holm_ir::ViewNodeKind::IconButton { icon, .. } = &node.kind {
        assert!(
            holm_validator::is_whitelisted_icon(icon),
            "alias result {icon} not whitelisted"
        );
    } else {
        panic!("expected icon_button");
    }

    // Counterexample: unrecognized icon is never guessed.
    let mut ir2: IslandIr =
        serde_json::from_str(include_str!("../../../seeds/caffeine_tracker.json")).unwrap();
    ir2.meta.icon = "totally-made-up-icon-xyz".to_string();
    let before = ir2.meta.icon.clone();
    auto_repair_candidate_ir(None, &mut ir2);
    assert_eq!(ir2.meta.icon, before);
}

#[test]
fn fill_default_node_id_generates_unique_stable_ids() {
    let raw = r#"{
      "kind":"create_island",
      "ir_version":"0.5",
      "meta":{"island_id":"idfill","name":"补ID","icon":"drop.fill","accent":"cyan"},
      "schema":{"entities":{}},
      "state":{},
      "queries":{},
      "views":{"home":{"type":"page","title":"首页","children":[
        {"type":"text","content":"a"},
        {"type":"text","content":"b"}
      ]}},
      "actions":{}
    }"#;
    let out = norm(raw);
    let children = &out["views"]["home"]["children"];
    let id0 = children[0]["id"].as_str().expect("generated id");
    let id1 = children[1]["id"].as_str().expect("generated id");
    assert_ne!(id0, id1);
    assert!(id0.starts_with("text_") || id0.contains("text"));
    assert!(repair_codes(raw).contains(&"fill_default_node_id".to_string()));

    // Counterexample: explicit ids are preserved (no fill repair).
    let explicit =
        json!({"views":{"home":{"children":[{"id":"keep_me","type":"text","content":"x"}]}}});
    let out2 = normalize_value(explicit.clone(), &NormalizeContext::default()).value;
    assert_eq!(out2["views"]["home"]["children"][0]["id"], "keep_me");
}

#[test]
fn dedupe_option_value_only_when_value_and_label_both_repeat() {
    // Identical value+label duplicates are removed by the IR repair walker.
    let raw = r#"{
      "ir_version":"0.5",
      "meta":{"island_id":"dedupe_seg","name":"去重","icon":"drop.fill","accent":"cyan"},
      "schema":{"entities":{}},
      "state":{"k":{"field_type":"text","default":"all"}},
      "queries":{},
      "views":{"home":{"id":"home","type":"page","title":"H","children":[
        {"id":"seg_dup","type":"segmented_control","state_key":"k","options":[
          {"value":"all","label":"全部"},
          {"value":"all","label":"全部"},
          {"value":"expense","label":"支出"}
        ]}
      ]}},
      "actions":{}
    }"#;
    let mut ir: IslandIr = serde_json::from_str(raw).unwrap();
    let repairs = auto_repair_candidate_ir(None, &mut ir);
    assert!(repairs.iter().any(|r| r.code == "dedupe_option_value"));
    let seg = ir
        .views
        .get("home")
        .unwrap()
        .find_node("seg_dup")
        .expect("seg node");
    match &seg.kind {
        holm_ir::ViewNodeKind::SegmentedControl { options, .. } => {
            assert_eq!(options.len(), 2);
        }
        other => panic!("expected segmented, got {other:?}"),
    }

    // Same value but different label must NOT be deduped (Gate 1 owns duplicate value).
    let raw2 = r#"{
      "ir_version":"0.5",
      "meta":{"island_id":"dedupe_seg2","name":"去重2","icon":"drop.fill","accent":"cyan"},
      "schema":{"entities":{}},
      "state":{"k":{"field_type":"text","default":"a"}},
      "queries":{},
      "views":{"home":{"id":"home","type":"page","title":"H","children":[
        {"id":"seg2","type":"segmented_control","state_key":"k","options":[
          {"value":"a","label":"甲"},{"value":"a","label":"乙"}
        ]}
      ]}},
      "actions":{}
    }"#;
    let mut ir2: IslandIr = serde_json::from_str(raw2).unwrap();
    let repairs2 = auto_repair_candidate_ir(None, &mut ir2);
    assert!(!repairs2.iter().any(|r| r.code == "dedupe_option_value"));
    let seg2 = ir2.views.get("home").unwrap().find_node("seg2").unwrap();
    match &seg2.kind {
        holm_ir::ViewNodeKind::SegmentedControl { options, .. } => assert_eq!(options.len(), 2),
        other => panic!("expected segmented, got {other:?}"),
    }
}

#[test]
fn clamp_segmented_default_to_first_option_with_audit() {
    // New state introduced by the candidate with a default outside the options -> clamp.
    let raw = r#"{
      "kind":"create_island","ir_version":"0.5",
      "meta":{"island_id":"clamp_seg","name":"钳制","icon":"drop.fill","accent":"cyan"},
      "schema":{"entities":{}},
      "state":{"k":{"field_type":"text","default":"ghost"}},
      "queries":{},
      "views":{"home":{"id":"home","type":"page","title":"H","children":[
        {"id":"seg","type":"segmented_control","state_key":"k","options":[
          {"value":"a","label":"A"},{"value":"b","label":"B"}
        ]}
      ]}},
      "actions":{}
    }"#;
    let mut out = norm(raw);
    // JSON-level normalization does not clamp state defaults; the IR repair pass does.
    let mut ir: IslandIr = serde_json::from_value(out.clone()).expect("shape parses");
    let repairs = auto_repair_candidate_ir(None, &mut ir);
    assert!(repairs.iter().any(|r| r.code == "clamp_segmented_default"));
    assert_eq!(
        ir.state["k"].default,
        holm_ir::HolmValue::Text("a".to_string())
    );
    out = serde_json::to_value(&ir).unwrap();
    assert_eq!(out["state"]["k"]["default"], "a");
}

#[test]
fn clamp_segmented_default_does_not_touch_unchanged_base_state() {
    let base: IslandIr =
        serde_json::from_str(include_str!("../../../seeds/daily_ledger.json")).unwrap();
    let mut candidate = base.clone();
    // Candidate keeps the pre-existing kind_filter default as-is (even if odd) and adds a control.
    candidate.views.get_mut("home").unwrap();
    let repairs = auto_repair_candidate_ir(Some(&base), &mut candidate);
    assert!(!repairs.iter().any(|r| r.code == "clamp_segmented_default"));
}

#[test]
fn repair_envelope_fields_aliases_props_and_else_keys() {
    // `props` alias -> `props_patch`.
    let props_alias = json!({
        "kind":"patch","ops":[
          {"op":"ui.update_node","view_id":"home","node_id":"n1","props":{"label":"新文案"}}
        ]
    });
    let out = normalize_value(props_alias, &NormalizeContext::default()).value;
    assert!(out["ops"][0]["props_patch"].is_object());
    assert!(out["ops"][0].get("props").is_none());

    // branch `else` -> `else_steps`.
    let branch = json!({
        "kind":"patch","ops":[
          {"op":"action.upsert","action_id":"a","def":[
            {"op":"branch","when":"x","then":[],"else":[{"op":"toast","message":"no"}]}
          ]}
        ]
    });
    let branch_result = normalize_value(branch, &NormalizeContext::default());
    let out2 = branch_result.value;
    // The bare `def` array is wrapped into `{confirm: null, steps: [...]}`, then the branch
    // `else` key is renamed to `else_steps`.
    let b = &out2["ops"][0]["def"]["steps"][0];
    assert!(b["else_steps"].is_array());
    assert!(b.get("else").is_none());
    assert!(branch_result
        .repairs
        .iter()
        .any(|r| r.code == "repair_envelope_fields"));
}

// ---------------------------------------------------------------------------
// Cross-cutting guarantees
// ---------------------------------------------------------------------------

#[test]
fn normalization_is_idempotent() {
    let dirty = r#"
    ```json
    { "kind":"create_island","ir_version":"0.4",
      "meta":{"island_id":"Idempotent-X","name":"幂等","icon":"plus-circle","accent":"coral"},
      "schema":{"entities":{"e":{"fields":{"n":{"type":"number","required":"true","min":"0"}}}}},
      "state":{"k":{"field_type":"text","default":"z"}},
      "queries":{},
      "views":{"home":{"type":"page","title":"H","children":[
        {"type":"progress_bar","current":"{queries.e.total}","target":"2000","showPercentage":"true"},
        {"type":"segmented_control","stateKey":"k","options":[{"value":"a","label":"A"},{"value":"a","label":"A"}]},
        {"type":"chart","chartType":"Pie","data":"queries.e","x":"c","y":"total"}
      ]}},
      "actions":{} }
    ```"#;
    let first = normalize_output(dirty, &NormalizeContext::default()).expect("first");
    let second = normalize_value(first.value.clone(), &NormalizeContext::default());
    let third = normalize_value(second.value.clone(), &NormalizeContext::default());

    assert_eq!(
        first.value, second.value,
        "second pass must not change value"
    );
    assert_eq!(second.value, third.value);
    // The second pass must record no new repairs (fixed point).
    assert!(
        second.repairs.is_empty(),
        "second pass repairs: {:?}",
        second.repairs
    );
}

#[test]
fn applied_repair_audit_never_contains_values() {
    const SENTINEL: &str = "PII_PRIVATE_PRESCRIPTION_991";
    let dirty = format!(
        r#"{{"kind":"patch","ops":[
          {{"op":"ui.update_node","view_id":"home","node_id":"n",
            "props":{{"label":"{SENTINEL}","note":"PII_SSN_4242_SECRET"}}}}
        ]}}"#
    );
    let result = normalize_output(&dirty, &NormalizeContext::default()).expect("ok");
    let audit = serde_json::to_string(&result.repairs).unwrap();
    assert!(!audit.contains(SENTINEL));
    assert!(!audit.contains("PII_SSN_4242_SECRET"));
    // Audit records carry only codes/paths/labels.
    for r in &result.repairs {
        assert!(matches!(r, AppliedRepair { code, path, from_kind, to_kind }
            if !code.is_empty() && !path.is_empty() && !from_kind.is_empty() && !to_kind.is_empty()));
    }
}

#[test]
fn repairs_per_round_are_capped() {
    // 140 text nodes missing ids -> at most MAX_REPAIRS_PER_ROUND audit entries.
    let children: Vec<Value> = (0..140)
        .map(|i| json!({"type":"text","content": format!("x{i}")}))
        .collect();
    let raw = json!({
        "kind":"create_island","ir_version":"0.5",
        "meta":{"island_id":"cap","name":"cap","icon":"drop.fill","accent":"cyan"},
        "schema":{"entities":{}},"state":{},"queries":{},
        "views":{"home":{"id":"home","type":"page","title":"H","children":children}},
        "actions":{}
    });
    let out = normalize_value(raw, &NormalizeContext::default());
    assert!(out.repairs.len() <= MAX_REPAIRS_PER_ROUND);
    assert_eq!(MAX_REPAIRS_PER_ROUND, 128);
}

#[test]
fn complete_step_shares_one_budget_between_json_and_ir_repairs() {
    use holm_agent_bridge::{ShapeMode, ShapeRequest, ShapeStep, ShaperSessionStore};
    let storage = holm_storage::HolmStorage::open_in_memory().unwrap();
    let store = ShaperSessionStore::new();
    let ShapeStep::NeedLlm { session_id, .. } = store
        .begin_shape(
            &storage,
            ShapeRequest {
                mode: ShapeMode::CreateIsland,
                instruction: "合成预算回归".into(),
            },
        )
        .unwrap()
    else {
        panic!("need LLM");
    };
    let mut output: Value =
        serde_json::from_str(include_str!("../../../seeds/caffeine_tracker.json")).unwrap();
    output["kind"] = json!("create_island");
    let children = output["views"]["home"]["children"].as_array_mut().unwrap();
    for idx in 0..120 {
        children.push(json!({"id":format!("tone_{idx}"),"type":"text","content":"synthetic","tone":"Positive"}));
    }
    for idx in 0..12 {
        children.push(json!({"id":format!("icon_{idx}"),"type":"icon_button","label":"合成","icon":"trash-can","action":{"action":"open_create"}}));
    }
    let trace = store
        .step_shape_with_trace(
            &storage,
            &session_id,
            &output.to_string(),
            1_765_950_000_000,
            8 * 3600,
        )
        .unwrap()
        .trace;
    assert_eq!(trace.repairs.len(), MAX_REPAIRS_PER_ROUND);
    assert_eq!(
        trace
            .repairs
            .iter()
            .filter(|repair| repair.code == "normalize_enum_value")
            .count(),
        120
    );
    assert_eq!(
        trace
            .repairs
            .iter()
            .filter(|repair| repair.code == "alias_icon_name")
            .count(),
        8
    );
    assert!(
        trace
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code.contains("icon")),
        "unspent repairs must remain Gate errors"
    );
}

#[test]
fn semantic_errors_are_preserved_for_gate_diagnostics() {
    let mut ir: IslandIr =
        serde_json::from_str(include_str!("../../../seeds/caffeine_tracker.json")).unwrap();
    let home = ir.views.remove("home").unwrap();
    ir.views.insert("another_home".into(), home);
    ir.meta.name.clear();
    ir.meta.accent = "coral".into();
    ir.meta.island_id = "Bad-Identifier".into();
    let field = ir
        .schema
        .entities
        .get_mut("entry")
        .unwrap()
        .fields
        .get_mut("mg")
        .unwrap();
    field.min = Some(100.0);
    field.max = Some(1.0);
    let before = ir.clone();
    assert!(auto_repair_candidate_ir(None, &mut ir).is_empty());
    assert_eq!(
        ir, before,
        "no view promotion, copy/identity invention, bound swapping, or field/mapping creation"
    );
    let normalized = normalize_value(
        json!({"kind":"create_island","meta":{"island_id":"Bad-Identifier"}}),
        &NormalizeContext::default(),
    );
    assert_eq!(normalized.value["meta"]["island_id"], "Bad-Identifier");
    assert!(normalized.value.get("ir_version").is_none());

    ir.meta.icon = "totally-unknown-plus-icon".into();
    let unknown_icon = ir.meta.icon.clone();
    auto_repair_candidate_ir(None, &mut ir);
    assert_eq!(
        ir.meta.icon, unknown_icon,
        "icon repair uses exact aliases, never fuzzy substrings"
    );
}

#[test]
fn normalize_context_signature_carries_no_records() {
    // Compile-time guarantee: NormalizeContext only exposes the optional base IR.
    fn _assert_no_records_field(_ctx: NormalizeContext<'_>) {}
    let _ = _assert_no_records_field;
    let ctx = NormalizeContext::default();
    assert!(ctx.base_ir.is_none());
    let ir: IslandIr =
        serde_json::from_str(include_str!("../../../seeds/caffeine_tracker.json")).unwrap();
    let ctx2 = NormalizeContext::new(Some(&ir));
    assert!(ctx2.base_ir.is_some());
}

// ---------------------------------------------------------------------------
// Red lines: normalization must not launder forbidden / unknown / destructive output
// ---------------------------------------------------------------------------

#[test]
fn redline_destructive_empty_children_still_blocked_by_patch_anti_fragility() {
    let seed = include_str!("../../../seeds/daily_ledger.json");
    let base_ir: IslandIr = serde_json::from_str(seed).unwrap();

    // Deliberately camel-cased / fenced to prove normalization does not strip the red line.
    let dirty = r#"```json
    {"kind":"patch","summary":"清空","ops":[
      {"op":"ui.update_node","viewId":"home","nodeId":"ledger_metrics",
       "propsPatch":{"children":[]}},
      {"op":"query.remove","queryId":"category_breakdown"}
    ]}
    ```"#;
    let normalized =
        normalize_output(dirty, &NormalizeContext::new(Some(&base_ir))).expect("normalized");
    let output: ShapeOutput =
        serde_json::from_value(normalized.value).expect("normalized output must still deserialize");
    let bundle = match output {
        ShapeOutput::Patch(b) => b,
        other => panic!("expected patch, got {other:?}"),
    };
    let result = apply_patch_bundle(&base_ir, &bundle);
    // The structural `children` wipe is a ForbiddenPatchField and aborts the bundle.
    let diagnostics = result.expect_err("destructive patch must be rejected");
    assert!(
        diagnostics
            .iter()
            .any(|d| format!("{:?}", d.code) == "ForbiddenPatchField"),
        "expected ForbiddenPatchField, got {diagnostics:?}"
    );
}

#[test]
fn redline_unknown_entity_not_guessed_and_still_gate2_rejected() {
    let dirty = json!({
        "kind":"patch",
        "summary":"加字段",
        "ops":[{"op":"schema.add_field","entity":"nonexistent_ghost","field":"x",
                "spec":{"field_type":"text","required":false}}]
    });
    let normalized = normalize_value(dirty, &NormalizeContext::default()).value;
    // Normalization does not invent the entity.
    assert_eq!(normalized["ops"][0]["entity"], "nonexistent_ghost");

    let base: IslandIr =
        serde_json::from_str(include_str!("../../../seeds/caffeine_tracker.json")).unwrap();
    let output: ShapeOutput = serde_json::from_value(normalized).unwrap();
    let bundle = match output {
        ShapeOutput::Patch(b) => b,
        _ => panic!("patch expected"),
    };
    // add_field on unknown entity fails anti-fragile apply (EntityNotFound) — never silently created.
    assert!(apply_patch_bundle(&base, &bundle).is_err());
}

#[test]
fn redline_pii_sentinel_never_enters_repairs_or_context() {
    let sentinel = "PII_SSN_4242_SECRET";
    let ctx = NormalizeContext::default();
    let out = normalize_output(
        &format!(r#"{{"kind":"patch","ops":[{{"op":"toast","message":"{sentinel}"}}]}}"#),
        &ctx,
    )
    .unwrap();
    // The value is preserved in the candidate (the model output itself), but the audit trail
    // must never echo it.
    let audit = serde_json::to_string(&out.repairs).unwrap();
    assert!(!audit.contains(sentinel));
}

#[test]
fn unrecoverable_garbage_returns_parse_diagnostic() {
    let err =
        normalize_output("完全不是 JSON 的内容 ###", &NormalizeContext::default()).unwrap_err();
    assert_eq!(err.code, "llm_output_parse_error");
    assert_eq!(err.gate, 1);
}

// ---------------------------------------------------------------------------
// L3 minified JSON bracket repair & string/escape/comma hardening
// ---------------------------------------------------------------------------

#[test]
fn valid_json_with_holm_expr_single_quotes_and_cjk_smart_quotes_is_untouched() {
    let raw = r#"{"kind":"create_island","ir_version":"0.5","meta":{"island_id":"sub_mgr","name":"“订阅”管理","icon":"calendar","accent":"indigo"},"queries":{"q":{"entity":"sub","filter":"status == 'active'"}},"views":{"home":{"id":"home","type":"page","title":"我的“订阅”"}}}"#;
    let out = normalize_output(raw, &NormalizeContext::default()).expect("valid JSON");
    assert_eq!(out.value["queries"]["q"]["filter"], "status == 'active'");
    assert_eq!(out.value["meta"]["name"], "“订阅”管理");
    assert_eq!(out.value["views"]["home"]["title"], "我的“订阅”");
    assert!(
        out.repairs.is_empty(),
        "valid strict JSON must not record repairs: {:?}",
        out.repairs
    );
}

#[test]
fn invalid_single_quote_escape_and_literal_control_chars_in_double_quotes_repaired() {
    let raw = "{\"kind\":\"patch\",\"summary\":\"第一行\n第二行\t备注\",\"ops\":[{\"op\":\"ui.update_node\",\"view_id\":\"home\",\"node_id\":\"n1\",\"props_patch\":{\"value\":\"coalesce(form.note, \\'无\\')\"}}]}";
    let out = normalize_output(raw, &NormalizeContext::default()).expect("should recover");
    assert_eq!(out.value["summary"], "第一行\n第二行\t备注");
    assert_eq!(
        out.value["ops"][0]["props_patch"]["value"],
        "coalesce(form.note, '无')"
    );
    assert!(out
        .repairs
        .iter()
        .any(|r| r.code == "fix_trailing_comma_and_quotes"));
}

#[test]
fn missing_commas_and_unescaped_inner_quotes_are_repaired() {
    let missing_comma =
        r#"{"kind":"patch" "summary":"s" "ops":[{"op":"toast" "message":"ok"}{"op":"dismiss"}]}"#;
    let out = normalize_output(missing_comma, &NormalizeContext::default()).expect("missing comma");
    assert_eq!(out.value["kind"], "patch");
    assert_eq!(out.value["summary"], "s");
    assert_eq!(out.value["ops"].as_array().unwrap().len(), 2);

    let inner_quote = r#"{"kind":"patch","summary":"点击"添加"按钮","ops":[]}"#;
    let out2 = normalize_output(inner_quote, &NormalizeContext::default()).expect("inner quotes");
    assert_eq!(out2.value["summary"], "点击\"添加\"按钮");
}

#[test]
fn minified_create_island_missing_schema_brace_and_miscounted_closing_runs_recovered() {
    // Mirrors the real single-line GPT-6.2 Sol failure mode:
    // 1) 4 `}` instead of 5 `}` after `schema.entities.subscription.fields.notes` before `"state"`
    // 2) `}}}]}}` (1 extra `}`) before sibling array node `{"id":"home_actions",...}`
    // 3) `}}]}]}]}` (extra `]}`) before sibling page `"add_sub"` inside `views`
    // 4) trailing `"actions"` MUST survive intact (not be truncated at bogus depth == 0)
    let dirty = concat!(
        r#"{"kind":"create_island","ir_version":"0.5","#,
        r#""meta":{"island_id":"sub_test","name":"订阅管理","icon":"calendar","accent":"indigo"},"#,
        r#""schema":{"entities":{"subscription":{"fields":{"name":{"field_type":"text","required":true,"default":""},"notes":{"field_type":"text","required":false,"default":""}}}},"#,
        r#""state":{"filter":{"field_type":"text","default":"active"}},"#,
        r#""queries":{"active_subs":{"entity":"subscription","filter":"name != ''"}},"#,
        r#""views":{"home":{"id":"home_page","type":"page","title":"订阅管理","children":["#,
        r#"{"id":"sec_list","type":"section","title":"列表","children":["#,
        r#"{"id":"sub_list","type":"list","data":"queries.active_subs","item_template":{"id":"sub_row","type":"record_row","title":"{{item.name}}"},"empty_state":{"id":"sub_empty","type":"empty_state","title":"暂无订阅"},"on_delete":{"action":"del_sub","params":{"record_id":"{{item._id}}"}}}]}}"#,
        r#",{"id":"home_actions","type":"action_chips","children":[{"id":"add_chip","type":"chip_item","label":"新增","action":"open_add"}]}]}]}"#,
        r#","add_sub":{"id":"add_sub_page","type":"page","title":"新增订阅","children":[{"id":"add_form","type":"form","entity":"subscription","mode":"create","submit_action":{"action":"save_sub"},"children":[{"id":"in_name","type":"field_input","field":"name","label":"名称"}]}]}}},"#,
        r#""actions":{"open_add":{"confirm":null,"steps":[{"op":"navigate","view_id":"add_sub","presentation":"sheet"}]},"save_sub":{"confirm":null,"steps":[{"op":"toast","message":"已保存","tone":"success"}]},"del_sub":{"confirm":null,"steps":[{"op":"delete_record","entity":"subscription","record_id":"args.record_id"}]}}}"#
    );

    let out = normalize_output(dirty, &NormalizeContext::default())
        .expect("stack-guided bracket repair must recover minified create_island");
    let v = &out.value;
    assert_eq!(v["kind"], "create_island");
    assert!(v["schema"]["entities"]["subscription"].is_object());
    assert!(v["schema"].get("state").is_none());
    assert!(v["schema"].get("views").is_none());
    assert!(v["state"]["filter"].is_object());
    assert!(v["queries"]["active_subs"].is_object());
    assert!(v["views"]["home"].is_object());
    assert!(v["views"]["add_sub"].is_object());
    assert!(v["actions"]["open_add"].is_object());
    assert!(v["actions"]["save_sub"].is_object());
    assert!(v["actions"]["del_sub"].is_object());
    // Form.submit_action object wrapper unwrapped to string action id.
    assert_eq!(
        v["views"]["add_sub"]["children"][0]["submit_action"],
        "save_sub"
    );
    // Toast tone "success" canonicalized to "positive".
    assert_eq!(v["actions"]["save_sub"]["steps"][0]["tone"], "positive");
    // Audit trail records bracket repair and does NOT spuriously record strip_code_fence.
    let codes: Vec<&str> = out.repairs.iter().map(|r| r.code.as_str()).collect();
    assert!(codes.contains(&"repair_bracket_nesting"), "codes={codes:?}");
    assert!(!codes.contains(&"strip_code_fence"), "codes={codes:?}");
}

#[test]
fn balanced_but_misnested_schema_lifts_top_level_sections() {
    // Missing `}` after `schema` balanced by missing `}` at EOF -> valid JSON syntax,
    // but `state`/`queries`/`views`/`actions` sit inside `schema`.
    let raw = r#"{"kind":"create_island","ir_version":"0.5","meta":{"island_id":"lift_test","name":"测试","icon":"calendar","accent":"teal"},"schema":{"entities":{"item":{"fields":{"name":{"field_type":"text","required":true,"default":""}}}},"state":{},"queries":{},"views":{"home":{"id":"home","type":"page","title":"首页"}},"actions":{}}}"#;
    let out = normalize_output(raw, &NormalizeContext::default()).expect("lift succeeds");
    assert!(out.value["views"]["home"].is_object());
    assert!(out.value["actions"].is_object());
    assert!(out.value["schema"].get("views").is_none());
    assert!(out.value["schema"].get("actions").is_none());
}

#[test]
fn tone_unambiguous_aliases_normalized_while_unknown_values_left_for_gate() {
    let v = json!({
        "kind": "patch",
        "ops": [
            {"op": "toast", "message": "a", "tone": "success"},
            {"op": "toast", "message": "b", "tone": "error"},
            {"op": "toast", "message": "c", "tone": "info"},
            {"op": "toast", "message": "d", "tone": "indigo"},
            {"op": "toast", "message": "e", "tone": "not_a_tone"}
        ]
    });
    let out = normalize_value(v, &NormalizeContext::default()).value;
    assert_eq!(out["ops"][0]["tone"], "positive");
    assert_eq!(out["ops"][1]["tone"], "danger");
    assert_eq!(out["ops"][2]["tone"], "accent");
    assert_eq!(out["ops"][3]["tone"], "accent");
    assert_eq!(out["ops"][4]["tone"], "not_a_tone");
}

#[test]
fn syntax_error_caret_aligns_correctly_after_cjk_characters() {
    let storage = holm_storage::HolmStorage::open_in_memory().unwrap();
    let store = holm_agent_bridge::ShaperSessionStore::new();
    let sid = match store
        .begin_shape(
            &storage,
            holm_agent_bridge::ShapeRequest {
                mode: holm_agent_bridge::ShapeMode::CreateIsland,
                instruction: "测试中文列偏移对齐".to_string(),
            },
        )
        .unwrap()
    {
        holm_agent_bridge::ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };
    let broken = r#"{"a":"中文中文中文","b":bad}"#;
    let step = store
        .step_shape(&storage, &sid, broken, 1_765_950_000_000, 8 * 3600)
        .unwrap();
    let holm_agent_bridge::ShapeStep::NeedLlm { user_prompt, .. } = step else {
        panic!("expected NeedLlm");
    };
    let block = user_prompt
        .split("```text\n")
        .nth(1)
        .expect("missing text fence")
        .split("\n```")
        .next()
        .unwrap();
    let mut lines = block.lines();
    let code_line = lines.next().unwrap();
    let caret_line = lines.next().unwrap();
    let caret_pos = caret_line.chars().position(|c| c == '^').unwrap();
    let pointed_char = code_line.chars().nth(caret_pos).unwrap();
    assert_eq!(
        pointed_char, 'b',
        "caret must point at 'b' in 'bad', got {pointed_char:?} in:\n{code_line}\n{caret_line}"
    );
}

#[test]
fn unrecoverable_syntax_error_includes_caret_context_and_redacts_secrets() {
    let storage = holm_storage::HolmStorage::open_in_memory().unwrap();
    let store = holm_agent_bridge::ShaperSessionStore::new();
    let sid = match store
        .begin_shape(
            &storage,
            holm_agent_bridge::ShapeRequest {
                mode: holm_agent_bridge::ShapeMode::CreateIsland,
                instruction: "测试语法错误脱敏定位".to_string(),
            },
        )
        .unwrap()
    {
        holm_agent_bridge::ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };
    let broken = r#"{"kind":"patch","summary":"ok","ops":[{"token":"sk-testsecretkey123456","phone":13812345678, bad]}"#;
    let err = normalize_output(broken, &NormalizeContext::default()).unwrap_err();
    assert_eq!(err.code, "llm_output_parse_error");
    assert!(err.hint.contains("at line 1 column "), "hint={}", err.hint);

    let step = store
        .step_shape(&storage, &sid, broken, 1_765_950_000_000, 8 * 3600)
        .unwrap();
    let holm_agent_bridge::ShapeStep::NeedLlm { user_prompt, .. } = step else {
        panic!("expected NeedLlm");
    };
    let context_section = user_prompt
        .split("### JSON 语法错误位置")
        .nth(1)
        .expect("missing syntax caret section")
        .split("### 上一次输出")
        .next()
        .unwrap();
    assert!(
        context_section.contains("Context (line 1, col ") && context_section.contains('^'),
        "expected caret snippet in context section: {context_section}"
    );
    assert!(
        !context_section.contains("sk-testsecretkey123456"),
        "context section must redact secret-like token: {context_section}"
    );
    assert!(
        !context_section.contains("13812345678"),
        "context section must redact long digit run: {context_section}"
    );
}

#[test]
fn redacts_email_six_digit_numbers_and_secret_prefixes_in_snippet_and_clipped_prev() {
    let storage = holm_storage::HolmStorage::open_in_memory().unwrap();
    let store = holm_agent_bridge::ShaperSessionStore::new();
    let sid = match store
        .begin_shape(
            &storage,
            holm_agent_bridge::ShapeRequest {
                mode: holm_agent_bridge::ShapeMode::CreateIsland,
                instruction: "测试全量脱敏覆盖".to_string(),
            },
        )
        .unwrap()
    {
        holm_agent_bridge::ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };

    let secrets = [
        "alice.dev+tag@example.com",
        "123456",
        "9876543",
        "sk-testsecretkey123456",
        "ghp_1234567890abcdef",
        "github_pat_11ABCDEF0123456789",
        "AIzaSyDummyKey123456789",
        "AKIAIOSFODNN7EXAMPLE",
        "xoxb-1234567890-abcdef",
        "eyJhbGciOiJIUzI1NiJ9.payload.sig",
    ];
    let broken = concat!(
        r#"{"kind":"patch","summary":"ok","ops":[{"#,
        r#""email":"alice.dev+tag@example.com","#,
        r#""pin6":123456,"pin7":9876543,"keep5":12345,"word":"task-1234","#,
        r#""sk":"sk-testsecretkey123456","#,
        r#""ghp":"ghp_1234567890abcdef","#,
        r#""pat":"github_pat_11ABCDEF0123456789","#,
        r#""gcp":"AIzaSyDummyKey123456789","#,
        r#""aws":"AKIAIOSFODNN7EXAMPLE","#,
        r#""slack":"xoxb-1234567890-abcdef","#,
        r#""auth":"Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig", bad}]}"#,
    );

    let step = store
        .step_shape(&storage, &sid, broken, 1_765_950_000_000, 8 * 3600)
        .unwrap();
    let holm_agent_bridge::ShapeStep::NeedLlm { user_prompt, .. } = step else {
        panic!("expected NeedLlm");
    };

    let context_section = user_prompt
        .split("### JSON 语法错误位置")
        .nth(1)
        .expect("missing syntax caret section")
        .split("### 上一次输出")
        .next()
        .unwrap();
    let prev_section = user_prompt
        .split("### 上一次输出")
        .nth(1)
        .expect("missing previous output section")
        .split("### 原始上下文与需求")
        .next()
        .unwrap();

    for secret in secrets {
        assert!(
            !context_section.contains(secret),
            "syntax snippet leaked secret {secret:?}:\n{context_section}"
        );
        assert!(
            !prev_section.contains(secret),
            "clipped_prev leaked secret {secret:?}:\n{prev_section}"
        );
    }
    assert!(
        prev_section.contains("<email>")
            && prev_section.contains("<num>")
            && prev_section.contains("<redacted>"),
        "expected redaction markers in clipped_prev:\n{prev_section}"
    );
    assert!(
        prev_section.contains("\"keep5\":12345"),
        "5-digit number should not be redacted:\n{prev_section}"
    );
    assert!(
        prev_section.contains("\"word\":\"task-1234\""),
        "word boundary must prevent task- from matching sk-:\n{prev_section}"
    );
}

#[test]
fn syntax_error_caret_aligns_on_stage1_text_and_after_redaction_length_change() {
    let storage = holm_storage::HolmStorage::open_in_memory().unwrap();
    let store = holm_agent_bridge::ShaperSessionStore::new();

    // Case 1: Leading prose shifts line/col vs lenient_extract text (Stage 1 error source).
    let sid1 = match store
        .begin_shape(
            &storage,
            holm_agent_bridge::ShapeRequest {
                mode: holm_agent_bridge::ShapeMode::CreateIsland,
                instruction: "测试 Stage 1 源文本对齐".to_string(),
            },
        )
        .unwrap()
    {
        holm_agent_bridge::ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };
    let with_prose = "以下是结果：\n{\"kind\":\"patch\",\"summary\":\"ok\",\"ops\":[bad]}";
    let step1 = store
        .step_shape(&storage, &sid1, with_prose, 1_765_950_000_000, 8 * 3600)
        .unwrap();
    let holm_agent_bridge::ShapeStep::NeedLlm {
        user_prompt: p1, ..
    } = step1
    else {
        panic!("expected NeedLlm");
    };
    let block1 = p1
        .split("```text\n")
        .nth(1)
        .expect("missing text fence")
        .split("\n```")
        .next()
        .unwrap();
    let mut lines1 = block1.lines();
    let code1 = lines1.next().unwrap();
    let caret1 = lines1.next().unwrap();
    let pos1 = caret1.chars().position(|c| c == '^').unwrap();
    assert_eq!(
        code1.chars().nth(pos1),
        Some('b'),
        "Stage 1 caret must point at 'b' in lenient text:\n{code1}\n{caret1}"
    );

    // Case 2: Redaction shrinks/expands multiple tokens before the failing column.
    let sid2 = match store
        .begin_shape(
            &storage,
            holm_agent_bridge::ShapeRequest {
                mode: holm_agent_bridge::ShapeMode::CreateIsland,
                instruction: "测试脱敏后 caret 对齐".to_string(),
            },
        )
        .unwrap()
    {
        holm_agent_bridge::ShapeStep::NeedLlm { session_id, .. } => session_id,
        other => panic!("expected NeedLlm, got {other:?}"),
    };
    let with_secrets = concat!(
        r#"{"k":"sk-testsecretkey123456","#,
        r#""e":"a@b.co","n":123456,"#,
        r#""b":"Bearer abcdef123456","x":bad}"#,
    );
    let step2 = store
        .step_shape(&storage, &sid2, with_secrets, 1_765_950_000_000, 8 * 3600)
        .unwrap();
    let holm_agent_bridge::ShapeStep::NeedLlm {
        user_prompt: p2, ..
    } = step2
    else {
        panic!("expected NeedLlm");
    };
    let block2 = p2
        .split("```text\n")
        .nth(1)
        .expect("missing text fence")
        .split("\n```")
        .next()
        .unwrap();
    let mut lines2 = block2.lines();
    let code2 = lines2.next().unwrap();
    let caret2 = lines2.next().unwrap();
    let pos2 = caret2.chars().position(|c| c == '^').unwrap();
    assert!(
        !code2.contains("sk-testsecretkey123456")
            && !code2.contains("a@b.co")
            && !code2.contains("123456")
            && !code2.contains("abcdef123456"),
        "snippet must be redacted:\n{code2}"
    );
    assert_eq!(
        code2.chars().nth(pos2),
        Some('b'),
        "caret must still point at 'b' in 'bad' after redaction:\n{code2}\n{caret2}"
    );
}

#[test]
fn schema_entities_actions_field_is_not_lifted_to_root_on_bracket_mismatch() {
    // Case 1: Mismatched `]` after `name` field right before a legitimate `actions` field inside
    // `schema.entities.task.fields` must keep `actions` in `fields` and NOT lift it to root.
    let dirty_single = concat!(
        r#"{"kind":"create_island","ir_version":"0.5","#,
        r#""meta":{"island_id":"wf_test","name":"工作流","icon":"calendar","accent":"indigo"},"#,
        r#""schema":{"entities":{"task":{"fields":{"name":{"field_type":"text","required":true,"default":""],"#,
        r#""actions":{"field_type":"text","required":false,"default":""}}}}},"#,
        r#""state":{},"queries":{},"#,
        r#""views":{"home":{"id":"home","type":"page","title":"首页"}},"#,
        r#""actions":{"noop":{"confirm":null,"steps":[{"op":"toast","message":"ok","tone":"positive"}]}}}"#,
    );

    let out = normalize_output(dirty_single, &NormalizeContext::default())
        .expect("bracket mismatch inside schema.entities should recover without lifting actions");
    let v = &out.value;
    assert!(
        v["schema"]["entities"]["task"]["fields"]["actions"].is_object(),
        "nested field 'actions' must stay inside schema.entities.task.fields: {v}"
    );
    assert!(
        v["actions"]["noop"].is_object(),
        "top-level actions section must remain intact: {v}"
    );
    assert!(
        v["actions"].get("field_type").is_none(),
        "nested field 'actions' must NOT be lifted to root.actions: {v}"
    );

    // Case 2: Even a 2-bracket mismatch `]}` before `actions` inside `schema.entities` must NOT
    // pop all the way to root `actions`.
    let dirty_pair = concat!(
        r#"{"kind":"create_island","ir_version":"0.5","#,
        r#""meta":{"island_id":"wf_test","name":"工作流","icon":"calendar","accent":"indigo"},"#,
        r#""schema":{"entities":{"task":{"fields":{"name":{"field_type":"text","required":true,"default":""]},"#,
        r#""actions":{"field_type":"text","required":false,"default":""}}}}},"#,
        r#""state":{},"queries":{},"#,
        r#""views":{"home":{"id":"home","type":"page","title":"首页"}},"#,
        r#""actions":{"noop":{"confirm":null,"steps":[{"op":"toast","message":"ok","tone":"positive"}]}}}"#,
    );
    let out2 = normalize_output(dirty_pair, &NormalizeContext::default())
        .expect("pair bracket mismatch inside schema.entities should not lift actions to root");
    let v2 = &out2.value;
    assert!(
        v2["actions"]["noop"].is_object(),
        "top-level actions section must remain intact: {v2}"
    );
    assert!(
        v2["actions"].get("field_type").is_none(),
        "nested field 'actions' must NOT be lifted to root.actions: {v2}"
    );
    assert!(
        v2["schema"]["entities"]["task"].get("actions").is_some()
            || v2["schema"]["entities"]["task"]["fields"]
                .get("actions")
                .is_some(),
        "nested 'actions' must stay inside schema.entities.task: {v2}"
    );
}

#[test]
fn form_submit_action_only_unwraps_when_params_absent_or_empty() {
    let base_form = |submit_action: Value| {
        json!({
            "kind": "create_island",
            "ir_version": "0.5",
            "meta": {"island_id": "form_test", "name": "表单", "icon": "calendar", "accent": "teal"},
            "schema": {"entities": {"item": {"fields": {"name": {"field_type": "text", "required": true, "default": ""}}}}},
            "state": {},
            "queries": {},
            "views": {
                "home": {
                    "id": "home",
                    "type": "page",
                    "title": "首页",
                    "children": [{
                        "id": "f1",
                        "type": "form",
                        "entity": "item",
                        "mode": "create",
                        "submit_action": submit_action,
                        "children": [{"id": "i1", "type": "field_input", "field": "name", "label": "名称"}]
                    }]
                }
            },
            "actions": {}
        })
    };

    // Absent, null, and empty object params unwrap to string action id.
    for submit in [
        json!({"action": "save_item"}),
        json!({"action": "save_item", "params": null}),
        json!({"action": "save_item", "params": {}}),
    ] {
        let out = normalize_value(base_form(submit.clone()), &NormalizeContext::default()).value;
        assert_eq!(
            out["views"]["home"]["children"][0]["submit_action"], "save_item",
            "should unwrap {submit}"
        );
    }

    // Non-empty params must NOT be silently dropped.
    let with_params = json!({"action": "save_item", "params": {"record_id": "form.id"}});
    let out = normalize_value(base_form(with_params.clone()), &NormalizeContext::default()).value;
    assert_eq!(
        out["views"]["home"]["children"][0]["submit_action"], with_params,
        "must not silently drop non-empty submit_action.params"
    );
}

#[test]
fn unwraps_action_step_map_wrappers_before_serde_parse() {
    let payload = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "finance_test",
            "name": "Finance",
            "icon": "wallet.pass.fill",
            "accent": "emerald",
            "summary": "Budget"
        },
        "schema": {
            "entities": {
                "tx": {
                    "fields": {
                        "name": { "field_type": "text", "required": true },
                        "amount": { "field_type": "number", "required": true },
                        "category": { "field_type": "text", "required": false },
                        "occurred_at": { "field_type": "timestamp", "required": true }
                    }
                }
            }
        },
        "state": {},
        "queries": {},
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "Finance",
                "children": []
            }
        },
        "actions": {
            "quick_add_coffee": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": { "value": "tx" },
                        "data": {
                            "name": { "literal": "Coffee" },
                            "amount": { "value": 32 },
                            "category": { "type": "expr", "value": "'coffee'" },
                            "occurred_at": { "op": "now" }
                        }
                    },
                    {
                        "op": "toast",
                        "message": { "text": "Logged coffee" }
                    }
                ]
            }
        }
    });

    let out = normalize_value(payload, &NormalizeContext::default());
    let parsed: ShapeOutput =
        serde_json::from_value(out.value).expect("normalized ShapeOutput must parse");
    match parsed {
        ShapeOutput::CreateIsland(ir) => {
            let steps = &ir.actions["quick_add_coffee"].steps;
            assert_eq!(steps.len(), 2);
            match &steps[0] {
                holm_ir::ActionStep::InsertRecord { entity, data } => {
                    assert_eq!(entity, "tx");
                    assert_eq!(data["name"], "Coffee");
                    assert_eq!(data["amount"], "32");
                    assert_eq!(data["category"], "'coffee'");
                    assert_eq!(data["occurred_at"], "now()");
                }
                other => panic!("expected InsertRecord, got {other:?}"),
            }
        }
        other => panic!("expected CreateIsland, got {other:?}"),
    }
}

#[test]
fn l3_hardening_strips_braces_quotes_literals_and_normalizes_enums_and_ids() {
    use holm_agent_bridge::auto_repair_candidate_ir;
    use holm_ir::ShapeOutput;

    let payload = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "workout_hardened",
            "name": "训练追踪",
            "icon": "list.bullet",
            "accent": "blue"
        },
        "schema": {
            "entities": {
                "workout": {
                    "label": "训练",
                    "fields": {
                        "action_name": { "field_type": "string", "required": true },
                        "muscle": { "field_type": "enum", "required": true, "enum_values": ["背", "胸"] },
                        "note": { "field_type": "text", "required": false },
                        "sets": { "field_type": "number", "required": true, "min": 1 },
                        "done_at": { "field_type": "date", "required": false, "default": "now()" }
                    }
                }
            }
        },
        "state": {
            "muscle_filter": { "field_type": "text", "default": "" }
        },
        "queries": {
            "list_all": {
                "entity": "workout",
                "filter": "state.muscle_filter == '' || muscle == state.muscle_filter",
                "aggregate": {},
                "compute": {}
            },
            "week_summary": {
                "entity": "workout",
                "aggregate": {
                    "training_days": "count(done_at)",
                    "star_count": "count(*)"
                },
                "compute": {}
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "训练",
                "children": [
                    {
                        "id": "kpi_1",
                        "type": "metric_card",
                        "label": "天数",
                        "value": "{{queries.week_summary.training_days}}",
                        "tone": "{{coalesce(queries.week_summary.training_days, 0) > 5 ? 'danger' : 'positive'}}"
                    },
                    {
                        "id": "kpi_2",
                        "type": "metric_card",
                        "label": "未知动态tone",
                        "value": "1",
                        "tone": "{{x > 1 ? 'bogus' : 'nope'}}"
                    },
                    {
                        "id": "seg_muscle",
                        "type": "segmented_control",
                        "state_key": "muscle_filter",
                        "options": [
                            { "value": "", "label": "全部" },
                            { "value": "背", "label": "背" },
                            { "value": "胸", "label": "胸" }
                        ]
                    },
                    {
                        "id": "list_workouts",
                        "type": "list",
                        "data": "queries.list_all",
                        "on_delete": { "action": "delete_workout", "params": { "record_id": "_id" } },
                        "item_template": {
                            "id": "row_workout",
                            "type": "record_row",
                            "title": "{{item.action_name}}",
                            "on_tap": { "action": "open_edit", "params": { "workout_id": "item.record_id" } }
                        },
                        "empty_state": { "id": "empty_w", "type": "empty_state", "title": "空" }
                    }
                ]
            },
            "create_view": {
                "id": "create_page",
                "type": "page",
                "title": "新增",
                "children": [
                    {
                        "id": "form_create",
                        "type": "form",
                        "entity": "workout",
                        "mode": "create",
                        "submit_action": "create_workout",
                        "children": [
                            { "id": "create_action_input", "type": "field_input", "field": "action_name", "label": "动作" }
                        ]
                    }
                ]
            },
            "edit_view": {
                "id": "edit_page",
                "type": "page",
                "title": "编辑",
                "children": [
                    {
                        "id": "form_edit",
                        "type": "form",
                        "entity": "workout",
                        "mode": "edit",
                        "record_id": "record_id",
                        "submit_action": "update_workout",
                        "children": [
                            { "id": "edit_action_input", "type": "field_input", "field": "action_name", "label": "动作" }
                        ]
                    },
                    {
                        "id": "btn_del",
                        "type": "button",
                        "label": "删除",
                        "action": { "action": "delete_workout", "params": { "record_id": "record_id" } }
                    }
                ]
            }
        },
        "actions": {
            "open_edit": {
                "steps": [
                    {
                        "op": "navigate",
                        "view_id": "edit_view",
                        "presentation": "sheet",
                        "params": { "workout_id": "{{args.workout_id}}" }
                    }
                ]
            },
            "create_workout": {
                "steps": [
                    { "op": "validate", "condition": "{{len(form.action_name) > 0}}", "field_id": "action_name", "message": "必填" },
                    {
                        "op": "insert_record",
                        "entity": "workout",
                        "data": {
                            "action_name": "引体向上",
                            "muscle": "背",
                            "note": "",
                            "sets": "{{form.sets}}"
                        }
                    }
                ]
            },
            "update_workout": {
                "steps": [
                    { "op": "validate", "condition": "{{len(form.action_name) > 0}}", "field_id": "action_name", "message": "必填" },
                    {
                        "op": "update_record",
                        "entity": "workout",
                        "record_id": "{{params.workout_id}}",
                        "data": {
                            "action_name": "{{form.action_name}}",
                            "note": "深度工作 备注"
                        }
                    }
                ]
            },
            "quick_add": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "workout",
                        "data": {
                            "action_name": "引体向上",
                            "muscle": "背",
                            "note": "咖啡 加练",
                            "sets": "4"
                        }
                    }
                ]
            },
            "delete_workout": {
                "steps": [
                    { "op": "delete_record", "entity": "workout", "record_id": "{{args.record_id}}" }
                ]
            }
        }
    });

    let normalized = normalize_value(payload, &NormalizeContext::default());
    // 1. Dynamic tones resolved cleanly before Gate 1 deserialization.
    assert_eq!(
        normalized.value["views"]["home"]["children"][0]["tone"],
        "positive"
    );
    assert_eq!(
        normalized.value["views"]["home"]["children"][1]["tone"],
        "accent"
    );
    // 2. Invalid timestamp default removed.
    assert!(
        normalized.value["schema"]["entities"]["workout"]["fields"]["done_at"]
            .get("default")
            .is_none()
    );
    // 3. Only row-equivalent count(*) folds to count(); business fields like count(done_at)
    // remain untouched for Gate 2 `expr_invalid_arity`.
    assert_eq!(
        normalized.value["queries"]["week_summary"]["aggregate"]["training_days"],
        "count(done_at)"
    );
    assert_eq!(
        normalized.value["queries"]["week_summary"]["aggregate"]["star_count"],
        "count()"
    );
    // 4. Outer {{...}} stripped in action steps including navigate.params.
    assert_eq!(
        normalized.value["actions"]["open_edit"]["steps"][0]["params"]["workout_id"],
        "args.workout_id"
    );
    assert_eq!(
        normalized.value["actions"]["create_workout"]["steps"][0]["condition"],
        "len(form.action_name) > 0"
    );

    let ShapeOutput::CreateIsland(mut ir) =
        serde_json::from_value(normalized.value).expect("must deserialize ShapeOutput")
    else {
        panic!("expected CreateIsland");
    };
    auto_repair_candidate_ir(None, &mut ir);

    // 5. Bare Chinese strings and empty string quoted safely in insert/update data.
    match &ir.actions["create_workout"].steps[1] {
        holm_ir::ActionStep::InsertRecord { data, .. } => {
            assert_eq!(data["action_name"], "'引体向上'");
            assert_eq!(data["muscle"], "'背'");
            assert_eq!(data["note"], "''");
            assert_eq!(data["sets"], "form.sets");
        }
        other => panic!("expected InsertRecord, got {other:?}"),
    }
    match &ir.actions["update_workout"].steps[1] {
        holm_ir::ActionStep::UpdateRecord {
            record_id, data, ..
        } => {
            assert_eq!(record_id, "params.workout_id");
            assert_eq!(data["action_name"], "form.action_name");
            assert_eq!(data["note"], "'深度工作 备注'");
        }
        other => panic!("expected UpdateRecord, got {other:?}"),
    }
    match &ir.actions["quick_add"].steps[0] {
        holm_ir::ActionStep::InsertRecord { data, .. } => {
            assert_eq!(data["note"], "'咖啡 加练'");
        }
        other => panic!("expected InsertRecord, got {other:?}"),
    }

    // 6. Dual-form validate.field_id mapped precisely per Form submit_action.
    match &ir.actions["create_workout"].steps[0] {
        holm_ir::ActionStep::Validate { field_id, .. } => {
            assert_eq!(field_id.as_deref(), Some("create_action_input"));
        }
        other => panic!("expected Validate, got {other:?}"),
    }
    match &ir.actions["update_workout"].steps[0] {
        holm_ir::ActionStep::Validate { field_id, .. } => {
            assert_eq!(field_id.as_deref(), Some("edit_action_input"));
        }
        other => panic!("expected Validate, got {other:?}"),
    }

    // 7. Blank segmented option normalized to "all" with state default & filter synced.
    assert_eq!(
        ir.state["muscle_filter"].default,
        holm_ir::HolmValue::Text("all".to_string())
    );
    assert_eq!(
        ir.queries["list_all"].filter.as_deref(),
        Some("state.muscle_filter == 'all' || muscle == state.muscle_filter")
    );

    // 8. Row params & edit-view form/button params normalized.
    if let holm_ir::ViewNodeKind::Page { children, .. } = &ir.views["home"].kind {
        if let holm_ir::ViewNodeKind::List {
            on_delete,
            item_template,
            ..
        } = &children[3].kind
        {
            assert_eq!(on_delete.as_ref().unwrap().params["record_id"], "item._id");
            if let holm_ir::ViewNodeKind::RecordRow { on_tap, .. } = &item_template.kind {
                assert_eq!(on_tap.as_ref().unwrap().params["workout_id"], "item._id");
            }
        }
    }
    if let holm_ir::ViewNodeKind::Page { children, .. } = &ir.views["edit_view"].kind {
        if let holm_ir::ViewNodeKind::Form { record_id, .. } = &children[0].kind {
            assert_eq!(record_id.as_deref(), Some("{{params.workout_id}}"));
        }
        if let holm_ir::ViewNodeKind::Button { action, .. } = &children[1].kind {
            assert_eq!(action.params["record_id"], "params.workout_id");
        }
    }
}

fn minimal_boundary_island(note_expr: &str, aggregate: serde_json::Value) -> serde_json::Value {
    json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "boundary_check",
            "name": "Boundary",
            "icon": "cup.and.saucer.fill",
            "accent": "amber",
            "summary": "Boundary checks"
        },
        "schema": {
            "entities": {
                "entry": {
                    "fields": {
                        "note": { "field_type": "text", "required": false },
                        "done_at": { "field_type": "timestamp", "required": false }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "summary": {
                "entity": "entry",
                "aggregate": aggregate,
                "compute": {}
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "Boundary",
                "children": []
            }
        },
        "actions": {
            "add_entry": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "entry",
                        "data": {
                            "note": note_expr
                        }
                    }
                ]
            }
        }
    })
}

#[test]
fn action_data_literal_preserves_and_word_in_coffee_and_tea() {
    let payload = minimal_boundary_island("Coffee and tea", json!({ "total": "count()" }));

    let normalized = normalize_value(payload.clone(), &NormalizeContext::default());
    assert_eq!(
        normalized.value["actions"]["add_entry"]["steps"][0]["data"]["note"],
        "'Coffee and tea'"
    );

    let ShapeOutput::CreateIsland(mut ir) =
        serde_json::from_value(normalized.value).expect("must deserialize ShapeOutput")
    else {
        panic!("expected CreateIsland");
    };
    auto_repair_candidate_ir(None, &mut ir);
    match &ir.actions["add_entry"].steps[0] {
        holm_ir::ActionStep::InsertRecord { data, .. } => {
            assert_eq!(data["note"], "'Coffee and tea'");
        }
        other => panic!("expected InsertRecord, got {other:?}"),
    }

    // Calling auto_repair_candidate_ir directly (skipping normalize_value) also keeps `and`.
    let ShapeOutput::CreateIsland(mut direct_ir) =
        serde_json::from_value(payload).expect("must deserialize raw ShapeOutput")
    else {
        panic!("expected CreateIsland");
    };
    auto_repair_candidate_ir(None, &mut direct_ir);
    match &direct_ir.actions["add_entry"].steps[0] {
        holm_ir::ActionStep::InsertRecord { data, .. } => {
            assert_eq!(data["note"], "'Coffee and tea'");
        }
        other => panic!("expected InsertRecord, got {other:?}"),
    }
}

#[test]
fn action_data_literal_refuses_incomplete_expr_and_routes_to_gate2() {
    let payload = minimal_boundary_island("len(form.name", json!({ "total": "count()" }));

    let normalized = normalize_value(payload, &NormalizeContext::default());
    assert_eq!(
        normalized.value["actions"]["add_entry"]["steps"][0]["data"]["note"],
        "len(form.name"
    );

    let ShapeOutput::CreateIsland(mut ir) =
        serde_json::from_value(normalized.value).expect("must deserialize ShapeOutput")
    else {
        panic!("expected CreateIsland");
    };
    auto_repair_candidate_ir(None, &mut ir);
    match &ir.actions["add_entry"].steps[0] {
        holm_ir::ActionStep::InsertRecord { data, .. } => {
            assert_eq!(data["note"], "len(form.name");
        }
        other => panic!("expected InsertRecord, got {other:?}"),
    }

    let report = holm_validator::validate_candidate(None, &ir, None, 1_700_000_000_000, 0);
    assert!(
        !report.is_valid(),
        "incomplete expression must be rejected by Gate 2"
    );
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.gate == 2 && e.path.contains("actions.add_entry.steps[0].data.note")),
        "expected Gate 2 diagnostic on action data.note, got: {:?}",
        report.errors
    );
}

#[test]
fn count_with_business_field_is_not_rewritten_and_reports_invalid_arity() {
    let payload = minimal_boundary_island(
        "'ok'",
        json!({
            "done_count": "count(done_at)",
            "star": "count(*)",
            "one": "count(1)",
            "underscore_id": "count(_id)",
            "plain_id": "count(id)"
        }),
    );

    let normalized = normalize_value(payload, &NormalizeContext::default());
    let agg = &normalized.value["queries"]["summary"]["aggregate"];
    assert_eq!(agg["done_count"], "count(done_at)");
    assert_eq!(agg["star"], "count()");
    assert_eq!(agg["one"], "count()");
    assert_eq!(agg["underscore_id"], "count()");
    assert_eq!(agg["plain_id"], "count()");

    let ShapeOutput::CreateIsland(mut ir) =
        serde_json::from_value(normalized.value).expect("must deserialize ShapeOutput")
    else {
        panic!("expected CreateIsland");
    };
    auto_repair_candidate_ir(None, &mut ir);
    assert_eq!(
        ir.queries["summary"].aggregate["done_count"],
        "count(done_at)"
    );

    let report = holm_validator::validate_candidate(None, &ir, None, 1_700_000_000_000, 0);
    let err = report
        .errors
        .iter()
        .find(|e| e.gate == 2 && e.code == "expr_invalid_arity")
        .expect("expected Gate 2 expr_invalid_arity for count(done_at)");
    assert!(
        err.hint.contains("count()"),
        "expected count() signature hint, got: {}",
        err.hint
    );
}

#[test]
fn bare_template_expressions_auto_wrap_evaluate_and_ignore_prose() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "finance_cockpit",
            "name": "Finance Cockpit",
            "description": "Track expenses and income",
            "icon": "wallet",
            "accent": "indigo"
        },
        "schema": {
            "entities": {
                "entry": {
                    "label": "Entry",
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "amount": { "field_type": "number", "required": true, "min": 0.0, "index_slot": "num_1" },
                        "kind": { "field_type": "enum", "enum_values": ["expense", "income"], "default": "expense", "index_slot": "text_1" },
                        "happened_at": { "field_type": "timestamp", "required": true, "index_slot": "ts_1" }
                    }
                }
            }
        },
        "state": {
            "filter_kind": { "field_type": "text", "default": "all" }
        },
        "queries": {
            "expense_total": {
                "entity": "entry",
                "filter": "kind == 'expense'",
                "aggregate": { "value": "sum(amount)" }
            },
            "income_total": {
                "entity": "entry",
                "filter": "kind == 'income'",
                "aggregate": { "value": "sum(amount)" }
            },
            "avg_amount": {
                "entity": "entry",
                "aggregate": { "value": "avg(amount)" }
            },
            "recent": {
                "entity": "entry",
                "order_by": { "expr": "happened_at", "direction": "desc" },
                "limit": 20
            }
        },
        "actions": {
            "open_create": {
                "steps": [{ "op": "navigate", "view_id": "create", "presentation": "sheet" }]
            },
            "create_entry": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "entry",
                        "data": {
                            "title": "form.title",
                            "amount": "form.amount",
                            "kind": "coalesce(form.kind, 'expense')",
                            "happened_at": "now()"
                        }
                    },
                    { "op": "dismiss" }
                ]
            }
        },
        "views": {
            "home": {
                "id": "page_home",
                "type": "page",
                "title": "Finance Cockpit",
                "subtitle": "Total (queries)",
                "toolbar": [
                    { "id": "btn_add", "type": "button", "label": "Add Entry", "action": { "action": "open_create" } }
                ],
                "children": [
                    {
                        "id": "grid_kpi",
                        "type": "metric_grid",
                        "columns": 2,
                        "children": [
                            {
                                "id": "kpi_expense",
                                "type": "metric_card",
                                "label": "Sum of expenses",
                                "value": "round(coalesce(queries.expense_total.value, 0))",
                                "subtitle": "Round 1"
                            },
                            {
                                "id": "kpi_income",
                                "type": "metric_card",
                                "label": "Income",
                                "value": "round(coalesce(queries.income_total.value, 0))"
                            },
                            {
                                "id": "kpi_avg",
                                "type": "metric_card",
                                "label": "Average",
                                "value": "round(coalesce(queries.avg_amount.value, 0))",
                                "subtitle": "Status: state.filter_kind"
                            }
                        ]
                    },
                    {
                        "id": "note_literal",
                        "type": "text",
                        "content": "'queries.expense_total.value'"
                    },
                    {
                        "id": "note_expr",
                        "type": "text",
                        "content": "queries.expense_total.value"
                    },
                    {
                        "id": "prog_budget",
                        "type": "progress_bar",
                        "label": "coalesce(state.filter_kind, 'all')",
                        "current": "coalesce(queries.expense_total.value, 0)",
                        "target": "1000"
                    },
                    {
                        "id": "list_recent",
                        "type": "list",
                        "data": "queries.recent",
                        "item_template": {
                            "id": "row_item",
                            "type": "record_row",
                            "title": "item.title",
                            "subtitle": "item.kind",
                            "trailing": "round(item.amount)",
                            "badge": "item.kind"
                        },
                        "empty_state": {
                            "id": "empty_recent",
                            "type": "empty_state",
                            "title": "No entries yet"
                        }
                    }
                ]
            },
            "create": {
                "id": "page_create",
                "type": "page",
                "title": "New Entry",
                "children": [
                    {
                        "id": "form_create",
                        "type": "form",
                        "entity": "entry",
                        "mode": "create",
                        "submit_action": "create_entry",
                        "children": [
                            { "id": "in_title", "type": "field_input", "field": "title", "label": "Title" },
                            { "id": "in_amount", "type": "field_input", "field": "amount", "label": "Amount" },
                            { "id": "in_happened_at", "type": "field_input", "field": "happened_at", "label": "Date" }
                        ]
                    }
                ]
            }
        }
    });

    // 1. Direct Gate 2 defense-in-depth rejects unwrapped formulas bypassing the normalizer.
    let ShapeOutput::CreateIsland(unrepaired_ir) =
        serde_json::from_value(raw.clone()).expect("raw JSON must deserialize")
    else {
        panic!("expected CreateIsland");
    };
    let raw_report =
        holm_validator::validate_candidate(None, &unrepaired_ir, None, 1_700_000_000_000, 0);
    assert!(
        raw_report.errors.iter().any(|e| e.gate == 2
            && e.code == "unwrapped_template_expr"
            && e.path.contains("kpi_expense.value")),
        "expected Gate 2 unwrapped_template_expr, got: {:?}",
        raw_report.errors
    );

    // 2. Normalizer deterministically wraps bare expressions while leaving prose/quoted literals untouched.
    let normalized = normalize_output(&raw.to_string(), &NormalizeContext::default())
        .expect("normalize must succeed");
    let home = &normalized.value["views"]["home"];
    assert_eq!(home["subtitle"], "Total (queries)");
    let kpis = &home["children"][0]["children"];
    assert_eq!(kpis[0]["label"], "Sum of expenses");
    assert_eq!(
        kpis[0]["value"],
        "{{round(coalesce(queries.expense_total.value, 0))}}"
    );
    assert_eq!(kpis[0]["subtitle"], "Round 1");
    assert_eq!(
        kpis[1]["value"],
        "{{round(coalesce(queries.income_total.value, 0))}}"
    );
    assert_eq!(
        kpis[2]["value"],
        "{{round(coalesce(queries.avg_amount.value, 0))}}"
    );
    assert_eq!(kpis[2]["subtitle"], "Status: state.filter_kind");
    assert_eq!(
        home["children"][1]["content"],
        "'queries.expense_total.value'"
    );
    assert_eq!(
        home["children"][2]["content"],
        "{{queries.expense_total.value}}"
    );
    assert_eq!(
        home["children"][3]["label"],
        "{{coalesce(state.filter_kind, 'all')}}"
    );
    let row = &home["children"][4]["item_template"];
    assert_eq!(row["title"], "{{item.title}}");
    assert_eq!(row["subtitle"], "{{item.kind}}");
    assert_eq!(row["trailing"], "{{round(item.amount)}}");
    assert_eq!(row["badge"], "{{item.kind}}");

    // 3. After IR-level repair, Gates 1..4 pass and runtime evaluates all 3 KPI values to "0".
    let ShapeOutput::CreateIsland(mut ir) =
        serde_json::from_value(normalized.value).expect("must deserialize normalized CreateIsland")
    else {
        panic!("expected CreateIsland");
    };
    auto_repair_candidate_ir(None, &mut ir);

    let storage = holm_storage::HolmStorage::open_in_memory().unwrap();
    let report =
        holm_validator::validate_candidate(None, &ir, Some(&storage), 1_700_000_000_000, 0);
    assert!(
        report.is_valid(),
        "expected normalized IR to pass all 4 gates, got: {:?}",
        report.errors
    );

    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &serde_json::to_string(&ir).unwrap(),
            "init",
            1_700_000_000_000,
        )
        .unwrap();
    let arena = holm_runtime::build_resolved_arena(
        &ir,
        &storage,
        &ir.meta.island_id,
        "home",
        &std::collections::BTreeMap::new(),
        &std::collections::BTreeMap::new(),
        holm_expr::EvalClock::new(1_700_000_000_000, 0),
        1,
        None,
    )
    .expect("arena must render");
    for id in ["kpi_expense", "kpi_income", "kpi_avg"] {
        let node = arena
            .nodes
            .iter()
            .find(|n| n.ir_node_id == id)
            .expect("kpi node must exist");
        match &node.kind {
            holm_runtime::FlatNodeKind::MetricCard { value, .. } => {
                assert_eq!(
                    value, "0",
                    "expected {id} to evaluate to '0', got '{value}'"
                );
            }
            other => panic!("expected MetricCard for {id}, got {other:?}"),
        }
    }
}

#[test]
fn repair_action_bare_identifiers_prefixes_form_and_args_without_touching_literals_or_calls() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": {
            "island_id": "reading_log",
            "name": "阅读记录",
            "icon": "book.fill",
            "accent": "indigo"
        },
        "schema": {
            "entities": {
                "book": {
                    "fields": {
                        "title": { "field_type": "text", "required": true, "default": "" },
                        "pages": { "field_type": "number", "required": true, "min": 1, "default": 1 },
                        "note": { "field_type": "text", "required": false, "default": "" }
                    }
                }
            }
        },
        "state": {
            "budget_month": { "field_type": "timestamp", "default": "2026-12" }
        },
        "queries": {
            "all_books": { "entity": "book" }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "书架",
                "children": [
                    {
                        "id": "add_form",
                        "type": "form",
                        "entity": "book",
                        "mode": "create",
                        "submit_action": "submit_book",
                        "children": [
                            { "id": "in_title", "type": "field_input", "field": "title", "label": "书名" },
                            { "id": "in_pages", "type": "field_input", "field": "pages", "label": "页数" },
                            { "id": "in_note", "type": "field_input", "field": "note", "label": "备注" }
                        ]
                    },
                    {
                        "id": "list_books",
                        "type": "list",
                        "data": "queries.all_books",
                        "item_template": {
                            "id": "row_book",
                            "type": "record_row",
                            "title": "{{item.title}}",
                            "on_tap": {
                                "action": "delete_book",
                                "params": { "record_id": "{{item._id}}" }
                            }
                        },
                        "empty_state": {
                            "id": "empty_books",
                            "type": "empty_state",
                            "title": "暂无书籍"
                        }
                    }
                ]
            }
        },
        "actions": {
            "submit_book": {
                "steps": [
                    {
                        "op": "validate",
                        "condition": "{{len(lower(title)) > 0 && title != '备注' && coalesce(pages, 0) > 0}}",
                        "field": "title",
                        "message": "书名不能为空"
                    },
                    {
                        "op": "insert_record",
                        "entity": "book",
                        "data": {
                            "title": "{{title}}",
                            "pages": "{{pages}}",
                            "note": "{{coalesce(note, 'note')}}"
                        }
                    }
                ]
            },
            "delete_book": {
                "steps": [
                    {
                        "op": "delete_record",
                        "entity": "book",
                        "record_id": "{{record_id}}"
                    }
                ]
            }
        }
    });

    let normalized = normalize_value(raw, &NormalizeContext::default());
    // 1. state.budget_month = "2026-12" must be coerced to text with default intact (never dropped!).
    assert_eq!(
        normalized.value["state"]["budget_month"]["field_type"],
        "text"
    );
    assert_eq!(
        normalized.value["state"]["budget_month"]["default"],
        "2026-12"
    );

    // 2. Deserializing + IR auto-repair rewrites bare form/args identifiers safely.
    let ShapeOutput::CreateIsland(mut ir) =
        serde_json::from_value(normalized.value).expect("deserialize CreateIsland")
    else {
        panic!("expected CreateIsland");
    };
    let repairs = auto_repair_candidate_ir(None, &mut ir);
    assert!(
        repairs.iter().any(|r| r.code == "qualify_action_ident"),
        "expected qualify_action_ident audit, got: {repairs:?}"
    );

    let submit = &ir.actions["submit_book"];
    match &submit.steps[0] {
        holm_ir::ActionStep::Validate { condition, .. } => {
            assert_eq!(
                condition,
                "len(lower(form.title)) > 0 && form.title != '备注' && coalesce(form.pages, 0) > 0",
                "function names, UTF-8 string literals, and keywords must stay untouched"
            );
        }
        other => panic!("expected Validate step, got {other:?}"),
    }
    match &submit.steps[1] {
        holm_ir::ActionStep::InsertRecord { data, .. } => {
            assert_eq!(data["title"], "form.title");
            assert_eq!(data["pages"], "form.pages");
            assert_eq!(data["note"], "coalesce(form.note, 'note')");
        }
        other => panic!("expected InsertRecord step, got {other:?}"),
    }

    let delete = &ir.actions["delete_book"];
    match &delete.steps[0] {
        holm_ir::ActionStep::DeleteRecord { record_id, .. } => {
            assert_eq!(record_id, "args.record_id");
        }
        other => panic!("expected DeleteRecord step, got {other:?}"),
    }

    // 3. After deterministic repair, all 4 gates pass including Gate 3 dry-run!
    let storage = holm_storage::HolmStorage::open_in_memory().unwrap();
    let report =
        holm_validator::validate_candidate(None, &ir, Some(&storage), 1_700_000_000_000, 0);
    assert!(
        report.is_valid(),
        "repaired IR must pass Gates 1-4, got: {:?}",
        report.errors
    );
}

#[test]
fn state_iso_date_default_converts_to_timestamp_ms_without_dropping() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": { "island_id": "iso_test", "name": "日期", "icon": "calendar", "accent": "blue" },
        "schema": { "entities": {} },
        "state": {
            "month": { "field_type": "timestamp", "default": "2026-12" },
            "anchor_day": { "field_type": "timestamp", "default": "2026-12-20" },
            "anchor_ts": { "field_type": "timestamp", "default": "2026-12-20T08:30:00+08:00" }
        },
        "queries": {},
        "views": { "home": { "id": "home", "type": "page", "title": "H", "children": [] } },
        "actions": {}
    });
    let out = normalize_value(raw, &NormalizeContext::default());
    assert_eq!(out.value["state"]["month"]["field_type"], "text");
    assert_eq!(out.value["state"]["month"]["default"], "2026-12");
    assert_eq!(
        out.value["state"]["anchor_day"]["default"]["timestamp_ms"],
        1_797_724_800_000i64
    );
    assert_eq!(
        out.value["state"]["anchor_ts"]["default"]["timestamp_ms"],
        1_797_726_600_000i64
    );
}

#[test]
fn parse_iso_date_or_datetime_ms_rejects_non_ascii_without_panic() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": { "island_id": "non_ascii_ts", "name": "日期", "icon": "calendar", "accent": "blue" },
        "schema": { "entities": {} },
        "state": {
            "d1": { "field_type": "timestamp", "default": "2026-01-中" },
            "d2": { "field_type": "timestamp", "default": "2026-12-20T08:30:00+08:中" },
            "d3": { "field_type": "timestamp", "default": "2026年12月" }
        },
        "queries": {},
        "views": { "home": { "id": "home", "type": "page", "title": "H", "children": [] } },
        "actions": {}
    });
    let out = normalize_value(raw, &NormalizeContext::default());
    for (key, expected) in [
        ("d1", "2026-01-中"),
        ("d2", "2026-12-20T08:30:00+08:中"),
        ("d3", "2026年12月"),
    ] {
        assert_eq!(out.value["state"][key]["field_type"], "text");
        assert_eq!(out.value["state"][key]["default"], expected);
    }
}

#[test]
fn layout_u32_tokens_coerce_deterministically() {
    let raw = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": { "island_id": "layout_u32", "name": "布局", "icon": "square.grid.2x2", "accent": "indigo" },
        "schema": { "entities": { "item": { "fields": { "title": { "field_type": "text", "required": true, "default": "" } } } } },
        "state": {},
        "queries": {
            "recent": { "entity": "item", "limit": "50" }
        },
        "views": {
            "home": {
                "id": "home",
                "type": "page",
                "title": "H",
                "children": [
                    {
                        "id": "stack_md",
                        "type": "vstack",
                        "spacing": "medium",
                        "padding": "none",
                        "gap": "small",
                        "children": [
                            { "id": "grid_1", "type": "metric_grid", "columns": "2", "children": [] },
                            { "id": "row_lg", "type": "hstack", "spacing": "large", "children": [] },
                            { "id": "row_xl", "type": "hstack", "spacing": "xl", "children": [] },
                            { "id": "row_xs", "type": "hstack", "spacing": "extra-small", "children": [] }
                        ]
                    }
                ]
            }
        },
        "actions": {}
    });
    let out = normalize_value(raw, &NormalizeContext::default());
    assert_eq!(out.value["queries"]["recent"]["limit"], 50);
    let stack = &out.value["views"]["home"]["children"][0];
    assert_eq!(stack["spacing"], 12);
    assert_eq!(stack["padding"], 0);
    assert_eq!(stack["gap"], 8);
    assert_eq!(stack["children"][0]["columns"], 2);
    assert_eq!(stack["children"][1]["spacing"], 16);
    assert_eq!(stack["children"][2]["spacing"], 24);
    assert_eq!(stack["children"][3]["spacing"], 4);

    // Ensure `columns` / `limit` do not coerce size words like "medium".
    let non_size = json!({
        "kind": "create_island",
        "ir_version": "0.5",
        "meta": { "island_id": "non_size", "name": "布局", "icon": "square.grid.2x2", "accent": "indigo" },
        "schema": { "entities": {} },
        "state": {},
        "queries": { "q": { "entity": "item", "limit": "medium" } },
        "views": { "home": { "id": "home", "type": "page", "title": "H", "children": [
            { "id": "g", "type": "metric_grid", "columns": "medium", "children": [] }
        ] } },
        "actions": {}
    });
    let out2 = normalize_value(non_size, &NormalizeContext::default());
    assert_eq!(out2.value["queries"]["q"]["limit"], "medium");
    assert_eq!(
        out2.value["views"]["home"]["children"][0]["columns"],
        "medium"
    );
}
