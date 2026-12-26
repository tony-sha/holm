//! Item118 R3 agent-fixes regression lock (N1 / N5 / N8 + B-AGENT-01/02).
//!
//! Covers:
//! - N8.1 substantive `get_ir_guide` slices for queries/charts/components/
//!   layout/expressions with common aliases, each within the 600 est-token cap;
//! - N8.2 deterministic lowering of the captured R3-94 metric dialects
//!   (`type:"metric"` roots, inline `value:{aggregate:{...}}` cards, structured
//!   query aggregate descriptors, bare single-column refs) into Gate-valid IR;
//! - illegal samples (unknown aggregate fn, ambiguous multi-column bare ref,
//!   explicit cross-island self reference, bad expr field) still blocked;
//! - N1 schema-on-write normalization through `add_record` and
//!   `propose_batch_mutation` (canonical ms ints/bools, whole-batch failure);
//! - N5.3 `dry_run_preview` top-level record verbs rejected BEFORE parsing;
//! - N5.4 nested action-step record verbs aliased to strict vocabulary;
//! - N5.2 shape-entry routing hint.

use holm_agent_bridge::{
    dispatch_agent_tool, estimate_tokens, get_ir_guide_slice, normalize_output, AgentToolContext,
    AgentToolState, NormalizeContext,
};
use holm_ir::{IslandIr, ViewNodeKind};
use holm_storage::HolmStorage;
use holm_validator::validate_candidate;
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_200_000_000;
const TZ_PLUS8: i32 = 28_800;
const ISLAND: &str = "item118_hike";

const HIKE_IR: &str = r#"{
  "ir_version": "1.0",
  "meta": {"island_id": "item118_hike", "name": "徒步记录", "icon": "figure.hiking", "accent": "blue"},
  "schema": {"entities": {"hike": {"fields": {
    "title": {"field_type": "text", "required": true},
    "distance_km": {"field_type": "number"},
    "duration_min": {"field_type": "number"},
    "kind": {"field_type": "enum", "enum_values": ["day", "loop"]},
    "done": {"field_type": "bool", "default": false},
    "ts": {"field_type": "timestamp"}
  }}}},
  "queries": {},
  "views": {"home": {"type": "list", "data": "queries.hike_list",
    "item_template": {"type": "record_row", "title": "{{title}}"},
    "empty_state": {"type": "empty_state", "title": "暂无徒步"}}}
}"#;

fn storage() -> HolmStorage {
    let s = HolmStorage::open_in_memory().expect("memory storage");
    // Seed stores the IR verbatim and dispatch re-parses it strictly, so run the
    // same normalization the create path uses to fill required ids/accent etc.
    let canonical = normalize_value(&serde_json::from_str(HIKE_IR).unwrap());
    let ir_json = serde_json::to_string(&canonical).unwrap();
    s.install_deterministic_seed(ISLAND, "徒步记录", &ir_json, "seed", NOW_MS - 1000)
        .expect("install item118 seed");
    s
}

fn ctx() -> AgentToolContext {
    AgentToolContext {
        now_ms: NOW_MS,
        tz_offset_secs: TZ_PLUS8,
        active_island_id: Some(ISLAND.to_string()),
        locale: "zh-Hans".to_string(),
        ..Default::default()
    }
}

fn normalize_value(raw: &Value) -> Value {
    normalize_output(&raw.to_string(), &NormalizeContext::new(None))
        .expect("normalization succeeds")
        .value
}

/// Normalize -> typed parse -> bounded repair -> Gates (no storage shadow).
fn gate_report(raw: &Value) -> holm_validator::ValidationReport {
    let normalized = normalize_value(raw);
    let mut ir: IslandIr = serde_json::from_value(normalized).expect("normalized IR parses");
    holm_agent_bridge::auto_repair_candidate_ir(None, &mut ir);
    validate_candidate(None, &ir, None, NOW_MS, TZ_PLUS8)
}

fn create_island(raw: &Value) -> holm_agent_bridge::AgentToolOutput {
    let s = HolmStorage::open_in_memory().unwrap();
    let mut state = AgentToolState::new();
    dispatch_agent_tool(
        &s,
        &mut state,
        &AgentToolContext {
            now_ms: NOW_MS,
            tz_offset_secs: TZ_PLUS8,
            ..Default::default()
        },
        "create_island",
        &json!({"summary": "qa", "ir_json": raw}).to_string(),
    )
}

