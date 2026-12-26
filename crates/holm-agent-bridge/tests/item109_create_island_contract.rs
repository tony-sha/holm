//! Item109 L2 contract regression: the single bounded normalization/repair
//! pipeline shared by `create_island`, `dry_run_preview` and `patch_island`.
//!
//! Every fixture below is a **synthetic, sanitized** reduction of the two real
//! production failure shapes captured in the Item109 triage corpus:
//!
//! * the HXEJ envelope dialect (`island{...}` wrapper + `schema.entities` +
//!   `steps` actions + `row_actions` list wiring + emoji icon), and
//! * the HYQK flat `$form.*` / `integer` / object-empty-state dialect whose
//!   `{label,view}` shortcut needs a synthesized navigate action.
//!
//! Assertions pin: identity/theme lifting, icon/accent canonicalization,
//! action `type->op` / `fields|values->data` aliases, row `record_id` alias
//! convergence to gate-legal `args.id`, explicit-path preservation, view
//! lowering, the identity/gate boundaries, idempotency, the 128-repair
//! budget, and an isolated temp-SQLite `create_island` -> `dry_run_preview`
//! chain.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use holm_agent_bridge::normalize::auto_repair_candidate_ir_with_budget;
use holm_agent_bridge::{
    auto_repair_candidate_ir, dispatch_agent_tool, estimate_tokens, get_ir_guide_slice,
    normalize_output, AgentPendingItem, AgentToolContext, AgentToolOutput, AgentToolState,
    NormalizeContext, MAX_REPAIRS_PER_ROUND,
};
use holm_ir::IslandIr;
use holm_runtime::run_dry_run_preview;
use holm_storage::HolmStorage;
use holm_validator::validate_candidate;
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_200_000_000;
const TZ_OFFSET_SECS: i32 = 28_800;

// ---------------------------------------------------------------------------
// Pipeline helpers
// ---------------------------------------------------------------------------

fn normalize(raw: &Value) -> Value {
    normalize_output(&raw.to_string(), &NormalizeContext::new(None))
        .expect("Item109 normalization always succeeds for well-formed JSON")
        .value
}

fn normalize_logged(raw: &Value) -> holm_agent_bridge::NormalizedOutput {
    normalize_output(&raw.to_string(), &NormalizeContext::new(None))
        .expect("Item109 normalization always succeeds for well-formed JSON")
}

/// Run the exact create/dry-run candidate pipeline: JSON normalization ->
/// typed parse -> bounded typed repair -> Gates 1..=3 (no storage shadow).
fn pipeline(raw: &Value) -> (Value, IslandIr, holm_validator::ValidationReport) {
    let normalized = normalize_logged(raw);
    let mut ir: IslandIr =
        serde_json::from_value(normalized.value.clone()).expect("normalized IR must deserialize");
    auto_repair_candidate_ir(None, &mut ir);
    let report = validate_candidate(None, &ir, None, NOW_MS, TZ_OFFSET_SECS);
    (normalized.value, ir, report)
}

fn err_codes(report: &holm_validator::ValidationReport) -> Vec<String> {
    report
        .errors
        .iter()
        .map(|e| format!("g{}:{}", e.gate, e.code))
        .collect()
}

// ---------------------------------------------------------------------------
// Synthetic fixtures (compact, faithful reductions of the real corpus shapes)
// ---------------------------------------------------------------------------

/// Shape A: `island` envelope + emoji identity + `steps` actions + row wiring.
fn hxej_envelope() -> Value {
    json!({
        "version": "1.0",
        "island": {
            "id": "travel_wishlist",
            "name": "旅行愿望清单",
            "icon": "🧳",
            "description": "收集想去的地方",
            "theme": {"style": "minimal", "accent": "indigo"}
        },
        "schema": {"entities": {"wish": {
            "label": "愿望",
            "fields": {
                "name": {"type": "text", "required": true},
                "place": {"type": "text"},
                "desire": {"type": "enum", "options": [
                    {"value": "must", "label": "必去"},
                    {"value": "high", "label": "想去"}]},
                "done": {"type": "bool", "default": false}
            }
        }}},
        "actions": {
            "add_wish": {"name": "添加愿望", "label": "添加愿望", "steps": [
                {"type": "insert_record", "entity": "wish", "values": {
                    "name": "{{form.name}}", "place": "$form.place",
                    "desire": "{{form.desire}}", "done": "{{form.done}}"}}]},
            "check_in_wish": {"name": "打卡", "label": "打卡", "steps": [
                {"type": "update_record", "entity": "wish",
                 "record_id": "{{item.id}}", "fields": {"done": "true"}}]}
        },
        "views": {
            "wish_list": {"type": "list", "entity": "wish", "default": true,
                "fields": ["name", "place", "desire"],
                "row_actions": ["check_in_wish"],
                "sort": {"field": "created_at", "order": "desc"}},
            "add_wish_form": {"type": "form", "submit_action": "add_wish",
                "fields": ["name", "place", "desire"]}
        }
    })
}

/// Shape B: flat root identity + `$form.*` values + integer + object empty
/// state with `{label, view}` shortcut.
fn hyqk_flat_dialect() -> Value {
    json!({
        "id": "reading_notes",
        "title": "读书笔记",
        "schema": {"entities": {"book": {"fields": {
            "title": {"type": "text", "required": true},
            "pages": {"type": "integer", "min": 1},
            "rating": {"type": "number", "min": 1, "max": 5}
        }}}},
        "actions": {"add_book": {"steps": [
            {"type": "insert_record", "entity": "book", "values": {
                "title": "$form.title", "pages": "$form.pages",
                "rating": "$form.rating"}}]}},
        "views": {
            "books": {"type": "list", "entity": "book",
                "fields": ["title", "pages", "rating"],
                "empty_state": {"title": "还没有读书记录",
                    "description": "添加第一本书，记下页数和评分。",
                    "action": {"label": "添加书籍", "view": "add_book_form"}}},
            "add_book_form": {"type": "form", "submit_action": "add_book",
                "fields": ["title", "pages", "rating"]}
        },
        "default_view": "books"
    })
}

// ---------------------------------------------------------------------------
// 1. Flagship shape A converges to a fully valid canonical IR
// ---------------------------------------------------------------------------

#[test]
fn hxej_envelope_lifts_identity_and_repairs_actions_to_valid_ir() {
    let raw = hxej_envelope();
    let (norm, _ir, report) = pipeline(&raw);

    assert!(
        report.is_valid(),
        "HXEJ envelope shape must pass Gates 1..=3, got {:?}",
        err_codes(&report)
    );

    // Identity/theme wrapper lifted to canonical meta; root wrapper removed.
    assert_eq!(norm["meta"]["island_id"].as_str(), Some("travel_wishlist"));
    assert_eq!(norm["meta"]["name"].as_str(), Some("旅行愿望清单"));
    assert_eq!(norm["meta"]["description"].as_str(), Some("收集想去的地方"));
    assert_eq!(norm["meta"]["icon"].as_str(), Some("airplane"));
    assert_eq!(norm["meta"]["accent"].as_str(), Some("blue"));
    assert!(
        norm.get("island").is_none(),
        "island wrapper must be unwrapped"
    );
    assert!(
        norm.get("id").is_none(),
        "root id must be lifted and removed"
    );

    // Action dialect: type->op, values/fields->data, row id -> args.id.
    let add_step = &norm["actions"]["add_wish"]["steps"][0];
    assert_eq!(add_step["op"].as_str(), Some("insert_record"));
    assert_eq!(add_step["entity"].as_str(), Some("wish"));
    assert_eq!(add_step["data"]["name"].as_str(), Some("form.name"));
    assert_eq!(add_step["data"]["place"].as_str(), Some("form.place"));
    assert_eq!(add_step["data"]["desire"].as_str(), Some("form.desire"));
    assert_eq!(add_step["data"]["done"].as_str(), Some("form.done"));

    let check_step = &norm["actions"]["check_in_wish"]["steps"][0];
    assert_eq!(check_step["op"].as_str(), Some("update_record"));
    assert_eq!(check_step["record_id"].as_str(), Some("args.id"));
    assert_eq!(check_step["data"]["done"].as_str(), Some("true"));

    // Entity field aliases preserved with constraints and labels.
    let desire = &norm["schema"]["entities"]["wish"]["fields"]["desire"];
    assert_eq!(desire["field_type"].as_str(), Some("enum"));
    assert_eq!(
        desire["enum_values"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>()),
        Some(vec!["must", "high"])
    );
    // Object option labels survive in the normalized JSON even though the
    // typed FieldSpec contract keeps only enum_values.
    assert_eq!(desire["options"][0]["label"].as_str(), Some("必去"));
    assert_eq!(desire["options"][1]["value"].as_str(), Some("high"));
    let done = &norm["schema"]["entities"]["wish"]["fields"]["done"];
    assert_eq!(done["field_type"].as_str(), Some("bool"));
    assert_eq!(done["default"].as_bool(), Some(false));

    // Query synthesis + canonical list binding.
    assert_eq!(
        norm["queries"]["wish_list"]["entity"].as_str(),
        Some("wish")
    );
    assert_eq!(
        norm["views"]["home"]["data"].as_str(),
        Some("queries.wish_list")
    );

    // Row tap wiring uses the gate-settled item binding contract.
    let tap = &norm["views"]["home"]["item_template"]["on_tap"];
    assert_eq!(tap["action"].as_str(), Some("check_in_wish"));
    assert_eq!(tap["params"]["id"].as_str(), Some("{{item._id}}"));
    assert_eq!(
        norm["views"]["home"]["item_template"]["title"].as_str(),
        Some("{{item.name}}")
    );

    // Form lowered to canonical field_input children.
    let form = &norm["views"]["add_wish_form"];
    assert_eq!(form["type"].as_str(), Some("form"));
    assert_eq!(form["submit_action"].as_str(), Some("add_wish"));
    let children = form["children"].as_array().expect("form children");
    assert_eq!(children.len(), 3);
    for (i, field) in ["name", "place", "desire"].iter().enumerate() {
        assert_eq!(children[i]["type"].as_str(), Some("field_input"));
        assert_eq!(children[i]["field"].as_str(), Some(*field));
    }
}

