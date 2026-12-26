//! Item 99 (capture_pack P0) Stage 1 deterministic regression tests covering A1–A6.

use std::collections::{BTreeMap, HashMap};

use holm_agent_bridge::{
    build_smart_form_prompt_context, dispatch_agent_tool, estimate_tokens,
    extract_smart_form_offline, get_ir_guide_slice, validate_and_merge_smart_form_fill,
    AgentToolContext, AgentToolState, SmartFormFieldSource, SmartFormMode,
};
use holm_ffi::{
    FfiActionRequest, FfiFieldInputRole, FfiFieldInputStyle, FfiFlatNodeKind, FfiFormPresentation,
    FfiHolmValue, HolmEngine,
};
use holm_html::{export_island_html, HtmlExportMode, HtmlExportOptions, HtmlLocale};
use holm_ir::{
    FieldInputRole, FieldInputStyle, IslandIr, PromptStarterItem, ViewNode, ViewNodeKind,
};
use holm_runtime::quick_capture::{parse_quick_capture, validate_quick_capture_draft};
use holm_storage::HolmStorage;
use holm_validator::validate_candidate;
use serde_json::{json, Value};

const NOW_MS: i64 = 1_767_225_600_000;
const TZ_PLUS_8: i32 = 8 * 3600;

fn load_seed_json(name: &str) -> String {
    let path = format!("{}/../../seeds/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed reading {path}: {e}"))
}

fn load_seed_ir(name: &str) -> IslandIr {
    serde_json::from_str(&load_seed_json(name)).expect("parse seed IR")
}

// ---------------------------------------------------------------------------
// A1: IR schema orthogonality, serde defaults, allowed_patch_fields exclusion
// ---------------------------------------------------------------------------

#[test]
fn a1_ir_schema_roundtrip_and_protected_patch_fields() {
    let user_manual = load_seed_ir("user_manual.json");
    let order_spec = &user_manual.schema.entities["manual_chapter"].fields["order_idx"];
    assert!(order_spec.system);
    assert_eq!(order_spec.max, None);

    let serialized = serde_json::to_string(&user_manual).expect("serialize user_manual");
    let reparsed: IslandIr = serde_json::from_str(&serialized).expect("reparse user_manual");
    assert_eq!(user_manual, reparsed);

    // `custom_form` and `starter_prompts` MUST NOT appear in `allowed_patch_fields`.
    let chips_node = user_manual.views["home"]
        .find_node("um_inbox_chips")
        .expect("um_inbox_chips");
    let chips_patch_fields = chips_node.kind.allowed_patch_fields();
    assert!(chips_patch_fields.contains(&"custom_label"));
    assert!(!chips_patch_fields.contains(&"custom_form"));

    let empty_node = user_manual.views["home"]
        .find_node("um_empty_chapters")
        .expect("um_empty_chapters");
    let empty_patch_fields = empty_node.kind.allowed_patch_fields();
    assert!(!empty_patch_fields.contains(&"starter_prompts"));

    // Verify `all_child_nodes` traverses `ActionChips.custom_form`.
    let caffeine = load_seed_ir("caffeine_tracker.json");
    let quick_chips = caffeine.views["home"]
        .find_node("quick_chips")
        .expect("quick_chips");
    let child_ids: Vec<&str> = quick_chips
        .all_child_nodes()
        .into_iter()
        .map(|(_, c)| c.id.as_str())
        .collect();
    assert!(child_ids.contains(&"quick_custom_form"));
}

// ---------------------------------------------------------------------------
// A2: Validator Gates 1–4 rules & base_ir grandfathering
// ---------------------------------------------------------------------------