fn base_ir(extra: Value) -> Value {
    let mut v: Value = serde_json::from_str(HIKE_IR).unwrap();
    if let (Some(obj), Some(extra_obj)) = (v.as_object_mut(), extra.as_object()) {
        for (k, val) in extra_obj {
            obj.insert(k.clone(), val.clone());
        }
    }
    v
}

// ---------------------------------------------------------------------------
// N8.1 guides
// ---------------------------------------------------------------------------

#[test]
fn n8_guides_are_substantive_within_token_cap_and_aliased() {
    let cases: &[(&str, &[&str])] = &[
        (
            "queries",
            &[
                "entity",
                "source_island_id",
                "filter",
                "group_by",
                "fill_empty_buckets",
                "aggregate",
                "compute",
                "order_by",
                "limit",
            ],
        ),
        ("query_spec", &["fill_empty_buckets", "order_by", "limit"]),
        ("aggregations", &["sum", "count()"]),
        (
            "charts",
            &["chart_type", "data", "x", "y", "threshold_line"],
        ),
        ("chart", &["bar", "line", "pie"]),
        (
            "components",
            &["metric_card", "field_input", "section", "record_row"],
        ),
        ("widgets", &["metric_grid", "button"]),
        ("layout", &["layout_frame", "metric_grid", "cross_filter"]),
        ("containers", &["row", "column", "section"]),
        (
            "expressions",
            &["queries.", "state.", "item.", "form.", "params.", "args.id"],
        ),
        ("expr", &["aggregate"]),
    ];
    for (topic, needles) in cases {
        let guide = get_ir_guide_slice(topic);
        assert!(!guide.trim().is_empty(), "{topic} empty");
        assert!(
            !guide.contains("Island IR sections:"),
            "{topic} fell back to stub"
        );
        let tokens = estimate_tokens(guide);
        assert!(tokens <= 600, "{topic} guide is {tokens} tokens (>600)");
        for needle in *needles {
            assert!(
                guide.contains(needle),
                "{topic} guide missing `{needle}`: {guide}"
            );
        }
    }
}

#[test]
fn n8_guide_aliases_collapse_separators() {
    for topic in [
        "query-spec",
        "Query Spec",
        "Chart-Guide",
        "core components",
        "layout_containers",
    ] {
        let g = get_ir_guide_slice(topic);
        assert!(!g.contains("Island IR sections:"), "alias {topic} -> stub");
        assert!(estimate_tokens(g) <= 600, "alias {topic} too long");
    }
}