// ---------------------------------------------------------------------------
// 2. Flagship shape B ($dialect flat root) converges and synthesizes nav
// ---------------------------------------------------------------------------

#[test]
fn hyqk_flat_dialect_dollar_aliases_and_empty_state_action() {
    let raw = hyqk_flat_dialect();
    let (norm, ir, report) = pipeline(&raw);

    assert!(
        report.is_valid(),
        "HYQK flat dialect must converge to valid IR, got {:?}",
        err_codes(&report)
    );
    assert_eq!(ir.meta.island_id, "reading_notes");
    // Missing icon keeps the long-standing whitelisted generic default.
    assert_eq!(norm["meta"]["icon"].as_str(), Some("sparkles"));
    assert_eq!(norm["meta"]["accent"].as_str(), Some("blue"));

    // integer alias -> number, min/max preserved.
    let pages = &norm["schema"]["entities"]["book"]["fields"]["pages"];
    assert_eq!(pages["field_type"].as_str(), Some("number"));
    assert_eq!(pages["min"].as_u64(), Some(1));
    let rating = &norm["schema"]["entities"]["book"]["fields"]["rating"];
    assert_eq!(rating["field_type"].as_str(), Some("number"));
    assert_eq!(rating["min"].as_u64(), Some(1));
    assert_eq!(rating["max"].as_u64(), Some(5));

    let step = &norm["actions"]["add_book"]["steps"][0];
    assert_eq!(step["op"].as_str(), Some("insert_record"));
    assert_eq!(step["data"]["title"].as_str(), Some("form.title"));
    assert_eq!(step["data"]["pages"].as_str(), Some("form.pages"));
    assert_eq!(step["data"]["rating"].as_str(), Some("form.rating"));

    // default_view redirected to the canonical home key.
    assert_eq!(norm["default_view"].as_str(), Some("home"));
    assert!(norm["views"]["home"].is_object());
    assert!(norm["views"].get("books").is_none());
    assert_eq!(
        norm["views"]["home"]["data"].as_str(),
        Some("queries.book_list")
    );

    // Object empty-state shortcut lowered to canonical empty_state + a
    // synthesized navigate action the gate can resolve.
    let empty = &norm["views"]["home"]["empty_state"];
    assert_eq!(empty["type"].as_str(), Some("empty_state"));
    assert_eq!(empty["title"].as_str(), Some("还没有读书记录"));
    assert_eq!(
        empty["subtitle"].as_str(),
        Some("添加第一本书，记下页数和评分。")
    );
    assert_eq!(empty["action_label"].as_str(), Some("添加书籍"));
    let nav_action = empty["action"]["action"].as_str().expect("nav action id");
    assert!(
        nav_action.starts_with("item109_nav_"),
        "expected synthesized nav action, got {nav_action}"
    );
    let nav_step = &norm["actions"][nav_action]["steps"][0];
    assert_eq!(nav_step["op"].as_str(), Some("navigate"));
    assert_eq!(nav_step["view_id"].as_str(), Some("add_book_form"));
    assert_eq!(nav_step["presentation"].as_str(), Some("sheet"));

    assert_eq!(
        norm["views"]["home"]["item_template"]["title"].as_str(),
        Some("{{item.title}}")
    );
}

// ---------------------------------------------------------------------------
// 3. record_id alias table -> gate-legal args.id
// ---------------------------------------------------------------------------

#[test]
fn record_id_aliases_all_converge_to_args_id() {
    let mut actions = json!({});
    // An insert program makes the draft contract-ready so list entity->query
    // completion runs; the alias table itself is repaired independently.
    actions["add_task"] = json!({"steps": [{
        "op": "insert_record", "entity": "task", "data": {"title": "1"}
    }]});
    let aliases = ["record.id", "item.id", "{{record.id}}", "{{item.id}}", "id"];
    for (i, alias) in aliases.iter().enumerate() {
        actions[format!("a{i}")] = json!({"steps": [{
            "op": "update_record", "entity": "task",
            "record_id": alias, "data": {"title": "1"}
        }]});
    }
    // Explicit canonical / params paths must be preserved, not rewritten.
    actions["params_keep"] = json!({"steps": [{
        "op": "update_record", "entity": "task",
        "record_id": "{{params.id}}", "data": {"title": "1"}
    }]});
    actions["args_keep"] = json!({"steps": [{
        "op": "update_record", "entity": "task",
        "record_id": "args.id", "data": {"title": "1"}
    }]});

    let raw = json!({
        "meta": {"island_id": "alias_demo", "name": "别名"},
        "schema": {"entities": {"task": {"fields": {"title": {"type": "text"}}}}},
        "actions": actions,
        "views": {"home": {"type": "list", "entity": "task", "fields": ["title"],
            "item_template": {"type": "record_row", "title": "{{title}}"},
            "empty_state": {"type": "empty_state", "title": "暂无"}}}
    });
    let norm = normalize(&raw);
    for i in 0..aliases.len() {
        let rid = norm["actions"][format!("a{i}")]["steps"][0]["record_id"]
            .as_str()
            .unwrap_or("<missing>");
        assert_eq!(
            rid, "args.id",
            "alias {} must converge to args.id",
            aliases[i]
        );
    }
    assert_eq!(
        norm["actions"]["params_keep"]["steps"][0]["record_id"].as_str(),
        Some("params.id"),
        "explicit params.* path must be preserved"
    );
    assert_eq!(
        norm["actions"]["args_keep"]["steps"][0]["record_id"].as_str(),
        Some("args.id")
    );

    // The converged alias table is gate-legal.
    let (_, _, report) = pipeline(&raw);
    assert!(
        report.is_valid(),
        "alias table must validate: {:?}",
        err_codes(&report)
    );
}

// ---------------------------------------------------------------------------
// 4. Explicit namespaced paths survive normalization
// ---------------------------------------------------------------------------

