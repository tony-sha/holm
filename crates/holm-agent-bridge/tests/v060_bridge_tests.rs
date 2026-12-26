use std::collections::BTreeMap;

use holm_agent_bridge::pin_widget::{
    build_mini_widget_ui_meta_json, prepare_pin_mini_widget, prepare_pin_mini_widget_checked,
    validate_mini_widget_payload, MiniWidgetKind, MiniWidgetPayload, MAX_MINI_WIDGET_UI_META_BYTES,
};
use holm_agent_bridge::routines::{
    compute_cooldown_bucket_key, compute_routine_dedup_key, dispatch_readonly_routine_tool,
    evaluate_threshold_routine, run_threshold_routines_for_island,
    validate_routine_widget_json_str, RoutineCooldownBucket, ROUTINE_READONLY_TOOLS,
    ROUTINE_REMINDER_IDENTIFIER_PREFIX, ROUTINE_WIDGET_JSON_MAX_BYTES,
};
use holm_agent_bridge::{
    auto_repair_shape_json, estimate_tokens, get_ir_guide_slice, AgentToolContext, AgentToolState,
    AGENT_LOOP_SYSTEM_PROMPT, SHAPER_SYSTEM_PROMPT,
};
use holm_ir::{apply_patch_bundle, IslandIr, PatchOp, QuerySpec, ViewNode, ViewNodeKind};
use holm_runtime::ir_entity_binding;
use holm_storage::{HolmStorage, UpsertAgentRoutine};
use holm_validator::validate_candidate;
use serde_json::json;

fn seed_coffee_island(storage: &HolmStorage, now_ms: i64) -> IslandIr {
    let raw = include_str!("../../../seeds/caffeine_tracker.json");
    let ir: IslandIr = serde_json::from_str(raw).expect("parse caffeine seed");
    storage
        .create_island(&ir.meta.island_id, &ir.meta.name, raw, "seed", now_ms)
        .expect("create coffee island");
    ir
}