/// Coordinator msg_e172671235b9: the guides must document the EXACT real
/// ViewNode keys. Locks the three high-risk corrections (field_input only
/// field/label/placeholder; empty_state helper text is subtitle; canonical
/// h_stack/v_stack with row/column as aliases) and the required widget keys.
#[test]
fn n8_guides_lock_exact_real_component_keys_and_reject_old_wrong_dialect() {
    let components = get_ir_guide_slice("components");
    let layout = get_ir_guide_slice("layout");
    let nodes = get_ir_guide_slice("nodes");
    let form = get_ir_guide_slice("form");
    let views = get_ir_guide_slice("views");

    // Every corrected slice stays within the N8.1 600-est-token budget.
    for (topic, guide) in [
        ("components", components),
        ("layout", layout),
        ("nodes", nodes),
        ("form", form),
        ("views", views),
    ] {
        let tokens = estimate_tokens(guide);
        assert!(tokens <= 600, "{topic} guide is {tokens} tokens (>600)");
    }

    // field_input: schema attributes (type/required/min/max/enum) live on the
    // entity schema field; node keys are field,label,placeholder?,input_style?,role?.
    assert!(components.contains("field_input keys: field,label,placeholder?,input_style?,role?"));
    assert!(form.contains("field_input node keys are field,label,placeholder?,input_style?(auto|text|multiline|segmented|pills|dropdown),role?(default|title|body|meta)"));
    assert!(components.contains("schema.entities.<e>.fields.<f>"));
    assert!(components.contains("canonical field_type"));
    assert!(
        !components.contains("field_input {field,label,type"),
        "guide must not present a node-level type attribute example"
    );

    // empty_state: helper text key is subtitle; description is only a tolerated
    // normalize input alias, not the canonical key.
    assert!(components.contains("empty_state keys: icon?,title,subtitle?,action?,action_label?"));
    assert!(components.contains("helper text is subtitle, NOT description"));
    assert!(
        !components.contains("description?"),
        "components guide must not list description as an empty_state key"
    );
    assert!(views.contains("canonical empty_state helper key is subtitle"));
    assert!(views.contains("tolerated description input alias is moved to subtitle"));

    // Required keys for the other widgets the coordinator flagged.
    assert!(components.contains("search_bar REQUIRES state_key (+placeholder?)"));
    assert!(components
        .contains("segmented_control REQUIRES state_key,options:[{value,label,icon?}] (+label?)"));
    assert!(components.contains("progress_bar REQUIRES current,target"));

    // Stacks: canonical tags first, aliases explicitly labeled.
    assert!(components.contains("Canonical stacks are h_stack/v_stack"));
    assert!(components.contains("row/column are normalize aliases only"));
    assert!(layout.contains("CANONICAL stacks are h_stack (horizontal) and v_stack (vertical)"));
    assert!(layout.contains("row/column are normalize aliases (row->h_stack, column->v_stack)"));
    assert!(nodes.contains("canonical h_stack/v_stack"));
    assert!(nodes.contains("row/column are normalize aliases"));

    // The non-existent quadrant_chart tag must not be taught; real tag is
    // quadrant_board.
    assert!(components.contains("quadrant_board"));
    assert!(!components.contains("quadrant_chart"));
}

/// Coordinator static review of a4701b3: the wrong `quadrant_chart` tag
/// survived in the standalone primitives_creative arm. Sweep every explicit
/// guide topic/alias so a wrong tag in any slice fails the build, and lock
/// primitives_creative to the same real tag as components.
#[test]
fn n8_all_guide_slices_reject_nonexistent_quadrant_chart() {
    let topics = [
        "themes",
        "patch_ops",
        "patch",
        "operations",
        "insert_node",
        "actions",
        "action",
        "steps",
        "nodes",
        "node",
        "view_nodes",
        "form",
        "forms",
        "field_input",
        "create_island",
        "create",
        "views",
        "view",
        "metric_card",
        "metrics",
        "queries",
        "query",
        "query_spec",
        "aggregations",
        "aggregate",
        "charts",
        "chart",
        "chart_guide",
        "plot",
        "viz",
        "components",
        "component",
        "core_components",
        "widgets",
        "primitives",
        "primitives_core",
        "layout",
        "layouts",
        "containers",
        "expressions",
        "expression",
        "templates",
        "primitives_creative",
        "primitives_media",
        "archetypes",
        "node_style",
        "layout_v1",
        "micro_atoms",
        "visual_plot",
        "living_primitives",
    ];
    for topic in topics {
        let guide = get_ir_guide_slice(topic);
        assert!(
            !guide.contains("quadrant_chart"),
            "guide topic `{topic}` teaches nonexistent tag quadrant_chart: {guide}"
        );
    }

    let creative = get_ir_guide_slice("primitives_creative");
    let components = get_ir_guide_slice("components");
    assert!(creative.contains("quadrant_board"));
    assert!(components.contains("quadrant_board"));
}