#[test]
fn explicit_namespaced_paths_are_preserved() {
    let raw = json!({
        "meta": {"island_id": "paths_demo", "name": "路径"},
        "schema": {"entities": {"t": {"fields": {"x": {"type": "text"}}}}},
        "actions": {"a": {"steps": [
            {"op": "insert_record", "entity": "t", "data": {
                "x": "{{form.x}}", "y": "$state.y", "z": "{{queries.q.name}}"}}]}},
        "views": {"home": {"type": "list", "entity": "t",
            "item_template": {"type": "record_row",
                "title": "{{state.x}}", "subtitle": "{{queries.q.name}}"},
            "empty_state": {"type": "empty_state", "title": "空",
                "action": {"action": "go", "params": {"id": "{{item._id}}"}}}}}
    });
    let norm = normalize(&raw);
    let data = &norm["actions"]["a"]["steps"][0]["data"];
    assert_eq!(data["x"].as_str(), Some("form.x"));
    assert_eq!(data["y"].as_str(), Some("state.y"));
    assert_eq!(data["z"].as_str(), Some("queries.q.name"));

    // Mustache templates in view nodes retain braces verbatim.
    let tpl = &norm["views"]["home"]["item_template"];
    assert_eq!(tpl["title"].as_str(), Some("{{state.x}}"));
    assert_eq!(tpl["subtitle"].as_str(), Some("{{queries.q.name}}"));
    // Explicit row binding params are untouched.
    assert_eq!(
        norm["views"]["home"]["empty_state"]["action"]["params"]["id"].as_str(),
        Some("{{item._id}}")
    );
}

// ---------------------------------------------------------------------------
// 5. Name-only identity stays at the wall; dispatch is actionable
// ---------------------------------------------------------------------------

#[test]
fn name_only_document_hits_actionable_identity_wall() {
    let raw = json!({
        "name": "旅行愿望清单",
        "schema": {"entities": {"destination": {"fields": {"place": {"type": "text"}}}}},
        "views": {"list": {"type": "list", "entity": "destination"}}
    });
    let norm = normalize(&raw);
    assert!(
        norm["meta"].get("island_id").is_none(),
        "normalization must never mint a storage primary key"
    );
    assert_eq!(norm["meta"]["name"].as_str(), Some("旅行愿望清单"));

    let parse: Result<IslandIr, _> = serde_json::from_value(norm);
    assert!(parse.is_err(), "missing island_id must fail typed parse");

    let mut h = ContractHarness::new("identity");
    let c = contract_ctx(None);
    let out = h.dispatch("create_island", json!({"ir_json": raw}), &c);
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("INVALID_IR"));
    let payload: Value = serde_json::from_str(&out.payload_json).unwrap();
    let msg = payload["error"].as_str().unwrap_or("");
    assert!(
        msg.contains("meta.island_id is required"),
        "error must be actionable, got: {msg}"
    );
    assert!(h.state.pending.is_empty());
    assert!(h.storage.get_head_revision("travel_wishlist").is_err());
}

// ---------------------------------------------------------------------------
// 6. Icon / accent canonicalization policy
// ---------------------------------------------------------------------------

#[test]
fn icons_and_accents_follow_whitelist_policy() {
    let doc = |icon: Value, accent: Value| -> Value {
        let mut meta = json!({"island_id": "icon_demo", "name": "图标"});
        if !icon.is_null() {
            meta["icon"] = icon;
        }
        if !accent.is_null() {
            meta["accent"] = accent;
        }
        json!({
            "meta": meta,
            "schema": {"entities": {"t": {"fields": {}}}},
            "views": {"home": {"type": "list", "entity": "t"}}
        })
    };

    // Emoji / semantic aliases -> whitelisted semantic tokens.
    assert_eq!(
        normalize(&doc(json!("🧳"), Value::Null))["meta"]["icon"],
        "airplane"
    );
    assert_eq!(
        normalize(&doc(json!("flight"), Value::Null))["meta"]["icon"],
        "airplane"
    );
    assert_eq!(
        normalize(&doc(json!("📚"), Value::Null))["meta"]["icon"],
        "book.fill"
    );
    assert_eq!(
        normalize(&doc(json!("map"), Value::Null))["meta"]["icon"],
        "map"
    );
    assert_eq!(
        normalize(&doc(json!("airplane"), Value::Null))["meta"]["icon"],
        "airplane"
    );

    // Explicit but unrecognizable / empty -> deterministic island fallback.
    assert_eq!(
        normalize(&doc(json!("totally-made-up-icon-xyz"), Value::Null))["meta"]["icon"],
        "island"
    );
    assert_eq!(
        normalize(&doc(json!(""), Value::Null))["meta"]["icon"],
        "island"
    );

    // Absent icon keeps the long-standing generic whitelisted default.
    assert_eq!(
        normalize(&doc(Value::Null, Value::Null))["meta"]["icon"],
        "sparkles"
    );

    // Accent: hex nearest-token reconciliation + missing -> safe blue.
    assert_eq!(
        normalize(&doc(Value::Null, json!("#0EA5E9")))["meta"]["accent"],
        "cyan"
    );
    assert_eq!(
        normalize(&doc(Value::Null, json!("#3B82F6")))["meta"]["accent"],
        "blue"
    );
    assert_eq!(
        normalize(&doc(Value::Null, json!("indigo")))["meta"]["accent"],
        "indigo"
    );
    assert_eq!(
        normalize(&doc(Value::Null, Value::Null))["meta"]["accent"],
        "blue"
    );
}

#[test]
fn typed_repair_does_not_invent_icon_alias_for_unknown_token() {
    // The island fallback lives in the JSON Item109 pass; the typed repair
    // only applies known aliases and must leave an unknown token untouched.
    let mut norm = normalize(&hxej_envelope());
    norm["meta"]["icon"] = json!("totally-made-up-icon-xyz");
    let mut ir: IslandIr = serde_json::from_value(norm).expect("parse");
    let before = ir.meta.icon.clone();
    auto_repair_candidate_ir(None, &mut ir);
    assert_eq!(ir.meta.icon, before);
}

// ---------------------------------------------------------------------------
// 7. View / node lowering shorthands
// ---------------------------------------------------------------------------

#[test]
fn list_data_object_and_template_shorthands_lower_canonically() {
    let raw = json!({
        "meta": {"island_id": "view_demo", "name": "视图"},
        "schema": {"entities": {"task": {"fields": {"name": {"type": "text"}}}}},
        "actions": {"add_task": {"steps": [
            {"op": "insert_record", "entity": "task",
             "data": {"name": "{{form.name}}"}}]}},
        "views": {
            "home": {"type": "list",
                "data": {"entity": "task", "fields": ["name"]},
                "item_template": "{{name}}",
                "row_actions": ["add_task"],
                "empty_state": {"type": "text", "content": "暂无任务"}},
            "card": {"type": "card", "label": "任务概览",
                // Page-scope metric value cannot bind a row field; a literal
                // keeps the card legal while its nested template is exercised.
                "value": "0",
                "item_template": {"type": "text", "props": {"text": "{{name}}"}}}
        }
    });
    let norm = normalize(&raw);

    // data:{entity,fields} -> canonical query reference + synthesized query.
    assert_eq!(
        norm["queries"]["task_list"]["entity"].as_str(),
        Some("task")
    );
    assert_eq!(
        norm["views"]["home"]["data"].as_str(),
        Some("queries.task_list")
    );

    // Prose/mustache string template -> record_row object.
    let tpl = &norm["views"]["home"]["item_template"];
    assert_eq!(tpl["type"].as_str(), Some("record_row"));
    assert_eq!(tpl["title"].as_str(), Some("{{name}}"));

    // Insert-only row action must not fabricate an on_tap binding.
    assert!(
        tpl.get("on_tap").is_none(),
        "insert-only row_actions must not wire on_tap: {tpl}"
    );

    // text empty_state content is retained and mirrored into a structural title.
    let empty = &norm["views"]["home"]["empty_state"];
    assert_eq!(empty["content"].as_str(), Some("暂无任务"));
    assert_eq!(empty["title"].as_str(), Some("暂无任务"));
    assert_eq!(empty["type"].as_str(), Some("empty_state"));

    // Object text template gains content from props.text but keeps props/type.
    let card_tpl = &norm["views"]["card"]["item_template"];
    assert_eq!(card_tpl["type"].as_str(), Some("text"));
    assert_eq!(card_tpl["content"].as_str(), Some("{{name}}"));
    assert_eq!(card_tpl["props"]["text"].as_str(), Some("{{name}}"));

    let (_, _, report) = pipeline(&raw);
    assert!(
        report.is_valid(),
        "view shorthands must validate: {:?}",
        err_codes(&report)
    );
}