#[test]
fn a2_gate1_and_gate2_reject_invalid_capture_pack_configs() {
    // 1. Gate 1: system numeric sort field with max < 1000 is rejected.
    let mut bad_max = load_seed_ir("user_manual.json");
    bad_max
        .schema
        .entities
        .get_mut("manual_chapter")
        .unwrap()
        .fields
        .get_mut("order_idx")
        .unwrap()
        .max = Some(20.0);
    let r = validate_candidate(None, &bad_max, None, NOW_MS, TZ_PLUS_8);
    assert!(
        r.errors
            .iter()
            .any(|e| e.gate == 1 && e.code == "invalid_system_field_max"),
        "expected invalid_system_field_max, got {:?}",
        r.errors
    );

    // 2. Gate 2: sortable list with limit is rejected.
    let mut bad_limit = load_seed_ir("user_manual.json");
    bad_limit.queries.get_mut("chapters").unwrap().limit = Some(20);
    let r = validate_candidate(None, &bad_limit, None, NOW_MS, TZ_PLUS_8);
    assert!(
        r.errors
            .iter()
            .any(|e| e.gate == 2 && e.code == "sortable_list_forbids_limit"),
        "expected sortable_list_forbids_limit, got {:?}",
        r.errors
    );

    // 3. Gate 2: sortable list without asc order_by on sort_field is rejected.
    let mut bad_order = load_seed_ir("user_manual.json");
    bad_order
        .queries
        .get_mut("chapters")
        .unwrap()
        .order_by
        .as_mut()
        .unwrap()
        .direction = holm_ir::SortDirection::Desc;
    let r = validate_candidate(None, &bad_order, None, NOW_MS, TZ_PLUS_8);
    assert!(
        r.errors
            .iter()
            .any(|e| e.gate == 2 && e.code == "sortable_list_requires_asc_order_by"),
        "expected sortable_list_requires_asc_order_by, got {:?}",
        r.errors
    );

    // 4. Gate 2: system field exposed in Form FieldInput is rejected.
    let mut bad_form_field = load_seed_ir("user_manual.json");
    if let Some(form) = bad_form_field
        .views
        .get_mut("create_chapter")
        .unwrap()
        .find_node_mut("um_form_create_chapter")
    {
        if let ViewNodeKind::Form { children, .. } = &mut form.kind {
            children.push(ViewNode {
                id: "bad_sys_input".to_string(),
                column: None,
                kind: ViewNodeKind::FieldInput {
                    field: "order_idx".to_string(),
                    label: "序号".to_string(),
                    placeholder: None,
                    input_style: FieldInputStyle::Auto,
                    role: FieldInputRole::Default,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            });
        }
    }
    let r = validate_candidate(None, &bad_form_field, None, NOW_MS, TZ_PLUS_8);
    assert!(
        r.errors
            .iter()
            .any(|e| e.gate == 2 && e.code == "system_field_in_form"),
        "expected system_field_in_form, got {:?}",
        r.errors
    );

    // 5. Gate 2: submit action referencing form.<system_field> (including coalesce) is rejected.
    let mut bad_action = load_seed_ir("user_manual.json");
    if let holm_ir::ActionStep::InsertRecord { data, .. } =
        &mut bad_action.actions.get_mut("create_chapter").unwrap().steps[1]
    {
        data.insert(
            "order_idx".to_string(),
            "coalesce(form.order_idx, 1)".to_string(),
        );
    }
    let r = validate_candidate(None, &bad_action, None, NOW_MS, TZ_PLUS_8);
    assert!(
        r.errors
            .iter()
            .any(|e| e.gate == 2 && e.code == "system_field_in_form_action"),
        "expected system_field_in_form_action, got {:?}",
        r.errors
    );

    // 6. Gate 2: PromptStarter prefill targeting a system field is rejected.
    let mut bad_starter = load_seed_ir("user_manual.json");
    if let Some(empty) = bad_starter
        .views
        .get_mut("home")
        .unwrap()
        .find_node_mut("um_empty_chapters")
    {
        if let ViewNodeKind::EmptyState {
            starter_prompts: Some(items),
            ..
        } = &mut empty.kind
        {
            items.push(PromptStarterItem {
                id: "bad_sys_prefill".to_string(),
                badge: None,
                title: "坏预填".to_string(),
                hint: None,
                prefill: BTreeMap::from([("order_idx".to_string(), holm_ir::HolmValue::Int(5))]),
                target_form_id: Some("inline_chapter_composer".to_string()),
            });
        }
    }
    let r = validate_candidate(None, &bad_starter, None, NOW_MS, TZ_PLUS_8);
    assert!(
        r.errors
            .iter()
            .any(|e| e.gate == 2 && e.code == "invalid_prompt_starter_prefill"),
        "expected invalid_prompt_starter_prefill, got {:?}",
        r.errors
    );
}

// ---------------------------------------------------------------------------
// A3 & A4: System field auto-fill across insert paths, UpdateRecord protection,
// atomic full-set reorder_records, and FFI arena projection
// ---------------------------------------------------------------------------

#[test]
fn a3_a4_system_fields_autofill_update_protection_reorder_and_ffi_projection() {
    let engine = HolmEngine::open_in_memory().expect("open engine");
    engine
        .install_seed_if_empty(load_seed_json("user_manual.json"))
        .expect("install user_manual");

    // 1. Inspect empty-state Arena projection before any records exist.
    let snap0 = engine
        .load_island_snapshot(
            "user_manual".into(),
            "home".into(),
            HashMap::new(),
            HashMap::new(),
            1,
            NOW_MS,
            TZ_PLUS_8,
        )
        .expect("load home empty");

    // Verify InlineComposer projection + system_fields list.
    let composer = snap0
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "inline_chapter_composer")
        .expect("inline_chapter_composer node");
    match &composer.kind {
        FfiFlatNodeKind::Form {
            presentation,
            collapsible,
            trigger_label,
            ai_assist_label,
            system_fields,
            ..
        } => {
            assert_eq!(*presentation, FfiFormPresentation::InlineComposer);
            assert!(*collapsible);
            assert_eq!(trigger_label.as_deref(), Some("+ 写新章节"));
            assert_eq!(ai_assist_label.as_deref(), Some("帮我起标题与分类"));
            assert_eq!(system_fields, &vec!["order_idx".to_string()]);
        }
        other => panic!("expected Form, got {other:?}"),
    }

    // Verify FieldInput carries enum_labels, input_style, and role.
    let chapter_input = snap0
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "um_ic_chapter")
        .expect("um_ic_chapter");
    match &chapter_input.kind {
        FfiFlatNodeKind::FieldInput {
            enum_labels,
            input_style,
            role,
            ..
        } => {
            assert_eq!(
                enum_labels.get("rhythm").map(String::as_str),
                Some("作息与精力")
            );
            assert_eq!(*input_style, FfiFieldInputStyle::Pills);
            assert_eq!(*role, FfiFieldInputRole::Meta);
        }
        other => panic!("expected FieldInput, got {other:?}"),
    }

    // Verify EmptyState carries 6 starter_prompts and List reports unfiltered_total_count == 0.
    let empty_list = snap0
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "um_list_chapters")
        .expect("um_list_chapters");
    match &empty_list.kind {
        FfiFlatNodeKind::List {
            is_empty,
            sortable,
            sort_entity,
            sort_field,
            unfiltered_total_count,
            reorder_disabled_reason,
            ..
        } => {
            assert!(*is_empty);
            assert!(*sortable);
            assert_eq!(sort_entity.as_deref(), Some("manual_chapter"));
            assert_eq!(sort_field.as_deref(), Some("order_idx"));
            assert_eq!(*unfiltered_total_count, 0);
            assert_eq!(*reorder_disabled_reason, None);
        }
        other => panic!("expected List, got {other:?}"),
    }
    let empty_node = snap0
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "um_empty_chapters")
        .expect("um_empty_chapters");
    match &empty_node.kind {
        FfiFlatNodeKind::EmptyState {
            starter_prompts, ..
        } => {
            assert_eq!(starter_prompts.len(), 6);
            assert_eq!(
                starter_prompts[0].target_form_id.as_deref(),
                Some("inline_chapter_composer")
            );
            let prefill: Value =
                serde_json::from_str(&starter_prompts[0].prefill_json).expect("valid json");
            assert_eq!(prefill["chapter"], json!("rhythm"));
        }
        other => panic!("expected EmptyState, got {other:?}"),
    }

    // 2. Insert 3 chapters via create_chapter action WITHOUT providing `order_idx` -> auto-fills 1, 2, 3.
    let mut ids = Vec::new();
    for (idx, (title, audience)) in [
        ("第一章：上午专注", "both"),
        ("第二章：异步沟通", "partner"),
        ("第三章：独处充电", "self"),
    ]
    .iter()
    .enumerate()
    {
        let out = engine
            .execute_action(FfiActionRequest {
                island_id: "user_manual".into(),
                action_id: "create_chapter".into(),
                active_view_id: "home".into(),
                args: HashMap::new(),
                form_draft: HashMap::from([
                    (
                        "title".into(),
                        FfiHolmValue::Text {
                            value: (*title).into(),
                        },
                    ),
                    (
                        "body".into(),
                        FfiHolmValue::Text {
                            value: format!("正文 {idx}"),
                        },
                    ),
                    (
                        "chapter".into(),
                        FfiHolmValue::Text {
                            value: "rhythm".into(),
                        },
                    ),
                    (
                        "audience".into(),
                        FfiHolmValue::Text {
                            value: (*audience).into(),
                        },
                    ),
                ]),
                view_state: HashMap::new(),
                route_params: HashMap::new(),
                snapshot_seq: (idx + 2) as u64,
                now_ms: NOW_MS + (idx as i64) * 1000,
                tz_offset_secs: TZ_PLUS_8,
            })
            .expect("create chapter");
        assert!(out.succeeded && out.mutated);
        ids.push(out.inserted_records[0].record_id.clone());
    }

    // 3. Reorder to [ids[2], ids[0], ids[1]] atomically.
    let desired = vec![ids[2].clone(), ids[0].clone(), ids[1].clone()];
    let reorder_out = engine
        .reorder_records(
            "user_manual".into(),
            "manual_chapter".into(),
            "order_idx".into(),
            desired.clone(),
            NOW_MS + 5_000,
        )
        .expect("reorder_records succeeds");
    assert!(reorder_out.succeeded && reorder_out.mutated);
    assert!(reorder_out.resolved_arena.is_none());

    // Idempotent second call performs 0 writes (`mutated == false`).
    let noop_out = engine
        .reorder_records(
            "user_manual".into(),
            "manual_chapter".into(),
            "order_idx".into(),
            desired.clone(),
            NOW_MS + 6_000,
        )
        .expect("idempotent reorder");
    assert!(noop_out.succeeded && !noop_out.mutated);

    // Partial subset, duplicate ID, and unknown ID are all rejected with 0 DB writes.
    assert!(engine
        .reorder_records(
            "user_manual".into(),
            "manual_chapter".into(),
            "order_idx".into(),
            vec![ids[2].clone(), ids[0].clone()],
            NOW_MS + 7_000,
        )
        .is_err());
    assert!(engine
        .reorder_records(
            "user_manual".into(),
            "manual_chapter".into(),
            "order_idx".into(),
            vec![ids[2].clone(), ids[2].clone(), ids[1].clone()],
            NOW_MS + 7_000,
        )
        .is_err());
    assert!(engine
        .reorder_records(
            "user_manual".into(),
            "manual_chapter".into(),
            "order_idx".into(),
            vec![ids[2].clone(), ids[0].clone(), "foreign_id".into()],
            NOW_MS + 7_000,
        )
        .is_err());

    // 4. Edit chapter ids[2] (now at position 1) and verify its `order_idx` is preserved (not overwritten).
    let edit_out = engine
        .execute_action(FfiActionRequest {
            island_id: "user_manual".into(),
            action_id: "update_chapter".into(),
            active_view_id: "edit_chapter".into(),
            args: HashMap::new(),
            form_draft: HashMap::from([
                (
                    "title".into(),
                    FfiHolmValue::Text {
                        value: "第三章（已编辑）".into(),
                    },
                ),
                (
                    "body".into(),
                    FfiHolmValue::Text {
                        value: "更新后的正文".into(),
                    },
                ),
                (
                    "chapter".into(),
                    FfiHolmValue::Text {
                        value: "recharge".into(),
                    },
                ),
                (
                    "audience".into(),
                    FfiHolmValue::Text {
                        value: "self".into(),
                    },
                ),
                // Even if a buggy client sends a stale order_idx in draft, UpdateRecord ignores it.
                ("order_idx".into(), FfiHolmValue::Int { value: 99 }),
            ]),
            view_state: HashMap::new(),
            route_params: HashMap::from([(
                "record_id".into(),
                FfiHolmValue::Text {
                    value: ids[2].clone(),
                },
            )]),
            snapshot_seq: 10,
            now_ms: NOW_MS + 8_000,
            tz_offset_secs: TZ_PLUS_8,
        })
        .expect("update_chapter");
    assert!(edit_out.succeeded && edit_out.mutated);

    // Verify list order is still [ids[2], ids[0], ids[1]]!
    let snap_after = engine
        .load_island_snapshot(
            "user_manual".into(),
            "home".into(),
            HashMap::new(),
            HashMap::new(),
            11,
            NOW_MS + 9_000,
            TZ_PLUS_8,
        )
        .expect("reload home");
    let list_after = snap_after
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "um_list_chapters")
        .expect("um_list_chapters");
    match &list_after.kind {
        FfiFlatNodeKind::List {
            row_record_ids,
            reorder_disabled_reason,
            unfiltered_total_count,
            ..
        } => {
            assert_eq!(row_record_ids, &desired);
            assert_eq!(*reorder_disabled_reason, None);
            assert_eq!(*unfiltered_total_count, 3);
        }
        other => panic!("expected List, got {other:?}"),
    }

    // 5. Filtered view disables reorder (`reorder_disabled_reason == Some("filtered")`) and preserves `unfiltered_total_count == 3`.
    let snap_filtered = engine
        .load_island_snapshot(
            "user_manual".into(),
            "home".into(),
            HashMap::from([(
                "audience_view".into(),
                FfiHolmValue::Text {
                    value: "partner".into(),
                },
            )]),
            HashMap::new(),
            12,
            NOW_MS + 10_000,
            TZ_PLUS_8,
        )
        .expect("filtered home");
    let list_filtered = snap_filtered
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "um_list_chapters")
        .expect("filtered list");
    match &list_filtered.kind {
        FfiFlatNodeKind::List {
            reorder_disabled_reason,
            unfiltered_total_count,
            row_record_ids,
            ..
        } => {
            assert_eq!(reorder_disabled_reason.as_deref(), Some("filtered"));
            assert_eq!(*unfiltered_total_count, 3);
            assert_eq!(row_record_ids.len(), 2); // "both" + "partner"
        }
        other => panic!("expected List, got {other:?}"),
    }
}