/// Drift lock driven by the compiled IR itself: every patchable key of the
/// high-risk leaf nodes must be documented in COMPONENTS_GUIDE, so an IR key
/// rename/addition forces a guide update rather than silently desyncing.
#[test]
fn n8_components_guide_covers_every_ir_allowed_patch_key() {
    let guide = get_ir_guide_slice("components");
    let kinds: &[(&str, ViewNodeKind)] = &[
        (
            "field_input",
            ViewNodeKind::FieldInput {
                field: "title".into(),
                label: "标题".into(),
                placeholder: None,
                input_style: holm_ir::FieldInputStyle::Auto,
                role: holm_ir::FieldInputRole::Default,
            },
        ),
        (
            "empty_state",
            ViewNodeKind::EmptyState {
                icon: None,
                title: "暂无".into(),
                subtitle: None,
                action: None,
                action_label: None,
                starter_prompts: None,
            },
        ),
        (
            "search_bar",
            ViewNodeKind::SearchBar {
                state_key: "q".into(),
                placeholder: None,
            },
        ),
        (
            "progress_bar",
            ViewNodeKind::ProgressBar {
                label: None,
                current: "3".into(),
                target: "10".into(),
                subtitle: None,
                show_percentage: None,
                tone: None,
            },
        ),
        (
            "segmented_control",
            ViewNodeKind::SegmentedControl {
                state_key: "filter".into(),
                label: None,
                options: vec![],
            },
        ),
    ];
    for (name, kind) in kinds {
        for key in kind.allowed_patch_fields() {
            assert!(
                guide.contains(key),
                "components guide missing real `{name}` key `{key}` (IR allowed_patch_fields)"
            );
        }
    }
}

/// Every shape documented by the corrected guides must be a legal Gate-valid
/// dialect end to end (keys exactly as taught; Gate strength unchanged).
#[test]
fn n8_documented_component_shapes_pass_gate() {
    let raw = json!({
        "ir_version": "1.0",
        "meta": {"island_id": ISLAND, "name": "指南形状", "icon": "figure.hiking", "accent": "blue"},
        "schema": {"entities": {"hike": {"fields": {
            "title": {"field_type": "text", "required": true},
            "done": {"field_type": "bool", "default": false}
        }}}},
        "state": {
            "query_text": {"field_type": "text", "default": ""},
            "kind_filter": {"field_type": "text", "default": "day"}
        },
        "queries": {},
        "actions": {
            "submit_hike": {"steps": [
                {"op": "insert_record", "entity": "hike", "data": {"title": "{{form.title}}"}}
            ]}
        },
        "views": {
            "home": {
                "id": "home_page", "type": "v_stack", "spacing": 12,
                "children": [
                    {"id": "top_row", "type": "h_stack", "spacing": 8, "children": [
                        {"id": "search", "type": "search_bar", "state_key": "query_text", "placeholder": "搜索"},
                        {"id": "kind_seg", "type": "segmented_control", "state_key": "kind_filter",
                         "label": "类型",
                         "options": [{"value": "day", "label": "单日"}, {"value": "loop", "label": "环线"}]}
                    ]},
                    {"id": "goal", "type": "progress_bar", "current": "3", "target": "10",
                     "label": "本周目标", "show_percentage": true},
                    {"id": "create_form", "type": "form", "entity": "hike", "mode": "create",
                     "submit_action": "submit_hike", "submit_label": "保存",
                     "children": [
                         {"id": "title_input", "type": "field_input",
                          "field": "title", "label": "标题", "placeholder": "输入徒步标题"}
                     ]},
                    {"id": "empty", "type": "empty_state", "title": "暂无徒步",
                     "subtitle": "用上方表单记录第一条"}
                ]
            }
        }
    });
    let report = gate_report(&raw);
    assert!(
        report.is_valid(),
        "guide-documented component shapes must pass Gates: {:?}",
        report.errors
    );
}

// ---------------------------------------------------------------------------
// N8.2 dialect locks (R3-94 chain)
// ---------------------------------------------------------------------------

#[test]
fn r3_94_type_metric_root_lowers_to_metric_card_and_query() {
    let raw = base_ir(json!({
        "views": {
            "distance_total": {
                "type": "metric",
                "title": "总里程（公里）",
                "entity": "hike",
                "aggregate": {"op": "sum", "field": "distance_km"},
                "empty_state": "暂无里程"
            }
        }
    }));
    let normalized = normalize_value(&raw);
    // Downstream canonicalization may rename a sole root view to `home` and
    // propagate the ref; discover the synthesized query id from the template.
    let card = normalized["views"]
        .as_object()
        .unwrap()
        .values()
        .find(|v| v["type"] == "metric_card")
        .expect("metric_card present");
    assert_eq!(card["label"], "总里程（公里）");
    let template = card["value"].as_str().unwrap();
    let qid = template
        .strip_prefix("{{queries.")
        .and_then(|s| s.strip_suffix(".value}}"))
        .expect("canonical query template");
    let q = &normalized["queries"][qid];
    assert_eq!(q["entity"], "hike");
    assert_eq!(q["aggregate"]["value"], "sum(distance_km)");
    // Self island id must not be emitted as source_island_id (Gate2 self ref).
    assert!(q.get("source_island_id").is_none());

    let report = gate_report(&raw);
    assert!(
        report.is_valid(),
        "metric-root lift must pass Gates: {:?}",
        report.errors
    );
}