#[test]
fn bare_identifier_template_ref_is_preserved_for_resolver() {
    let raw = json!({
        "meta": {"island_id": "bare_demo", "name": "裸引用"},
        "schema": {"entities": {"t": {"fields": {"name": {"type": "text"}}}}},
        "views": {"home": {"type": "list", "entity": "t",
            "item_template": "row_card"}},
        "components": {"row_card": {"type": "record_row", "title": "{{name}}"}}
    });
    let norm = normalize(&raw);
    // Bare identifier refs are sibling-child references resolved later; the
    // early prose-template lowering must not touch them.
    assert_eq!(
        norm["views"]["home"]["item_template"].as_str(),
        Some("row_card")
    );
    assert_eq!(
        norm["components"]["row_card"]["type"].as_str(),
        Some("record_row")
    );
}

// ---------------------------------------------------------------------------
// 8. Permanent boundaries stay loud and recoverable
// ---------------------------------------------------------------------------

#[test]
fn empty_views_still_fails_gate1_and_missing_views_fails_parse() {
    // views:{} -> Gate1 missing_home_view (normalization must not invent home).
    let empty = json!({
        "meta": {"island_id": "empty_v", "name": "空视图", "icon": "sparkles", "accent": "blue"},
        "schema": {"entities": {}},
        "views": {}
    });
    let (_, _, report) = pipeline(&empty);
    assert!(!report.is_valid());
    assert!(
        report.errors.iter().any(|e| e.code == "missing_home_view"),
        "expected missing_home_view, got {:?}",
        err_codes(&report)
    );

    // Views key absent entirely -> typed parse error naming `views`.
    let no_views = json!({
        "ir_version": "1.0",
        "kind": "create_island",
        "meta": {"island_id": "no_v", "name": "无视图"},
        "schema": {"entities": {}}
    });
    let norm = normalize(&no_views);
    let parsed: Result<IslandIr, _> = serde_json::from_value(norm);
    let err = parsed.expect_err("missing views must fail typed parse");
    assert!(err.to_string().contains("views"), "error: {err}");

    // Literal `None` / invalid JSON is a normalization diagnostic, not a panic.
    let bad = normalize_output("None", &NormalizeContext::new(None))
        .expect_err("literal None must be a normalization error");
    assert_eq!(bad.code, "llm_output_parse_error");
    assert_eq!(bad.gate, 1);
}

// ---------------------------------------------------------------------------
// 9. Idempotency of the shared pipeline on both flagship shapes
// ---------------------------------------------------------------------------

#[test]
fn flagship_normalization_is_idempotent() {
    for raw in [hxej_envelope(), hyqk_flat_dialect()] {
        let first = normalize_logged(&raw);
        let second = normalize_logged(&first.value);
        assert_eq!(
            first.value, second.value,
            "re-normalizing canonical output must be a fixed point"
        );
    }
}

// ---------------------------------------------------------------------------
// 10. Shared repair budget is bounded at 128
// ---------------------------------------------------------------------------

#[test]
fn repair_budget_is_capped_at_max_round() {
    assert_eq!(MAX_REPAIRS_PER_ROUND, 128);

    // 140 nodes missing ids would each audit a fill; the JSON pass caps at 128.
    let children: Vec<Value> = (0..140)
        .map(|i| json!({"type": "text", "content": format!("x{i}")}))
        .collect();
    let raw = json!({
        "kind": "create_island", "ir_version": "0.5",
        "meta": {"island_id": "cap_demo", "name": "cap", "icon": "drop.fill", "accent": "cyan"},
        "schema": {"entities": {}}, "state": {}, "queries": {},
        "views": {"home": {"id": "home", "type": "page", "title": "H", "children": children}},
        "actions": {}
    });
    let out = normalize_logged(&raw);
    assert!(out.repairs.len() <= MAX_REPAIRS_PER_ROUND);

    // Typed layer honors an explicit smaller budget.
    let mut norm = normalize(&hxej_envelope());
    norm["meta"]["icon"] = json!("trash-can");
    let mut ir: IslandIr = serde_json::from_value(norm).unwrap();
    let repairs = auto_repair_candidate_ir_with_budget(None, &mut ir, 3);
    assert!(repairs.len() <= 3);
}

// ---------------------------------------------------------------------------
// 11. Isolated temp-SQLite tool-chain: create_island -> dry_run_preview
// ---------------------------------------------------------------------------

struct TempDb {
    path: PathBuf,
}

impl TempDb {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "holm_item109_contract_{tag}_{pid}_{n}.sqlite",
            pid = std::process::id()
        ));
        for ext in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{ext}", path.display()));
        }
        Self { path }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        for ext in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{ext}", self.path.display()));
        }
    }
}

struct ContractHarness {
    storage: HolmStorage,
    state: AgentToolState,
    _db: TempDb,
}

impl ContractHarness {
    fn new(tag: &str) -> Self {
        let db = TempDb::new(tag);
        let storage = HolmStorage::open(&db.path).expect("open isolated SQLite");
        Self {
            storage,
            state: AgentToolState::new(),
            _db: db,
        }
    }

    fn dispatch(&mut self, tool: &str, args: Value, ctx: &AgentToolContext) -> AgentToolOutput {
        let args_json = serde_json::to_string(&args).unwrap();
        dispatch_agent_tool(&self.storage, &mut self.state, ctx, tool, &args_json)
    }
}

fn contract_ctx(island: Option<&str>) -> AgentToolContext {
    AgentToolContext {
        active_island_id: island.map(str::to_string),
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
        locale: "zh-Hans".to_string(),
        ..AgentToolContext::default()
    }
}

#[test]
fn temp_sqlite_create_then_dry_run_chain_for_both_real_shapes() {
    for (tag, raw, island_id) in [
        ("hxej", hxej_envelope(), "travel_wishlist"),
        ("hyqk", hyqk_flat_dialect(), "reading_notes"),
    ] {
        let mut h = ContractHarness::new(tag);
        let c = contract_ctx(None);

        // create_island accepts the raw dialect object through the shared
        // pipeline and parks a SandboxPreview (no head revision / rows).
        let created = h.dispatch(
            "create_island",
            json!({"summary": "contract", "ir_json": raw}),
            &c,
        );
        assert!(
            created.ok,
            "{tag} create must succeed: {}",
            created.payload_json
        );
        assert_eq!(created.error_code, None);
        let cp: Value = serde_json::from_str(&created.payload_json).unwrap();
        assert_eq!(cp["island_id"].as_str(), Some(island_id));
        assert!(cp["preview_id"]
            .as_str()
            .is_some_and(|s| s.starts_with("prev_")));
        assert_eq!(h.state.pending.len(), 1);
        assert!(
            h.storage.get_head_revision(island_id).is_err(),
            "create_island must not commit a head revision"
        );

        // dry_run_preview with the candidate on the fresh isolated DB renders
        // both views with zero rows and no unresolved bindings/warnings.
        let dry = h.dispatch(
            "dry_run_preview",
            json!({"island_id": island_id, "candidate_ir_json": raw}),
            &c,
        );
        assert!(
            dry.ok,
            "{tag} dry_run dispatch failed: {}",
            dry.payload_json
        );
        let report: Value = serde_json::from_str(&dry.payload_json).unwrap();
        assert_eq!(
            report["passed"].as_bool(),
            Some(true),
            "{tag} report: {report}"
        );
        assert_eq!(
            report["unresolved_bindings"]
                .as_array()
                .map(Vec::len)
                .unwrap_or(0),
            0,
            "{tag} unresolved bindings: {}",
            report["unresolved_bindings"]
        );
        assert_eq!(
            report["empty_data_warnings"]
                .as_array()
                .map(Vec::len)
                .unwrap_or(0),
            0,
            "{tag} empty warnings on fresh island: {}",
            report["empty_data_warnings"]
        );

        // Direct engine call through the runtime entry point as a second seam.
        let normalized = normalize(&raw);
        let ir: IslandIr = serde_json::from_value(normalized).unwrap();
        let report = run_dry_run_preview(&h.storage, island_id, &ir, NOW_MS, TZ_OFFSET_SECS)
            .expect("runtime dry run");
        assert!(report.passed, "{tag} runtime report failed");
    }
}