#[test]
fn a3_agent_add_record_and_batch_create_autofill_system_fields() {
    let storage = HolmStorage::open_in_memory().expect("open storage");
    let ir_json = load_seed_json("user_manual.json");
    storage
        .create_island("user_manual", "个人说明书", &ir_json, "seed", NOW_MS)
        .expect("create island");

    let mut state = AgentToolState::new();
    let ctx = AgentToolContext {
        active_island_id: Some("user_manual".into()),
        focused_node_id: None,
        focused_record_id: None,
        attached_image_ref: None,
        attachments_root: None,
        allowed_export_roots: Vec::new(),
        session_id: None,
        now_ms: NOW_MS,
        tz_offset_secs: TZ_PLUS_8,
        locale: "zh-Hans".into(),
        run_mutation_count: 0,
        platform_uses_file_picker: false,
        user_turn_text: None,
        user_turn_has_image: false,
    };

    // 1. Single `add_record` omitting `order_idx` succeeds and auto-fills `order_idx = 1`.
    let add_args = serde_json::to_string(&json!({
        "island_id": "user_manual",
        "entity": "manual_chapter",
        "fields": { "title": "协作节奏", "body": "上午专注", "chapter": "rhythm" }
    }))
    .unwrap();
    let out = dispatch_agent_tool(&storage, &mut state, &ctx, "add_record", &add_args);
    assert!(out.ok, "add_record failed: {}", out.payload_json);

    // 2. Batch create of 2 chapters omitting `order_idx` assigns monotonic 2 and 3.
    let batch_args = serde_json::to_string(&json!({
        "summary": "批量添加两章",
        "items": [
            { "op": "create", "island_id": "user_manual", "entity": "manual_chapter", "fields": { "title": "第二章", "body": "沟通偏好", "chapter": "communication" } },
            { "op": "create", "island_id": "user_manual", "entity": "manual_chapter", "fields": { "title": "第三章", "body": "充电方式", "chapter": "recharge" } }
        ]
    }))
    .unwrap();
    let batch_out = dispatch_agent_tool(
        &storage,
        &mut state,
        &ctx,
        "propose_batch_mutation",
        &batch_args,
    );
    assert!(
        batch_out.ok,
        "propose_batch_mutation failed: {}",
        batch_out.payload_json
    );
    let prev_id = batch_out.preview_id.expect("preview_id");
    let ops = match state.pending.remove(&prev_id) {
        Some(holm_agent_bridge::AgentPendingItem::BatchConfirm { ops, .. }) => ops,
        other => panic!("expected BatchConfirm, got {other:?}"),
    };
    storage
        .apply_batch_mutations_tx(&ops, NOW_MS + 1000)
        .expect("apply batch");

    let recs = storage
        .list_records("user_manual", "manual_chapter", None)
        .expect("list records");
    let mut orders: Vec<i64> = recs
        .iter()
        .map(|r| {
            r.payload["order_idx"]
                .as_i64()
                .or_else(|| r.payload["order_idx"].as_f64().map(|f| f as i64))
                .expect("numeric order_idx")
        })
        .collect();
    orders.sort();
    assert_eq!(orders, vec![1, 2, 3]);
}