#[test]
fn r3_94_inline_value_aggregate_lowers_to_query_template() {
    let raw = base_ir(json!({
        "views": {
            "stats": {
                "type": "metric_card",
                "id": "distance_stat",
                "label": "总里程",
                "value": {"aggregate": {
                    "island_id": "item118_hike", "entity": "hike",
                    "fn": "sum", "field": "distance_km"
                }}
            }
        }
    }));
    let normalized = normalize_value(&raw);
    let card = normalized["views"]
        .as_object()
        .unwrap()
        .values()
        .find(|v| v["type"] == "metric_card")
        .expect("metric_card present");
    let template = card["value"].as_str().unwrap();
    let qid = template
        .strip_prefix("{{queries.")
        .and_then(|s| s.strip_suffix(".value}}"))
        .expect("canonical query template");
    let q = &normalized["queries"][qid];
    assert_eq!(q["aggregate"]["value"], "sum(distance_km)");
    assert!(q.get("source_island_id").is_none(), "self island omitted");

    let report = gate_report(&raw);
    assert!(
        report.is_valid(),
        "inline aggregate lift must pass Gates: {:?}",
        report.errors
    );
}

#[test]
fn r3_94_structured_query_descriptor_and_bare_ref_complete() {
    // Seq35 dialect: aggregate {fn,field} at query slot + bare {{queries.qid}}.
    let raw = base_ir(json!({
        "queries": {
            "total_distance": {
                "entity": "hike",
                "aggregate": {"fn": "sum", "field": "distance_km"}
            }
        },
        "views": {
            "home": {
                "type": "metric_card", "id": "total_card", "label": "总里程",
                "value": "{{queries.total_distance}}"
            }
        }
    }));
    let normalized = normalize_value(&raw);
    assert_eq!(
        normalized["queries"]["total_distance"]["aggregate"]["value"],
        "sum(distance_km)"
    );
    assert_eq!(
        normalized["views"]["home"]["value"],
        "{{queries.total_distance.value}}"
    );
    let report = gate_report(&raw);
    assert!(
        report.is_valid(),
        "bare-ref completion must pass Gates: {:?}",
        report.errors
    );
}

#[test]
fn r3_94_canonical_column_map_form_still_works() {
    // Seq37/38 success shape must keep working (regression against over-lowering).
    let raw = base_ir(json!({
        "queries": {
            "distance_stats": {
                "entity": "hike",
                "aggregate": {"total": "sum(distance_km)"}
            }
        },
        "views": {
            "home": {
                "type": "metric_card", "id": "m1", "label": "总里程",
                "value": "{{queries.distance_stats.total}}"
            }
        }
    }));
    let normalized = normalize_value(&raw);
    assert_eq!(
        normalized["queries"]["distance_stats"]["aggregate"]["total"],
        "sum(distance_km)"
    );
    assert_eq!(
        normalized["views"]["home"]["value"],
        "{{queries.distance_stats.total}}"
    );
    let report = gate_report(&raw);
    assert!(
        report.is_valid(),
        "canonical form must pass Gates: {:?}",
        report.errors
    );
}

#[test]
fn n8_illegal_unknown_aggregate_fn_still_blocked() {
    let raw = base_ir(json!({
        "queries": {"q": {"entity": "hike", "aggregate": {"value": {"op": "median", "field": "distance_km"}}}},
        "views": {"home": {"type": "metric_card", "id": "c", "label": "x", "value": "{{queries.q.value}"}}
    }));
    // The unknown descriptor must NOT be silently compiled.
    let normalized = normalize_value(&raw);
    assert!(
        normalized["queries"]["q"]["aggregate"]["value"].is_object(),
        "unknown op descriptor left for strict contract: {}",
        normalized["queries"]["q"]["aggregate"]["value"]
    );
    let out = create_island(&raw);
    assert!(!out.ok, "unknown fn must be rejected");
    assert!(matches!(
        out.error_code.as_deref(),
        Some("INVALID_IR") | Some("VALIDATION_FAILED")
    ));
}