// ---------------------------------------------------------------------------
// 12. Guide slice carries canonical examples and forbidden shorthand
// ---------------------------------------------------------------------------

#[test]
fn guide_slices_document_item109_contract() {
    for topic in ["actions", "views", "nodes", "form", "create_island"] {
        let slice = get_ir_guide_slice(topic);
        assert!(!slice.trim().is_empty(), "guide slice {topic} must exist");
        let tokens = estimate_tokens(slice);
        assert!(tokens <= 600, "slice {topic} is {tokens} tokens (>600)");
        assert!(
            !slice.contains("Island IR sections:"),
            "guide slice {topic} must not fall back to the default"
        );
    }
    let actions = get_ir_guide_slice("actions");
    assert!(
        actions.contains("steps"),
        "actions guide must show steps wrapping"
    );
    assert!(
        actions.contains("args.id"),
        "actions guide must show args.id"
    );
    let create = get_ir_guide_slice("create_island");
    assert!(
        create.contains("island_id"),
        "create_island guide must show island_id"
    );
}

// ---------------------------------------------------------------------------
// 13. Item109 P1-2: create parks the post-L1 / Gate-validated IR
// ---------------------------------------------------------------------------

/// Form + insert action emitting BARE `{{title}}` / `{{note}}` field refs,
/// the exact checker reproduction. L1 must qualify them to `form.title` /
/// `form.note` because `create_task` is the form's `submit_action`.
fn p12_bare_form_refs() -> Value {
    json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "p12_task",
            "name": "任务登记",
            "icon": "checklist",
            "accent": "blue"
        },
        "schema": {"entities": {"task": {"fields": {
            "title": {"field_type": "text", "required": true},
            "note": {"field_type": "text", "required": false}
        }}}},
        "actions": {"create_task": {
            "name": "创建任务",
            "steps": [{"op": "insert_record", "entity": "task", "data": {
                "title": "{{title}}",
                "note": "{{note}}"
            }}]
        }},
        "views": {
            "task_form": {"id": "task_form", "type": "form", "entity": "task",
                "submit_action": "create_task", "fields": ["title", "note"]},
            "task_list": {"id": "task_list", "type": "list", "entity": "task",
                "fields": ["title", "note"],
                "empty_state": {"id": "task_empty", "type": "empty_state",
                    "title": "暂无任务", "description": "在表单里登记第一条任务。"}}
        }
    })
}

fn parked_sandbox_json(state: &AgentToolState) -> String {
    state
        .pending
        .values()
        .find_map(|item| match item {
            AgentPendingItem::SandboxPreview {
                candidate_ir_json, ..
            } => Some(candidate_ir_json.clone()),
            _ => None,
        })
        .expect("create_island must park exactly one SandboxPreview")
}

#[test]
fn p12_create_parks_post_l1_ir_that_gate_validates() {
    let mut h = ContractHarness::new("p12_park");
    let ctx = contract_ctx(None);

    let created = h.dispatch(
        "create_island",
        json!({"summary": "P1-2 裸字段引用", "ir_json": p12_bare_form_refs()}),
        &ctx,
    );
    assert!(created.ok, "create failed: {}", created.payload_json);
    assert_eq!(created.error_code, None);

    // The parked document must be the post-L1 object: bare field idents are
    // qualified to the linked form scope.
    let parked = parked_sandbox_json(&h.state);
    let parked_value: Value = serde_json::from_str(&parked).expect("parked JSON parses");
    let step_data = &parked_value["actions"]["create_task"]["steps"][0]["data"];
    assert_eq!(
        step_data["title"].as_str(),
        Some("form.title"),
        "bare title ref must be qualified to form.title in parked L1 IR: {parked}"
    );
    assert_eq!(
        step_data["note"].as_str(),
        Some("form.note"),
        "bare note ref must be qualified to form.note in parked L1 IR: {parked}"
    );

    // The parked document itself must pass Gate. Before P1-2 the L0 JSON was
    // parked while Gate ran on the L1 object, so this assertion is the
    // regression lock: Gate(parked) must be valid and equal to what confirm
    // will persist.
    let parked_ir: IslandIr = serde_json::from_str(&parked).expect("parked IR parses");
    let report = validate_candidate(None, &parked_ir, Some(&h.storage), NOW_MS, TZ_OFFSET_SECS);
    assert!(
        report.is_valid(),
        "parked IR must pass Gate, got {:?}",
        err_codes(&report)
    );
}

// ---------------------------------------------------------------------------
// 14. Item109 P1-3: dry_run candidate / ops / head all run L1 + Gate
// ---------------------------------------------------------------------------

/// Gate-legal page IR with a data display (list) and an input/action entry
/// (toolbar button) so Gates 1 and 4 pass on a raw seeded head (which bypasses
/// L0 icon/UX synthesis). `broken_text=true` makes the `ok_text` node reference
/// an undefined query that Gate 2 rejects as `unknown_query_ref`.
fn p13_page_ir(island_id: &str, broken_text: bool) -> Value {
    let text_content = if broken_text {
        "{{queries.missing.val}}"
    } else {
        "预览分支基线文本"
    };
    json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": island_id,
            "name": "预览分支",
            "icon": "checkmark.circle.fill",
            "accent": "blue"
        },
        "theme": {"style": "native", "accent": "blue"},
        "schema": {"entities": {"task": {"fields": {
            "title": {"field_type": "text", "required": true}
        }}}},
        "state": {},
        "queries": {"task_list": {"entity": "task", "aggregate": {}, "compute": {}}},
        "actions": {"noop_tip": {"steps": [{"op": "toast", "message": "已就绪"}]}},
        "views": {"home": {
            "id": "home",
            "type": "page",
            "title": "主页",
            "toolbar": [{"id": "btn_ok", "type": "icon_button",
                "icon": "plus.circle.fill", "label": "新增",
                "action": {"action": "noop_tip"}}],
            "children": [
                {"id": "task_list_node", "type": "list", "data": "queries.task_list",
                    "item_template": {"id": "row_task", "type": "record_row",
                        "title": "{{item.title}}"},
                    "empty_state": {"id": "empty_task", "type": "empty_state",
                        "title": "暂无任务"}},
                {"id": "ok_text", "type": "text", "content": text_content}
            ]
        }}
    })
}

fn assert_hard_gate_error(out: &AgentToolOutput, expected_code: &str) {
    assert!(
        !out.ok,
        "expected hard Gate failure, got ok payload: {}",
        out.payload_json
    );
    assert_eq!(out.error_code.as_deref(), Some("VALIDATION_FAILED"));
    let envelope: Value = serde_json::from_str(&out.payload_json).expect("error envelope");
    let errors: Value = serde_json::from_str(envelope["error"].as_str().expect("error string"))
        .expect("gate errors");
    let arr = errors.as_array().expect("gate errors array");
    assert!(
        arr.iter()
            .any(|e| e["code"].as_str() == Some(expected_code)),
        "expected gate code {expected_code}, got {errors}"
    );
}

#[test]
fn p13_candidate_branch_runs_gate_and_rejects_static_invalid() {
    let mut h = ContractHarness::new("p13_cand");
    let ctx = contract_ctx(None);

    let bad = h.dispatch(
        "dry_run_preview",
        json!({"island_id": "p13_candidate",
            "candidate_ir_json": p13_page_ir("p13_candidate", true)}),
        &ctx,
    );
    assert_hard_gate_error(&bad, "unknown_query_ref");

    let good = h.dispatch(
        "dry_run_preview",
        json!({"island_id": "p13_candidate",
            "candidate_ir_json": p13_page_ir("p13_candidate", false)}),
        &ctx,
    );
    assert!(
        good.ok,
        "valid candidate must preview: {}",
        good.payload_json
    );
    let report: Value = serde_json::from_str(&good.payload_json).unwrap();
    assert_eq!(report["passed"].as_bool(), Some(true), "report {report}");
}