fn sample_metric_node(id: &str, label: &str) -> ViewNode {
    ViewNode {
        id: id.to_string(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::MetricCard {
            label: label.to_string(),
            value: "42".to_string(),
            subtitle: Some("Pinned".to_string()),
            tone: None,
            variant: None,
            target: None,
            spark_data: None,
        },
    }
}

#[test]
fn tc_v060_02_normalize_folds_v10_aliases() {
    let pairs = [
        ("bento_grid", "layout_frame"),
        ("tabs", "layout_frame"),
        ("carousel", "layout_frame"),
        ("view_lens", "layout_frame"),
        ("lollipop_chart", "visual_plot"),
        ("band_chart", "visual_plot"),
        ("achievement_jar", "pebble_jar"),
        ("live_vector", "living_scene"),
        ("living_diorama", "living_scene"),
        ("moodboard", "creative_canvas"),
        ("native_sketch", "creative_canvas"),
    ];
    for (alias, target_type) in pairs {
        let val = auto_repair_shape_json(json!({
            "kind": "create_island",
            "views": { "home": { "id": "n1", "type": alias } }
        }));
        assert_eq!(val["views"]["home"]["type"], target_type, "alias {alias}");
    }
}

#[test]
fn tc_v060_08_12_14_validator_rejects_bad_cross_filter_tone_expr_and_micro_atoms() {
    let mut ir: IslandIr =
        serde_json::from_str(include_str!("../../../seeds/caffeine_tracker.json")).unwrap();
    let long_expr = "a".repeat(300);
    let mut page = serde_json::to_value(ir.views.get("home").unwrap()).unwrap();
    page["children"].as_array_mut().unwrap().push(json!({
        "id": "bad_cf",
        "type": "metric_card",
        "label": "X",
        "value": "1",
        "tone_expr": long_expr,
        "cross_filter": { "role": "target", "channel": "missing_ch", "match_field": "drink" }
    }));
    // 4-level deep MicroAtoms must fail Gate 1 with MICRO_ATOM_DEPTH_EXCEEDED
    page["children"].as_array_mut().unwrap().push(json!({
        "id": "bad_row",
        "type": "record_row",
        "title": "Hi",
        "card_layout": {
            "atom": "row",
            "children": [{
                "atom": "col",
                "children": [{
                    "atom": "row",
                    "children": [{
                        "atom": "micro_text",
                        "value": "too deep"
                    }]
                }]
            }]
        }
    }));
    ir.views
        .insert("home".into(), serde_json::from_value(page).unwrap());

    let report = validate_candidate(None, &ir, None, 1_765_950_000_000, 0);
    assert!(!report.is_valid());
    let codes: Vec<&str> = report.errors.iter().map(|e| e.code.as_str()).collect();
    assert!(
        codes
            .iter()
            .any(|c| c.eq_ignore_ascii_case("micro_atom_depth_exceeded")),
        "expected micro_atom_depth_exceeded in {codes:?}"
    );
    assert!(
        codes.contains(&"tone_expr_too_long"),
        "expected tone_expr_too_long in {codes:?}"
    );
    assert!(
        codes.contains(&"dangling_cross_filter_channel"),
        "expected dangling_cross_filter_channel in {codes:?}"
    );
    assert!(
        report.errors.iter().any(|e| e.gate == 1),
        "expected Gate 1 errors"
    );
}

#[test]
fn tc_v060_30_31_pin_widget_validates_builds_patch_and_supports_rollback() {
    let storage = HolmStorage::open_in_memory().unwrap();
    let now_ms = 1_765_950_000_000_i64;
    let base_ir = seed_coffee_island(&storage, now_ms);
    let rev_before = storage.get_head_revision(&base_ir.meta.island_id).unwrap();

    let payload = MiniWidgetPayload {
        widget_kind: MiniWidgetKind::MetricCard,
        target_island_id: base_ir.meta.island_id.clone(),
        title: "Caffeine Snapshot".to_string(),
        suggested_query_id: Some("pinned_brews".to_string()),
        suggested_query: Some(QuerySpec {
            entity: "entry".to_string(),
            source_island_id: None,
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::new(),
            compute: BTreeMap::new(),
            order_by: None,
            limit: Some(10),
            fallback_empty_label: None,
        }),
        preview_node: sample_metric_node("preview_kpi", "Total"),
        pin_node: sample_metric_node("pinned_kpi", "Pinned Total"),
        provenance: vec![],
    };

    // Valid ui_meta_json < 65_536 B
    let ui_meta = build_mini_widget_ui_meta_json(&payload).expect("valid ui_meta_json");
    assert!(ui_meta.len() < MAX_MINI_WIDGET_UI_META_BYTES);

    // Reject base64 & 64-hex attachment IDs
    let mut bad_b64 = payload.clone();
    bad_b64.title = "data:image/png;base64,AAAA".to_string();
    assert!(validate_mini_widget_payload(&bad_b64).is_err());

    let mut bad_hex = payload.clone();
    bad_hex.title = "a".repeat(64);
    assert!(validate_mini_widget_payload(&bad_hex).is_err());

    // Standalone deterministic PatchBundle uses PatchOp::QueryUpsert + PatchOp::UiInsertNode
    let bundle = prepare_pin_mini_widget(&base_ir.meta.island_id, &payload)
        .expect("prepare_pin_mini_widget");
    assert!(matches!(bundle.ops[0], PatchOp::QueryUpsert { .. }));
    assert!(matches!(bundle.ops[1], PatchOp::UiInsertNode { .. }));

    // Checked pin runs Gate 1-4 + dry_run_preview with ZERO writes to SQLite
    let checked =
        prepare_pin_mini_widget_checked(&storage, &base_ir.meta.island_id, &payload, now_ms, 0)
            .expect("checked pin");
    assert!(checked.validation.is_valid());
    let rev_still = storage.get_head_revision(&base_ir.meta.island_id).unwrap();
    assert_eq!(rev_still.rev_id, rev_before.rev_id);

    // Apply patch & verify rollback target remains intact
    let patched = apply_patch_bundle(&base_ir, &checked.bundle).expect("apply checked pin");
    assert!(patched.queries.contains_key("pinned_brews"));
}

#[test]
fn tc_v060_33_34_35_routines_isolation_threshold_and_cooldown_dedup() {
    assert_eq!(ROUTINE_REMINDER_IDENTIFIER_PREFIX, "holm.rem.routine.");
    assert_eq!(ROUTINE_READONLY_TOOLS.len(), 6);

    let storage = HolmStorage::open_in_memory().unwrap();
    let now_ms = 1_765_950_000_000_i64;
    let ir = seed_coffee_island(&storage, now_ms);

    // Hard-isolated read-only dispatcher allows all 6 read-only tools & blocks writes
    let mut state = AgentToolState::new();
    let ctx = AgentToolContext {
        active_island_id: Some(ir.meta.island_id.clone()),
        now_ms,
        tz_offset_secs: 0,
        locale: "zh".to_string(),
        ..Default::default()
    };
    for forbidden in [
        "add_record",
        "update_record",
        "delete_record",
        "propose_batch_mutation",
        "set_theme",
        "patch_island",
        "create_todo",
        "export_html",
    ] {
        let out = dispatch_readonly_routine_tool(&storage, &mut state, &ctx, forbidden, "{}");
        assert!(!out.ok, "{forbidden} must be blocked");
        assert_eq!(out.error_code.as_deref(), Some("routine_tool_forbidden"));
    }
    for allowed in ROUTINE_READONLY_TOOLS {
        let args = match *allowed {
            "get_island_schema" | "query_records" => json!({ "island_id": ir.meta.island_id }),
            "aggregate_records" => {
                json!({ "island_id": ir.meta.island_id, "entity": "entry", "metric": "count" })
            }
            _ => json!({}),
        };
        let out =
            dispatch_readonly_routine_tool(&storage, &mut state, &ctx, allowed, &args.to_string());
        assert!(
            out.ok,
            "readonly tool {allowed} failed: {}",
            out.payload_json
        );
    }

    // widget_json guards (8 KiB / base64 / 64-hex)
    assert!(validate_routine_widget_json_str(Some(r#"{"kind":"metric_card"}"#)).is_ok());
    assert!(
        validate_routine_widget_json_str(Some(&"x".repeat(ROUTINE_WIDGET_JSON_MAX_BYTES + 1)))
            .is_err()
    );
    assert!(
        validate_routine_widget_json_str(Some(r#"{"img":"data:image/jpeg;base64,AAAA"}"#)).is_err()
    );
    assert!(validate_routine_widget_json_str(Some(&"f".repeat(64))).is_err());

    // Cooldown bucket key determinism
    let b_day = compute_cooldown_bucket_key(RoutineCooldownBucket::Day, now_ms, 0);
    let b_week = compute_cooldown_bucket_key(RoutineCooldownBucket::Week, now_ms, 0);
    assert_eq!(
        compute_routine_dedup_key("r1", &b_day),
        format!("routine:r1:{b_day}")
    );
    assert!(b_week.starts_with("w-"));

    // Threshold routine: caffeine > 300mg -> fires at 350mg, dedups at +50mg same day
    let binding = ir_entity_binding(&ir, "entry");
    let mut rec1 = BTreeMap::new();
    rec1.insert("drink".into(), json!("Cold Brew"));
    rec1.insert("mg".into(), json!(350.0));
    rec1.insert("size_ml".into(), json!(350.0));
    rec1.insert("taken_at".into(), json!(now_ms));
    storage
        .insert_record(&ir.meta.island_id, "entry", 1, rec1, &binding, now_ms)
        .unwrap();

    let routine = storage
        .upsert_agent_routine(&UpsertAgentRoutine {
            routine_id: "r_caff",
            island_id: Some(&ir.meta.island_id),
            title: "High caffeine watch",
            prompt_text: "",
            trigger_kind: "threshold",
            trigger_json: r#"{"entity":"entry","metric":"sum","field":"mg","op":"gt","threshold":300,"unit":"mg"}"#,
            cooldown_bucket: "day",
            enabled: true,
            now_ms,
        })
        .unwrap();

    let eval1 = evaluate_threshold_routine(&storage, &routine, now_ms, 0).unwrap();
    assert!(eval1.triggered);
    assert!(!eval1.skipped_by_cooldown);

    let runs1 = run_threshold_routines_for_island(&storage, &ir.meta.island_id, now_ms, 0).unwrap();
    assert_eq!(runs1.len(), 1);
    assert_eq!(runs1[0].engine_mode, "offline_template");
    assert!(runs1[0].widget_json.as_deref().unwrap().len() <= ROUTINE_WIDGET_JSON_MAX_BYTES);

    // Log another 50mg in the same day -> must NOT spam inbox
    let mut rec2 = BTreeMap::new();
    rec2.insert("drink".into(), json!("Espresso"));
    rec2.insert("mg".into(), json!(50.0));
    rec2.insert("size_ml".into(), json!(60.0));
    rec2.insert("taken_at".into(), json!(now_ms + 1_000));
    storage
        .insert_record(
            &ir.meta.island_id,
            "entry",
            1,
            rec2,
            &binding,
            now_ms + 1_000,
        )
        .unwrap();

    let runs2 =
        run_threshold_routines_for_island(&storage, &ir.meta.island_id, now_ms + 1_000, 0).unwrap();
    assert!(
        runs2.is_empty(),
        "cooldown bucket must dedup same-day write"
    );
}

#[test]
fn tc_v060_39_prompt_and_guide_slice_ratchets() {
    assert!(estimate_tokens(SHAPER_SYSTEM_PROMPT) <= 1_385);
    assert!(estimate_tokens(AGENT_LOOP_SYSTEM_PROMPT) <= 950);
    for topic in [
        "archetypes",
        "node_style",
        "layout_v1",
        "micro_atoms",
        "visual_plot",
        "living_primitives",
    ] {
        assert!(estimate_tokens(get_ir_guide_slice(topic)) <= 600);
    }
}

#[test]
fn pin_widget_recursively_deduplicates_nested_container_and_child_ids() {
    use holm_ir::{ViewNode, ViewNodeKind};

    let storage = HolmStorage::open_in_memory().expect("open storage");
    let base_ir = seed_coffee_island(&storage, 1_765_950_000_000);
    let existing_home = base_ir.views.get("home").expect("home view");
    let colliding_parent_id = existing_home.id.clone();
    let colliding_child_id = existing_home
        .all_child_nodes()
        .first()
        .map(|(_, c)| c.id.clone())
        .expect("home has child");

    let nested = ViewNode {
        id: colliding_parent_id.clone(),
        column: None,
        node_style: None,
        tone_expr: None,
        cross_filter: None,
        kind: ViewNodeKind::VStack {
            spacing: Some(8),
            alignment: None,
            children: vec![sample_metric_node(&colliding_child_id, "Nested Card")],
        },
    };
    let payload = MiniWidgetPayload {
        widget_kind: MiniWidgetKind::MetricCard,
        target_island_id: base_ir.meta.island_id.clone(),
        title: "嵌套钉入".to_string(),
        suggested_query_id: None,
        suggested_query: None,
        preview_node: sample_metric_node("preview_nested", "Preview"),
        pin_node: nested,
        provenance: vec![],
    };
    let prepared = prepare_pin_mini_widget_checked(
        &storage,
        &base_ir.meta.island_id,
        &payload,
        1_765_950_000_000,
        0,
    )
    .expect("nested pin widget should deduplicate recursively and pass Gates 1-4");
    match &prepared.bundle.ops[0] {
        PatchOp::UiInsertNode { node, .. } => {
            assert_ne!(node.id, colliding_parent_id);
            let child = &node.all_child_nodes()[0].1;
            assert_ne!(child.id, colliding_child_id);
            assert_ne!(child.id, node.id);
        }
        other => panic!("expected UiInsertNode, got {other:?}"),
    }
}