#[test]
fn n8_illegal_multi_column_bare_ref_still_gate_blocked() {
    let raw = base_ir(json!({
        "queries": {"q": {"entity": "hike", "aggregate": {
            "total": "sum(distance_km)", "n": "count()"
        }}},
        "views": {"home": {"type": "metric_card", "id": "c", "label": "x", "value": "{{queries.q}}"}}
    }));
    let normalized = normalize_value(&raw);
    // Two output columns => bare ref must not be guessed.
    assert_eq!(normalized["views"]["home"]["value"], "{{queries.q}}");
    let out = create_island(&raw);
    assert!(!out.ok, "ambiguous bare ref must be blocked");
    assert_eq!(out.error_code.as_deref(), Some("VALIDATION_FAILED"));
}

#[test]
fn n8_explicit_self_source_island_still_gate_blocked() {
    let raw = base_ir(json!({
        "queries": {"q": {
            "entity": "hike",
            "source_island_id": "item118_hike",
            "aggregate": {"value": "sum(distance_km)"}
        }},
        "views": {"home": {"type": "metric_card", "id": "c", "label": "x", "value": "{{queries.q.value}}"}}
    }));
    let report = gate_report(&raw);
    assert!(
        !report.is_valid(),
        "explicit self reference must remain invalid"
    );
    assert!(report
        .errors
        .iter()
        .any(|e| e.code.contains("cross_island_self_reference")));
}

#[test]
fn n8_bad_aggregate_field_still_gate_blocked() {
    let raw = base_ir(json!({
        "queries": {"q": {"entity": "hike", "aggregate": {"value": "sum(not_a_column)"}}},
        "views": {"home": {"type": "metric_card", "id": "c", "label": "x", "value": "{{queries.q.value}}"}}
    }));
    let report = gate_report(&raw);
    assert!(
        !report.is_valid(),
        "unknown aggregate field must be blocked"
    );
}

// ---------------------------------------------------------------------------
// N1 write path through dispatch
// ---------------------------------------------------------------------------

#[test]
fn n1_add_record_stores_canonical_timestamp_ms_and_bool() {
    let s = storage();
    let mut state = AgentToolState::new();
    let out = dispatch_agent_tool(
        &s,
        &mut state,
        &ctx(),
        "add_record",
        &json!({
            "island_id": ISLAND,
            "entity": "hike",
            "fields": {
                "title": "周末环线",
                "distance_km": "12.5",
                "done": "true",
                "kind": "loop",
                "ts": "2026-12-24T08:43:00+08:00"
            }
        })
        .to_string(),
    );
    assert!(
        out.ok,
        "add_record failed: {} {}",
        out.error_code.unwrap_or_default(),
        out.payload_json
    );
    let records = s.list_records(ISLAND, "hike", None).unwrap();
    assert_eq!(records.len(), 1);
    let p = &records[0].payload;
    assert_eq!(p["distance_km"], json!(12.5_f64));
    assert_eq!(p["done"], json!(true));
    // 2026-12-24T08:43:00+08:00 == 2026-12-24T00:43:00Z.
    assert_eq!(p["ts"], json!(1_798_072_980_000_i64));
}

#[test]
fn n1_add_record_unknown_field_uses_schema_choice_gate_and_writes_nothing() {
    let s = storage();
    let mut state = AgentToolState::new();
    let out = dispatch_agent_tool(
        &s,
        &mut state,
        &ctx(),
        "add_record",
        &json!({
            "island_id": ISLAND,
            "entity": "hike",
            "fields": {"title": "x", "extra": 1}
        })
        .to_string(),
    );
    assert!(!out.ok);
    // Pre-existing bounded recovery gate: reject + offer schema extension.
    assert_eq!(out.error_code.as_deref(), Some("SCHEMA_CHOICE_REQUIRED"));
    let payload: Value = serde_json::from_str(&out.payload_json).unwrap();
    let unknown = payload["unknown_fields"].as_array().unwrap();
    assert!(unknown.contains(&json!("extra")), "payload={payload}");
    assert!(s.list_records(ISLAND, "hike", None).unwrap().is_empty());
}