#[test]
fn p13_ops_branch_runs_l1_and_gate() {
    let mut h = ContractHarness::new("p13_ops");
    let ctx = contract_ctx(None);
    h.storage
        .create_island(
            "p13_ops",
            "预览分支",
            &serde_json::to_string(&p13_page_ir("p13_ops", false)).unwrap(),
            "seed head",
            NOW_MS,
        )
        .expect("seed head island");

    // A valid ops update flows through normalize -> apply -> L1 repair -> Gate
    // and renders a green report.
    let good = h.dispatch(
        "dry_run_preview",
        json!({"island_id": "p13_ops", "ops": [
            {"op": "ui.update_node", "view_id": "home", "node_id": "ok_text",
             "props_patch": {"content": "ops 更新后的文本"}}
        ]}),
        &ctx,
    );
    assert!(good.ok, "valid ops must preview: {}", good.payload_json);
    let report: Value = serde_json::from_str(&good.payload_json).unwrap();
    assert_eq!(report["passed"].as_bool(), Some(true), "report {report}");

    // The same ops branch must Gate the result: rewriting the text to reference
    // an undefined query is a static Gate 2 error, not a green preview.
    let bad = h.dispatch(
        "dry_run_preview",
        json!({"island_id": "p13_ops", "ops": [
            {"op": "ui.update_node", "view_id": "home", "node_id": "ok_text",
             "props_patch": {"content": "{{queries.missing.val}}"}}
        ]}),
        &ctx,
    );
    assert_hard_gate_error(&bad, "unknown_query_ref");
}

#[test]
fn p13_head_branch_runs_l1_and_gate_without_committing() {
    // A Gate-invalid head can exist because storage.create_island bypasses
    // Gate; dry_run head-only must now reject it through L1 + Gate.
    let mut bad = ContractHarness::new("p13_head_bad");
    bad.storage
        .create_island(
            "p13_head_bad",
            "坏头",
            &serde_json::to_string(&p13_page_ir("p13_head_bad", true)).unwrap(),
            "seed bad head",
            NOW_MS,
        )
        .expect("seed bad head");
    let ctx = contract_ctx(None);
    let rejected = bad.dispatch(
        "dry_run_preview",
        json!({"island_id": "p13_head_bad"}),
        &ctx,
    );
    assert_hard_gate_error(&rejected, "unknown_query_ref");

    // A valid head previews green and dry_run never adds a revision.
    let mut good = ContractHarness::new("p13_head_ok");
    good.storage
        .create_island(
            "p13_head_ok",
            "好头",
            &serde_json::to_string(&p13_page_ir("p13_head_ok", false)).unwrap(),
            "seed good head",
            NOW_MS,
        )
        .expect("seed good head");
    let before = good.storage.list_revisions("p13_head_ok").unwrap().len();
    let out = good.dispatch("dry_run_preview", json!({"island_id": "p13_head_ok"}), &ctx);
    assert!(out.ok, "valid head must preview: {}", out.payload_json);
    let report: Value = serde_json::from_str(&out.payload_json).unwrap();
    assert_eq!(report["passed"].as_bool(), Some(true), "report {report}");
    let after = good.storage.list_revisions("p13_head_ok").unwrap().len();
    assert_eq!(before, after, "dry_run must not create a head revision");
}

// ---------------------------------------------------------------------------
// 15. Item109 P1-1 live-model hardening regressions
//
// Each shape below is a faithful reduction of a real round-trip captured from
// the genuine default-model run against the local OpenAI-compatible gateway. They lock
// the bounded repairs that made those outputs converge through L0 -> L1 ->
// Gate without weakening any Gate.
// ---------------------------------------------------------------------------

#[test]
fn p15_bare_theme_string_lifts_to_warm_clay() {
    for raw_style in [
        "warm",
        "warm_tone",
        "warmtone",
        "cozy",
        "温暖",
        "暖",
        "暖色",
        "暖调",
    ] {
        let raw = json!({
            "meta": {"island_id": "theme_lift", "name": "主题"},
            "theme": raw_style,
            "schema": {"entities": {"x": {"fields": {"a": {"type": "text"}}}}},
            "views": {"home": {"type": "page", "title": "主页", "children": []}}
        });
        let norm = normalize(&raw);
        assert_eq!(
            norm["theme"]["style"].as_str(),
            Some("warm_clay"),
            "bare theme string {raw_style:?} must lift to warm_clay: {norm}"
        );
    }
    // Object shorthands (English clay family) normalize to the same canonical.
    let obj = normalize(&json!({
        "meta": {"island_id": "theme_obj", "name": "主题"},
        "theme": {"style": "terracotta"}
    }));
    assert_eq!(obj["theme"]["style"].as_str(), Some("warm_clay"));
}

#[test]
fn p15_field_select_relation_picker_aliases_to_field_input() {
    let raw = json!({
        "meta": {"island_id": "fs_alias", "name": "选择客户"},
        "views": {"new_followup": {"type": "form", "title": "新建跟进", "children": [
            {"type": "field_select", "field": "customer_id", "label": "选择客户",
             "options_from": "queries.customer_list",
             "option_value": "{{item._id}}", "option_label": "{{item.name}}"}
        ]}}
    });
    let norm = normalize(&raw);
    // A sole view is canonicalized onto the `home` key; locate the field by
    // its stable `field` identity instead of the authored view key.
    let mut child = None;
    if let Some(views) = norm["views"].as_object() {
        for view in views.values() {
            if let Some(children) = view.get("children").and_then(Value::as_array) {
                if let Some(found) = children
                    .iter()
                    .find(|c| c.get("field").and_then(Value::as_str) == Some("customer_id"))
                {
                    child = Some(found);
                }
            }
        }
    }
    let child = child.expect("field_select child survives normalization");
    assert_eq!(child["type"].as_str(), Some("field_input"));
    assert_eq!(child["field"].as_str(), Some("customer_id"));
}

#[test]
fn p15_page_title_fills_from_meta_name_when_node_title_blank() {
    let raw = json!({
        "meta": {"island_id": "title_from_meta", "name": "月度开销"},
        "views": {"home": {"type": "page", "children": []}}
    });
    let norm = normalize(&raw);
    assert_eq!(
        norm["views"]["home"]["title"].as_str(),
        Some("月度开销"),
        "meta.name is real model copy and must propagate to the page title: {norm}"
    );

    // A node-local heading wins over the meta hint.
    let headed = normalize(&json!({
        "meta": {"island_id": "title_from_heading", "name": "元名称"},
        "views": {"home": {"type": "page", "heading": "本地标题", "children": []}}
    }));
    assert_eq!(headed["views"]["home"]["title"].as_str(), Some("本地标题"));
}

fn collect_empty_state_ids(node: &Value, out: &mut Vec<String>) {
    if let Some(obj) = node.as_object() {
        if obj.get("type").and_then(Value::as_str) == Some("empty_state") {
            if let Some(id) = obj.get("id").and_then(Value::as_str) {
                out.push(id.to_string());
            }
        }
        // A list's empty_state is a sibling object, and layout_frame/tabs carry
        // children/panes arrays. Walk every value generically.
        for v in obj.values() {
            collect_empty_state_ids(v, out);
        }
    } else if let Some(arr) = node.as_array() {
        for v in arr {
            collect_empty_state_ids(v, out);
        }
    }
}

fn p15_dual_idless_lists() -> Value {
    json!({
        "ir_version": "1.0",
        "meta": {"island_id": "p15_dup_empty", "name": "重复空状态", "icon": "person.2.fill"},
        "schema": {"entities": {"item": {"fields": {"name": {"type": "text"}}}}},
        "queries": {"item_a": {"entity": "item", "limit": 20},
                    "item_b": {"entity": "item", "limit": 20}},
        "actions": {"noop": {"steps": [{"op": "toast", "message": "ok"}]}},
        "views": {"home": {"type": "tabs", "children": [
            {"type": "list", "data": "queries.item_a",
             "item_template": {"type": "record_row", "title": "{{name}}"},
             "empty_state": {"type": "empty_state", "title": "暂无甲"}},
            {"type": "list", "data": "queries.item_b",
             "item_template": {"type": "record_row", "title": "{{name}}"},
             "empty_state": {"type": "empty_state", "title": "暂无乙"}}
        ]}}
    })
}