// ---------------------------------------------------------------------------
// A5: smart_form & quick_capture system-field skip, enum_labels reverse lookup,
// deterministic offline 14-char title + classification, and guide token caps
// ---------------------------------------------------------------------------

#[test]
fn a5_smart_form_quick_capture_and_guide_token_caps() {
    let user_manual = load_seed_ir("user_manual.json");
    let chapter_spec = &user_manual.schema.entities["manual_chapter"];

    // 1. quick_capture skips `order_idx` (must NOT put `7` from "7 点起床" into `order_idx`).
    let body = "我习惯早上 7 点起床，上午 9 点到 11 点喜欢安静深度工作，不希望被打扰";
    let qc = parse_quick_capture("manual_chapter", chapter_spec, body, NOW_MS, TZ_PLUS_8);
    assert!(
        !qc.fields.contains_key("order_idx"),
        "system field order_idx must never be populated by quick_capture"
    );
    let val = validate_quick_capture_draft(
        "manual_chapter",
        chapter_spec,
        &BTreeMap::from([
            ("title".into(), holm_ir::HolmValue::Text("作息".into())),
            ("body".into(), holm_ir::HolmValue::Text(body.into())),
            (
                "chapter".into(),
                holm_ir::HolmValue::Text("作息与精力".into()),
            ),
        ]),
        NOW_MS,
        TZ_PLUS_8,
    );
    assert!(
        val.valid,
        "enum_labels reverse lookup should validate: {:?}",
        val.field_errors
    );
    assert_eq!(
        val.sanitized_fields.get("chapter"),
        Some(&holm_ir::HolmValue::Text("rhythm".into()))
    );

    // 2. smart_form prompt context omits system fields and includes enum_labels.
    let prompt_json = build_smart_form_prompt_context(
        "manual_chapter",
        chapter_spec,
        SmartFormMode::CompleteEmpty,
        body,
        &BTreeMap::from([("body".into(), json!(body))]),
        &[],
        NOW_MS,
        TZ_PLUS_8,
    );
    let prompt_val: Value = serde_json::from_str(&prompt_json).expect("prompt json");
    assert!(prompt_val["schema"].get("order_idx").is_none());
    assert_eq!(
        prompt_val["schema"]["chapter"]["enum_labels"]["rhythm"],
        json!("作息与精力")
    );

    // 3. validate_and_merge_smart_form_fill drops system fields and reverse-maps enum_labels.
    let merged = validate_and_merge_smart_form_fill(
        chapter_spec,
        &BTreeMap::from([("body".into(), json!(body))]),
        r#"{"fields":{"title":"晨间作息节奏","chapter":"作息与精力","order_idx":99},"estimated":["title"]}"#,
    );
    assert!(!merged.fields.contains_key("order_idx"));
    assert_eq!(merged.fields.get("chapter"), Some(&json!("rhythm")));
    assert_eq!(merged.fields.get("title"), Some(&json!("晨间作息节奏")));
    assert_eq!(
        merged.sources.get("body"),
        Some(&SmartFormFieldSource::Manual)
    );

    // 4. Deterministic offline fallback produces <= 14-char title and keyword-matched category without overwriting body.
    let offline = extract_smart_form_offline(
        "manual_chapter",
        chapter_spec,
        &BTreeMap::from([("body".into(), json!(body))]),
        body,
        NOW_MS,
        TZ_PLUS_8,
    );
    assert!(!offline.fields.contains_key("order_idx"));
    let generated_title = offline
        .fields
        .get("title")
        .and_then(Value::as_str)
        .expect("offline title");
    assert_eq!(generated_title.chars().count(), 14);
    assert_eq!(offline.fields.get("chapter"), Some(&json!("rhythm")));
    assert_eq!(offline.fields.get("body"), Some(&json!(body)));

    // 5. All 4 updated guides strictly <= 600 est tokens.
    for topic in ["form", "components", "views", "create_island"] {
        let guide = get_ir_guide_slice(topic);
        let tok = estimate_tokens(guide);
        assert!(
            tok <= 600,
            "guide `{topic}` exceeded 600 token cap: {tok} tokens"
        );
    }
}