#[test]
fn n1_add_record_rejects_bad_enum_with_field_path() {
    let s = storage();
    let mut state = AgentToolState::new();
    let out = dispatch_agent_tool(
        &s,
        &mut state,
        &ctx(),
        "add_record",
        &json!({
            "island_id": ISLAND,
            "entity": "hike",
            "fields": {"title": "x", "kind": "bogus"}
        })
        .to_string(),
    );
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("INVALID_RECORD_FIELDS"));
    let payload: Value = serde_json::from_str(&out.payload_json).unwrap();
    let paths: Vec<&str> = payload["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["field_path"].as_str().unwrap())
        .collect();
    assert!(paths.contains(&"kind"), "paths={paths:?}");
    assert!(s.list_records(ISLAND, "hike", None).unwrap().is_empty());
}

#[test]
fn n1_update_record_rejects_required_null() {
    let s = storage();
    let mut state = AgentToolState::new();
    let add = dispatch_agent_tool(
        &s,
        &mut state,
        &ctx(),
        "add_record",
        &json!({"island_id": ISLAND, "entity": "hike", "fields": {"title": "keep", "kind": "day"}})
            .to_string(),
    );
    assert!(add.ok, "seed add failed: {}", add.payload_json);
    let rid: String = serde_json::from_str::<Value>(&add.payload_json).unwrap()["record_id"]
        .as_str()
        .unwrap()
        .to_string();

    let out = dispatch_agent_tool(
        &s,
        &mut state,
        &ctx(),
        "update_record",
        &json!({"island_id": ISLAND, "entity": "hike", "record_id": rid,
                 "fields": {"title": Value::Null}})
        .to_string(),
    );
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("INVALID_RECORD_FIELDS"));
    // Title untouched.
    let rec = s.list_records(ISLAND, "hike", None).unwrap().remove(0);
    assert_eq!(rec.payload["title"], json!("keep"));
}

#[test]
fn n1_batch_validation_is_all_or_nothing_with_no_pending() {
    let s = storage();
    let mut state = AgentToolState::new();
    let out = dispatch_agent_tool(
        &s,
        &mut state,
        &ctx(),
        "propose_batch_mutation",
        &json!({"summary": "批量徒步", "items": [
            {"op": "create", "island_id": ISLAND, "entity": "hike",
             "fields": {"title": "valid one", "distance_km": 3}},
            {"op": "create", "island_id": ISLAND, "entity": "hike",
             "fields": {"title": "bad", "kind": "nope"}}
        ]})
        .to_string(),
    );
    assert!(!out.ok, "invalid batch must fail: {}", out.payload_json);
    assert_eq!(out.error_code.as_deref(), Some("INVALID_RECORD_FIELDS"));
    assert!(state.pending.is_empty(), "no pending batch may be stored");
    assert!(s.list_records(ISLAND, "hike", None).unwrap().is_empty());
}

#[test]
fn n1_batch_success_saves_normalized_typed_payload() {
    let s = storage();
    let mut state = AgentToolState::new();
    let out = dispatch_agent_tool(
        &s,
        &mut state,
        &ctx(),
        "propose_batch_mutation",
        &json!({"summary": "批量徒步", "items": [
            {"op": "create", "island_id": ISLAND, "entity": "hike",
             "fields": {"title": "a", "distance_km": "4.2", "done": "false",
                        "ts": "2026-12-24"}}
        ]})
        .to_string(),
    );
    assert!(
        out.ok,
        "batch should pass: {} {}",
        out.error_code.unwrap_or_default(),
        out.payload_json
    );
    assert_eq!(state.pending.len(), 1);
    let pending = state.pending.values().next().unwrap();
    match pending {
        holm_agent_bridge::AgentPendingItem::BatchConfirm { ops, .. } => {
            assert_eq!(ops.len(), 1);
            match &ops[0] {
                holm_storage::BatchMutationOp::Create { fields, .. } => {
                    assert_eq!(fields["distance_km"], json!(4.2_f64));
                    assert_eq!(fields["done"], json!(false));
                    // Offset-less date in +08:00 -> 2026-12-23T16:00:00Z.
                    assert_eq!(fields["ts"], json!(1_798_041_600_000_i64));
                }
                other => panic!("expected Create op, got {other:?}"),
            }
        }
        other => panic!("expected BatchConfirm, got {other:?}"),
    }
    // Preview stage writes nothing directly.
    assert!(s.list_records(ISLAND, "hike", None).unwrap().is_empty());
}