#[test]
fn p15_dual_idless_lists_under_tabs_have_unique_empty_ids_and_pass_gate() {
    let raw = p15_dual_idless_lists();
    let (norm, ir, report) = pipeline(&raw);
    assert!(
        report.is_valid(),
        "two id-less lists under tabs must converge to a valid IR: {:?}",
        err_codes(&report)
    );

    let mut ids = Vec::new();
    collect_empty_state_ids(&norm["views"], &mut ids);
    assert_eq!(ids.len(), 2, "expected two empty_state nodes, got {ids:?}");
    let unique: std::collections::BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    assert_eq!(
        unique.len(),
        2,
        "empty_state ids must be globally unique: {ids:?}"
    );

    // The exact regression lock through dispatch: create runs L1+Gate and
    // parks the Gate-valid post-L1 document.
    let mut h = ContractHarness::new("p15_dup");
    let out = h.dispatch(
        "create_island",
        json!({"summary": "dual empty ids", "ir_json": raw}),
        &contract_ctx(None),
    );
    assert!(out.ok, "create must succeed: {}", out.payload_json);
    let parked = parked_sandbox_json(&h.state);
    let parked_ir: IslandIr = serde_json::from_str(&parked).expect("parked IR parses");
    let parked_report =
        validate_candidate(None, &parked_ir, Some(&h.storage), NOW_MS, TZ_OFFSET_SECS);
    assert!(
        parked_report.is_valid(),
        "parked post-L1 IR must pass Gate: {:?}",
        err_codes(&parked_report)
    );
    // The typed L1 product is the same object that was parked.
    assert_eq!(
        serde_json::to_value(&parked_ir).unwrap(),
        serde_json::to_value(&ir).unwrap(),
        "parked IR must equal the L1 product Gate validated"
    );
}

#[test]
fn p15_explicit_list_id_keeps_semantic_empty_state_id() {
    let raw = json!({
        "meta": {"island_id": "semantic_empty", "name": "语义 id"},
        "schema": {"entities": {"item": {"fields": {"name": {"type": "text"}}}}},
        "queries": {"q1": {"entity": "item"}},
        "actions": {"add_item": {"steps": [
            {"op": "insert_record", "entity": "item", "data": {"name": "form.name"}}]}},
        "views": {"home": {"type": "list", "id": "books", "data": "queries.q1",
            "item_template": {"type": "record_row", "title": "{{name}}"},
            "empty_state": {"title": "还没有书"}}}
    });
    let norm = normalize(&raw);
    assert_eq!(
        norm["views"]["home"]["empty_state"]["id"].as_str(),
        Some("books_empty"),
        "an explicit list id keeps the stable semantic child id: {norm}"
    );
}

#[test]
fn p15_normalize_failure_is_clean_bounded_json_without_rust_debug() {
    let mut h = ContractHarness::new("p15_leak");
    let ctx = contract_ctx(None);
    let out = h.dispatch(
        "create_island",
        json!({"summary": "bad json", "ir_json": "{not valid json,,,"}),
        &ctx,
    );
    assert!(!out.ok);
    assert_eq!(out.error_code.as_deref(), Some("INVALID_IR"));
    assert!(
        !out.payload_json.contains("DiagnosticError {"),
        "normalize error must be serialized bounded JSON, not Rust Debug: {}",
        out.payload_json
    );
    let envelope: Value = serde_json::from_str(&out.payload_json).expect("error envelope");
    let detail = envelope["error"].as_str().unwrap_or("");
    assert!(
        detail.trim_start().starts_with('{'),
        "error detail must be a JSON diagnostic object: {detail}"
    );
    assert!(!detail.contains("DiagnosticError {"));
}

// ---------------------------------------------------------------------------
// 16. P1-1 genuine-model dialect gaps (synthetic reductions of live payloads)
// ---------------------------------------------------------------------------

#[test]
fn p16_array_entities_id_keyed_maps_and_relation_vocab_lower() {
    let raw = json!({
        "meta": {"island_id": "p16_rel", "name": "客户跟进"},
        "entities": [
            {"id": "customer", "name": "客户", "fields": [
                {"id": "name", "label": "名称", "type": "text"},
                {"id": "level", "label": "等级", "type": "text"}
            ]},
            {"id": "followup", "name": "跟进", "fields": [
                {"id": "customer_id", "label": "客户", "type": "reference", "ref": "customer"},
                {"id": "note", "label": "备注", "type": "text"}
            ]}
        ],
        "state": {"draft_note": null, "count": 0},
        "actions": [
            {"id": "add_followup", "type": "insert_record", "entity": "followup",
             "data": {"customer_id": "{{form.customer_id}}", "note": "{{form.note}}"}}
        ],
        "views": {"home": {"type": "page", "title": "客户跟进", "children": [
            {"id": "followup_form", "type": "form", "entity": "followup",
             "submit_action": "add_followup", "fields": ["customer_id", "note"]},
            {"id": "followup_list", "type": "list", "entity": "followup",
             "fields": ["customer_id", "note"], "empty_state": {"title": "暂无跟进"}}
        ]}}
    });

    let logged = normalize_logged(&raw);
    let n = &logged.value;

    // Root entity array -> canonical id-keyed schema map; each field array is
    // lowered to an id-keyed field map.
    let entities = &n["schema"]["entities"];
    assert_eq!(entities["customer"]["label"].as_str(), Some("客户"));
    assert_eq!(
        entities["customer"]["fields"]["name"]["field_type"].as_str(),
        Some("text")
    );
    // Relation vocabulary (`reference` + `ref`) is a text foreign-key carrier
    // today: the type must be legal while the relation target is preserved.
    let customer_id_field = &entities["followup"]["fields"]["customer_id"];
    assert_eq!(customer_id_field["field_type"].as_str(), Some("text"));
    assert_eq!(customer_id_field["ref"].as_str(), Some("customer"));

    // Bare scalar/null state defaults lower to typed state specs.
    assert_eq!(
        n["state"]["draft_note"]["field_type"].as_str(),
        Some("text")
    );
    assert_eq!(n["state"]["draft_note"]["default"].as_str(), Some(""));
    assert_eq!(n["state"]["count"]["field_type"].as_str(), Some("number"));
    assert_eq!(n["state"]["count"]["default"].as_u64(), Some(0));

    // A type-tagged bare action is wrapped into the canonical `steps` array.
    let step = &n["actions"]["add_followup"]["steps"][0];
    assert_eq!(step["op"].as_str(), Some("insert_record"));
    assert_eq!(step["entity"].as_str(), Some("followup"));
    assert_eq!(
        step["data"]["customer_id"].as_str(),
        Some("form.customer_id")
    );

    let codes: Vec<String> = logged.repairs.iter().map(|r| r.code.clone()).collect();
    assert!(
        codes.iter().any(|c| c.contains("entit")),
        "array entities must log an entity repair: {codes:?}"
    );

    // The whole lowered document is a valid IR and passes Gate 1..=3.
    let (_, ir, report) = pipeline(&raw);
    assert!(
        report.is_valid(),
        "p16 lowered document must pass Gate: {:?}",
        report.errors
    );
    assert_eq!(ir.meta.island_id, "p16_rel");
}

#[test]
fn p17_unknown_theme_style_falls_back_to_native() {
    let logged = normalize_logged(&json!({
        "meta": {"island_id": "p17_theme", "name": "主题"},
        "theme": {"style": "ultra_neon_xyz", "accent": "#123456"}
    }));
    assert_eq!(logged.value["theme"]["style"].as_str(), Some("native"));
    // A recognized style is untouched (no fallback edit).
    let warm = normalize(&json!({
        "meta": {"island_id": "p17_theme_ok", "name": "主题"},
        "theme": {"style": "warm"}
    }));
    assert_eq!(warm["theme"]["style"].as_str(), Some("warm_clay"));
}

// ---------------------------------------------------------------------------
// 18. P1-1 bounded parse errors + faithful query/metric/form dialect lowering
// ---------------------------------------------------------------------------

