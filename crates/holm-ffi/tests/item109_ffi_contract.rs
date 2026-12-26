//! Item109 P1-2 FFI end-to-end contract.
//!
//! Locks the checker reproduction across the real UniFFI surface:
//! `create_island` must park the post-L1 / Gate-validated IR (bare `{{title}}`
//! field refs qualified to `form.title` / `form.note`), the FFI render and
//! confirm paths must accept that parked JSON verbatim, and one REAL form
//! submit must persist both fields (the optional `note` must be a string, not
//! null).

use std::collections::HashMap;

use holm_ffi::{FfiActionRequest, FfiAgentToolContext, FfiHolmValue, HolmEngine};
use serde_json::{json, Value};

const NOW_MS: i64 = 1_766_200_000_000;
const TZ_OFFSET_SECS: i32 = 28_800;

fn agent_ctx(active_island_id: Option<&str>) -> FfiAgentToolContext {
    FfiAgentToolContext {
        active_island_id: active_island_id.map(str::to_string),
        focused_node_id: None,
        focused_record_id: None,
        attached_image_ref: None,
        allowed_export_roots: vec![],
        session_id: Some("item109-ffi-contract".to_string()),
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
        locale: "zh-Hans".to_string(),
        run_mutation_count: 0,
        platform_uses_file_picker: true,
        user_turn_text: None,
        user_turn_has_image: false,
    }
}

/// Form + insert action emitting bare `{{title}}` / `{{note}}` refs. This is
/// the exact P1-2 checker shape; after L1 the action `data` must be the bare
/// scope expressions `form.title` / `form.note`.
fn form_refs_ir() -> Value {
    json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "p12_ffi_task",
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

#[test]
fn p12_ffi_create_render_confirm_submit_persists_form_refs() {
    let engine = HolmEngine::open_in_memory().expect("open isolated in-memory engine");

    // 1. create_island through the real FFI dispatch -> parks sandbox preview.
    let args = json!({"summary": "P1-2 FFI 裸字段引用", "ir_json": form_refs_ir()}).to_string();
    let created = engine
        .dispatch_agent_tool(agent_ctx(None), "create_island".to_string(), args)
        .expect("dispatch create_island");
    assert!(
        created.ok,
        "create_island must succeed: {}",
        created.payload_json
    );
    assert_eq!(created.error_code, None);
    let preview_id = created
        .preview_id
        .clone()
        .expect("create_island must return a preview_id");

    // The exact parked-JSON assertion (post-L1 `form.title` / `form.note`, not
    // L0 `{{title}}` / `{{note}}`) is locked at the bridge boundary by
    // `p12_create_parks_post_l1_ir_that_gate_validates`. Over the FFI surface
    // the parked document is observable only through render/confirm plus a real
    // submit: the exact-string persistence assertions below fail if the
    // unqualified L0 references had been parked instead.

    // 2. FFI render of the parked preview must parse and resolve it verbatim.
    let arena = engine
        .render_agent_sandbox_preview(preview_id.clone(), NOW_MS, TZ_OFFSET_SECS)
        .expect("render sandbox preview");
    assert!(!arena.nodes.is_empty(), "preview arena must contain nodes");

    // 3. Confirm persists the parked (post-L1) IR as the island head.
    let committed = engine
        .confirm_agent_sandbox_preview(preview_id, NOW_MS)
        .expect("confirm sandbox preview");
    assert!(committed.is_create, "confirm must report is_create");
    assert_eq!(committed.island_id, "p12_ffi_task");
    assert!(!committed.rev_id.is_empty(), "commit must return a rev id");

    // 4. REALLY execute the form submit through the FFI action runner.
    let submit = engine
        .execute_action(FfiActionRequest {
            island_id: "p12_ffi_task".to_string(),
            action_id: "create_task".to_string(),
            active_view_id: "task_form".to_string(),
            args: HashMap::new(),
            form_draft: HashMap::from([
                (
                    "title".to_string(),
                    FfiHolmValue::Text {
                        value: "写 Item109 收尾说明".to_string(),
                    },
                ),
                (
                    "note".to_string(),
                    FfiHolmValue::Text {
                        value: "字段引用不再为 null".to_string(),
                    },
                ),
            ]),
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 1,
            now_ms: NOW_MS,
            tz_offset_secs: TZ_OFFSET_SECS,
        })
        .expect("execute_action transport");
    assert!(
        submit.succeeded,
        "form submit must succeed; field_errors={:?}",
        submit.field_errors
    );
    assert!(submit.mutated, "form submit must mutate storage");

    // 5. Read the record back through the real query_records bridge tool and
    // prove BOTH refs resolved to the submitted strings (note non-null).
    let query_args = json!({"island_id": "p12_ffi_task", "entity": "task"}).to_string();
    let queried = engine
        .dispatch_agent_tool(
            agent_ctx(Some("p12_ffi_task")),
            "query_records".to_string(),
            query_args,
        )
        .expect("dispatch query_records");
    assert!(queried.ok, "query_records failed: {}", queried.payload_json);
    let q: Value = serde_json::from_str(&queried.payload_json).unwrap();
    let records = q["records"].as_array().expect("records array");
    assert_eq!(records.len(), 1, "exactly one task record expected");
    let fields = &records[0]["fields"];
    assert_eq!(
        fields["title"].as_str(),
        Some("写 Item109 收尾说明"),
        "form.title must persist the submitted title"
    );
    assert_eq!(
        fields["note"].as_str(),
        Some("字段引用不再为 null"),
        "form.note must persist the submitted note, not null/empty: {fields}"
    );
}