// ---------------------------------------------------------------------------
// N5 write routing
// ---------------------------------------------------------------------------

#[test]
fn n5_dry_run_top_level_record_verb_rejected_before_parsing() {
    let s = storage();
    let mut state = AgentToolState::new();
    // Deliberately malformed IR-ish payload inside the op: the verb gate must
    // fire before any normalization/parse and return INVALID_PATCH.
    let out = dispatch_agent_tool(
        &s,
        &mut state,
        &ctx(),
        "dry_run_preview",
        &json!({"island_id": ISLAND, "ops": [
            {"op": "add_record", "entity": "hike", "fields": {"title": "x"}},
            {"op": "ui.insert_node", "view_id": "home"}
        ]})
        .to_string(),
    );
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("INVALID_PATCH"));
    let payload: Value = serde_json::from_str(&out.payload_json).unwrap();
    assert_eq!(payload["bad_op"], json!("add_record"));
    assert!(payload["error"].as_str().unwrap().contains("对话入口"));
}

#[test]
fn n5_dry_run_accepts_structural_patch_ops_after_gate() {
    let s = storage();
    let mut state = AgentToolState::new();
    // A structural op against the seeded head must not be verb-rejected; it may
    // fail later validation but never with INVALID_PATCH record-verb code.
    let out = dispatch_agent_tool(
        &s,
        &mut state,
        &ctx(),
        "dry_run_preview",
        &json!({"island_id": ISLAND, "ops": [
            {"op": "query.upsert", "query_id": "q2", "spec": {"entity": "hike"}}
        ]})
        .to_string(),
    );
    assert_ne!(out.error_code.as_deref(), Some("INVALID_PATCH"));
}

#[test]
fn n5_nested_action_step_record_verbs_alias_to_strict_ops() {
    let raw = json!({
        "meta": {"island_id": "alias_island"},
        "actions": {
            "add_hike": {"steps": [
                {"op": "add_record", "entity": "hike", "data": {"title": "{{form.title}}"}},
                {"op": "edit_record", "entity": "hike", "record_id": "args.id", "data": {"done": true}},
                {"op": "remove_record", "entity": "hike", "record_id": "args.id"}
            ]}
        }
    });
    let normalized = normalize_value(&raw);
    let steps = &normalized["actions"]["add_hike"]["steps"];
    assert_eq!(steps[0]["op"], "insert_record");
    assert_eq!(steps[1]["op"], "update_record");
    assert_eq!(steps[2]["op"], "delete_record");
}

#[test]
fn n5_shape_entry_hint_routes_record_writes_to_conversation() {
    use holm_agent_bridge::entry_context::{
        build_session_entry_context, SessionEntryMode, SessionEntryRequest,
    };
    let s = storage();
    let req = SessionEntryRequest {
        mode: SessionEntryMode::ShapeIsland,
        active_island_id: Some(ISLAND.to_string()),
        focused_node_id: None,
        focused_record_id: None,
        focused_entity: None,
        focused_display_label: None,
        include_memories: false,
        locale: "zh-Hans".to_string(),
        now_ms: NOW_MS,
        tz_offset_secs: TZ_PLUS8,
    };
    let ctx_out = build_session_entry_context(&s, &req).expect("shape context builds");
    assert!(ctx_out.context_envelope.contains("记录读写归对话入口"));
    assert!(ctx_out.context_envelope.contains("Talk Bar"));
    assert!(ctx_out.context_envelope.contains("dry_run_preview"));
    assert!(ctx_out.estimated_tokens as usize <= 650);
}