#[test]
fn p18_bounded_parse_error_hides_variant_enumeration_and_is_capped() {
    let mut h = ContractHarness::new("p18_leak");
    let ctx = contract_ctx(None);
    let bad = json!({
        "meta": {"island_id": "p18_leak", "name": "泄漏"},
        "schema": {"entities": {"x": {"fields": {"a": {"type": "text"}}}}},
        "views": {"home": {"type": "page", "title": "t",
            "children": [{"id": "bad_screen", "type": "screen"}]}}
    });

    let created = h.dispatch(
        "create_island",
        json!({"summary": "leak", "ir_json": bad}),
        &ctx,
    );
    assert!(!created.ok, "unknown variant must be rejected");
    assert_eq!(created.error_code.as_deref(), Some("INVALID_IR"));
    let envelope: Value = serde_json::from_str(&created.payload_json).unwrap();
    let detail = envelope["error"].as_str().unwrap_or("");
    assert!(
        detail.contains("unknown variant"),
        "bounded error must retain the precise head: {detail}"
    );
    assert!(
        detail.contains("`screen`"),
        "bounded error must name the bad tag: {detail}"
    );
    assert!(
        !detail.contains("expected one of"),
        "raw variant enumeration must be stripped: {detail}"
    );
    assert!(
        !detail.contains("`page`, `section`"),
        "full schema variant list leaked: {detail}"
    );
    assert!(
        detail.chars().count() <= 600,
        "bounded error must stay <=600 chars, got {}: {detail}",
        detail.chars().count()
    );

    // The candidate-only dry_run seam renders the same bounded diagnostic.
    let dry = h.dispatch("dry_run_preview", json!({"candidate_ir_json": bad}), &ctx);
    assert!(!dry.ok);
    assert_eq!(dry.error_code.as_deref(), Some("INVALID_IR"));
    let denv: Value = serde_json::from_str(&dry.payload_json).unwrap();
    let ddetail = denv["error"].as_str().unwrap_or("");
    assert!(
        !ddetail.contains("expected one of"),
        "dry_run leaked enum: {ddetail}"
    );
    assert!(
        ddetail.chars().count() <= 600,
        "dry_run error too long: {ddetail}"
    );
}

#[test]
fn p18_candidate_only_dry_run_without_island_id_previews() {
    let mut h = ContractHarness::new("p18_cand_only");
    let ctx = contract_ctx(None);
    // No island_id anywhere: the candidate carries its own meta.island_id.
    let out = h.dispatch(
        "dry_run_preview",
        json!({"candidate_ir_json": p13_page_ir("p18_cand_only", false)}),
        &ctx,
    );
    assert!(
        out.ok,
        "candidate-only preview must not require island_id: {}",
        out.payload_json
    );
    let report: Value = serde_json::from_str(&out.payload_json).unwrap();
    assert_eq!(report["passed"].as_bool(), Some(true), "report {report}");
}

#[test]
fn p18_structured_filter_map_lowers_to_holm_expr() {
    let logged = normalize_logged(&json!({
        "meta": {"island_id": "p18_filter", "name": "过滤"},
        "queries": {"monthly": {"entity": "expense", "type": "aggregate",
            "filter": {"spent_at": "this_month", "category": "food"}}}
    }));
    let filter = logged.value["queries"]["monthly"]["filter"]
        .as_str()
        .unwrap();
    // Predicates are emitted in canonical sorted-key order.
    assert_eq!(filter, "category == \"food\" && in_month(spent_at, 0)");
    let codes: Vec<String> = logged.repairs.iter().map(|r| r.code.clone()).collect();
    assert!(codes.contains(&"normalize_query_filter_map_to_expr".to_string()));

    let last_month = normalize(&json!({
        "meta": {"island_id": "p18_filter2", "name": "过滤"},
        "queries": {"q": {"entity": "e", "filter": {"d": "last_month"}}}
    }));
    assert_eq!(
        last_month["queries"]["q"]["filter"].as_str(),
        Some("in_month(d, -1)")
    );
}

#[test]
fn p18_metric_dialect_lowers_to_canonical_aggregate() {
    let logged = normalize_logged(&json!({
        "meta": {"island_id": "p18_metric", "name": "指标"},
        "queries": {"sum_amount": {"entity": "expense", "type": "aggregate",
            "metric": "sum", "field": "amount"}}
    }));
    let q = &logged.value["queries"]["sum_amount"];
    assert_eq!(q["aggregate"]["value"].as_str(), Some("sum(amount)"));
    let codes: Vec<String> = logged.repairs.iter().map(|r| r.code.clone()).collect();
    assert!(codes.contains(&"normalize_query_metric_dialect_to_aggregate".to_string()));

    let count = normalize(&json!({
        "meta": {"island_id": "p18_count", "name": "计数"},
        "queries": {"c": {"entity": "e", "metric": "count"}}
    }));
    assert_eq!(
        count["queries"]["c"]["aggregate"]["value"].as_str(),
        Some("count()")
    );
}

#[test]
fn p18_metric_grid_metrics_lower_to_canonical_cards() {
    let logged = normalize_logged(&json!({
        "meta": {"island_id": "p18_grid", "name": "网格"},
        "queries": {"month_summary": {"entity": "expense", "metric": "sum", "field": "amount"}},
        "views": {"home": {"type": "page", "title": "月度", "children": [
            {"id": "summary_grid", "type": "metric_grid", "metrics": [
                {"label": "本月总支出", "query": "month_summary", "format": "currency"}
            ]}
        ]}}
    }));
    let grid = logged.value["views"]["home"]["children"][0].clone();
    assert_eq!(grid["type"].as_str(), Some("metric_grid"));
    assert!(
        grid.get("metrics").is_none(),
        "compact metrics array must be removed"
    );
    let card = &grid["children"][0];
    assert_eq!(card["type"].as_str(), Some("metric_card"));
    assert_eq!(card["label"].as_str(), Some("本月总支出"));
    assert_eq!(
        card["value"].as_str(),
        Some("{{queries.month_summary.value}}")
    );
    // The full document parses and passes Gate with the binding resolved.
    let (_, _, report) = pipeline(&json!({
        "meta": {"island_id": "p18_grid", "name": "网格"},
        "schema": {"entities": {"expense": {"fields": {
            "amount": {"field_type": "number"},
            "spent_at": {"field_type": "timestamp"}
        }}}},
        "queries": {"month_summary": {"entity": "expense", "metric": "sum", "field": "amount",
            "filter": {"spent_at": "this_month"}}},
        "views": {"home": {"type": "page", "title": "月度", "children": [
            {"id": "summary_grid", "type": "metric_grid", "metrics": [
                {"label": "本月总支出", "query": "month_summary", "format": "currency"}
            ]}
        ]}}
    }));
    assert!(
        report.is_valid(),
        "metric grid pipeline must pass Gate: {:?}",
        report.errors
    );
}

#[test]
fn p18_form_mode_defaults_to_create_and_edit_with_record_id() {
    fn form_node(raw: Value) -> Value {
        let n = normalize(&raw);
        for view in n["views"].as_object().unwrap().values() {
            if let Some(form) = view["children"].as_array().and_then(|cs| {
                cs.iter()
                    .find(|c| c.get("type").and_then(Value::as_str) == Some("form"))
            }) {
                return form.clone();
            }
        }
        panic!("form node not found: {n}");
    }

    let create = form_node(json!({
        "meta": {"island_id": "p18_mode_c", "name": "m"},
        "schema": {"entities": {"t": {"fields": {"a": {"type": "text"}}}}},
        "views": {"home": {"type": "page", "children": [
            {"id": "form_c", "type": "form", "entity": "t", "fields": ["a"]}
        ]}}
    }));
    assert_eq!(create["mode"].as_str(), Some("create"));

    let edit = form_node(json!({
        "meta": {"island_id": "p18_mode_e", "name": "m"},
        "schema": {"entities": {"t": {"fields": {"a": {"type": "text"}}}}},
        "views": {"home": {"type": "page", "children": [
            {"id": "form_e", "type": "form", "entity": "t", "record_id": "rec_42", "fields": ["a"]}
        ]}}
    }));
    assert_eq!(edit["mode"].as_str(), Some("edit"));

    let logged = normalize_logged(&json!({
        "meta": {"island_id": "p18_mode_code", "name": "m"},
        "views": {"home": {"type": "page", "children": [
            {"id": "form_code", "type": "form", "entity": "t", "fields": ["a"]}
        ]}}
    }));
    assert!(
        logged
            .repairs
            .iter()
            .any(|r| r.code == "normalize_form_mode_default"),
        "default mode inference must log normalize_form_mode_default"
    );
}