// ---------------------------------------------------------------------------
// A6: All 9 upgraded seeds validate cleanly and export offline HTML (ZH + EN)
// ---------------------------------------------------------------------------

#[test]
fn a6_all_nine_seeds_validate_project_and_export_html() {
    let seeds = [
        "user_manual.json",
        "caffeine_tracker.json",
        "daily_ledger.json",
        "weekend_handoff.json",
        "decision_journal.json",
        "object_afterlife.json",
        "temp_rule_lab.json",
        "life_lab.json",
        "habit_pulse.json",
    ];
    for file in seeds {
        let raw = load_seed_json(file);
        let ir: IslandIr = serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{file}: {e}"));
        let report = validate_candidate(None, &ir, None, NOW_MS, TZ_PLUS_8);
        assert!(
            report.is_valid(),
            "{file} failed Gate 1-4 validation: {:?}",
            report.errors
        );

        let storage = HolmStorage::open_in_memory().expect("mem storage");
        storage
            .create_island(&ir.meta.island_id, &ir.meta.name, &raw, "seed", NOW_MS)
            .expect("create island");
        for locale in [HtmlLocale::ZhHans, HtmlLocale::En] {
            let exported = export_island_html(
                &storage,
                &ir.meta.island_id,
                HtmlExportOptions {
                    mode: HtmlExportMode::TemplateSynthetic,
                    locale,
                    now_ms: NOW_MS,
                    tz_offset_secs: TZ_PLUS_8,
                },
            )
            .unwrap_or_else(|e| panic!("{file} ({locale:?}) html export failed: {e}"));
            assert!(exported.html_content.contains("<!DOCTYPE html>"));
        }
    }

    // Verify ActionChips custom_form projection on caffeine_tracker & habit_pulse.
    let engine = HolmEngine::open_in_memory().expect("engine");
    engine
        .install_seed_if_empty(load_seed_json("caffeine_tracker.json"))
        .expect("install caffeine_tracker");
    let caf_snap = engine
        .load_island_snapshot(
            "caffeine_tracker".into(),
            "home".into(),
            HashMap::new(),
            HashMap::new(),
            1,
            NOW_MS,
            TZ_PLUS_8,
        )
        .expect("load caffeine home");
    let quick_chips = caf_snap
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "quick_chips")
        .expect("quick_chips");
    match &quick_chips.kind {
        FfiFlatNodeKind::ActionChips {
            custom_label,
            custom_form_node_index,
        } => {
            assert_eq!(custom_label.as_deref(), Some("+ 自定义"));
            let idx = custom_form_node_index.expect("custom_form_node_index") as usize;
            assert_eq!(caf_snap.arena.nodes[idx].ir_node_id, "quick_custom_form");
        }
        other => panic!("expected ActionChips, got {other:?}"),
    }

    // Verify quick_custom_entry rejects mg <= 0 and defaults empty drink to '自定义饮品'.
    let bad = engine
        .execute_action(FfiActionRequest {
            island_id: "caffeine_tracker".into(),
            action_id: "quick_custom_entry".into(),
            active_view_id: "home".into(),
            args: HashMap::new(),
            form_draft: HashMap::from([("mg".into(), FfiHolmValue::Int { value: 0 })]),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 2,
            now_ms: NOW_MS,
            tz_offset_secs: TZ_PLUS_8,
        })
        .expect("execute bad custom caffeine");
    assert!(!bad.succeeded && !bad.mutated);

    let ok = engine
        .execute_action(FfiActionRequest {
            island_id: "caffeine_tracker".into(),
            action_id: "quick_custom_entry".into(),
            active_view_id: "home".into(),
            args: HashMap::new(),
            form_draft: HashMap::from([("mg".into(), FfiHolmValue::Int { value: 75 })]),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 3,
            now_ms: NOW_MS,
            tz_offset_secs: TZ_PLUS_8,
        })
        .expect("execute ok custom caffeine");
    assert!(ok.succeeded && ok.mutated);
}
