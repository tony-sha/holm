use holm_runtime::schema_infer::{infer_island_from_bytes, DropDataFormat, InferOptions};
use holm_validator::validate_candidate;

const TEST_NOW_MS: i64 = 1_766_200_000_000;
const TEST_TZ_SECS: i32 = 8 * 3600;

#[test]
fn schema_infer_all_detected_layouts_pass_gates_1_to_4() {
    // 1. kanban_board (TSV with status enum column — E2E-P0-1 regression)
    let tsv = "标题\t状态\t工时\t日期\n修复登录\t待办\t3\t2026-12-01\n优化查询\t进行中\t5\t2026-12-02\n补充单测\t已完成\t2\t2026-12-03\n整理文档\t待办\t1\t2026-12-04\n联调接口\t进行中\t4\t2026-12-05\n发布版本\t已完成\t2\t2026-12-06\n";
    let tsv_plan = infer_island_from_bytes(
        tsv.as_bytes(),
        DropDataFormat::Tsv,
        &InferOptions {
            title_hint: Some("研发任务看板".to_string()),
            theme_override: None,
            primitive_override: None,
            island_name_override: None,
        },
        TEST_NOW_MS,
        TEST_TZ_SECS,
    )
    .expect("infer tsv kanban");
    assert_eq!(tsv_plan.suggested_primitive, "kanban_board");
    let report = validate_candidate(None, &tsv_plan.draft_ir, None, TEST_NOW_MS, TEST_TZ_SECS);
    assert!(
        report.is_valid(),
        "kanban_board plan failed validation: {:?}",
        report.errors
    );

    // 2. list / chart / heatmap_grid / timeline overrides across CSV
    let csv = "日期,分类,金额,备注\n2026-12-01,餐饮,38,牛肉面\n2026-12-02,咖啡,28,拿铁\n2026-12-03,交通,12,地铁\n2026-12-04,餐饮,65,晚餐\n2026-12-05,咖啡,32,手冲\n2026-12-06,图书,89,技术书\n";
    for prim in ["list", "timeline", "chart", "heatmap_grid"] {
        let plan = infer_island_from_bytes(
            csv.as_bytes(),
            DropDataFormat::Csv,
            &InferOptions {
                title_hint: Some("日常记录".to_string()),
                theme_override: None,
                primitive_override: Some(prim.to_string()),
                island_name_override: None,
            },
            TEST_NOW_MS,
            TEST_TZ_SECS,
        )
        .unwrap_or_else(|e| panic!("infer csv with override {prim}: {e}"));
        let r = validate_candidate(None, &plan.draft_ir, None, TEST_NOW_MS, TEST_TZ_SECS);
        assert!(
            r.is_valid(),
            "schema_infer primitive '{prim}' failed validation: {:?}",
            r.errors
        );
    }

    // 3. JSON array -> kanban_board with explicit validation check
    let json = r#"[
        {"task": "A", "status": "todo", "points": 2, "due": "2026-12-01"},
        {"task": "B", "status": "doing", "points": 5, "due": "2026-12-02"},
        {"task": "C", "status": "done", "points": 3, "due": "2026-12-03"},
        {"task": "D", "status": "todo", "points": 1, "due": "2026-12-04"},
        {"task": "E", "status": "doing", "points": 4, "due": "2026-12-05"},
        {"task": "F", "status": "done", "points": 2, "due": "2026-12-06"}
    ]"#;
    let json_plan = infer_island_from_bytes(
        json.as_bytes(),
        DropDataFormat::JsonArray,
        &InferOptions {
            title_hint: Some("Sprint Board".to_string()),
            theme_override: None,
            primitive_override: None,
            island_name_override: None,
        },
        TEST_NOW_MS,
        TEST_TZ_SECS,
    )
    .expect("infer json kanban");
    let json_report =
        validate_candidate(None, &json_plan.draft_ir, None, TEST_NOW_MS, TEST_TZ_SECS);
    assert!(
        json_report.is_valid(),
        "json kanban plan failed validation: {:?}",
        json_report.errors
    );
}

#[test]
fn schema_infer_kanban_move_status_updates_to_target_group() {
    use std::collections::BTreeMap;

    use holm_expr::EvalClock;
    use holm_ir::{ActionBinding, HolmValue, ViewNodeKind};
    use holm_runtime::{entity_index_binding, execute_action, ActionRequest};
    use holm_storage::HolmStorage;

    let tsv = "标题\t状态\t工时\t日期\n修复登录\t待办\t3\t2026-12-01\n优化查询\t进行中\t5\t2026-12-02\n补充单测\t已完成\t2\t2026-12-03\n整理文档\t待办\t1\t2026-12-04\n联调接口\t进行中\t4\t2026-12-05\n发布版本\t已完成\t2\t2026-12-06\n";
    let plan = infer_island_from_bytes(
        tsv.as_bytes(),
        DropDataFormat::Tsv,
        &InferOptions {
            title_hint: Some("研发任务看板".to_string()),
            theme_override: None,
            primitive_override: None,
            island_name_override: None,
        },
        TEST_NOW_MS,
        TEST_TZ_SECS,
    )
    .expect("infer tsv kanban");
    assert_eq!(plan.suggested_primitive, "kanban_board");

    // 1. Validate Gates 1..=4 with 0 errors.
    let report = validate_candidate(None, &plan.draft_ir, None, TEST_NOW_MS, TEST_TZ_SECS);
    assert!(
        report.is_valid(),
        "kanban plan failed validation: {:?}",
        report.errors
    );

    // Inspect KanbanBoard node to locate entity, group_field, enum values, and on_move binding.
    let (group_field, on_move): (String, ActionBinding) = match plan.draft_ir.views.get("home") {
        Some(node) => match &node.kind {
            ViewNodeKind::Page { children, .. } => children
                .iter()
                .find_map(|child| match &child.kind {
                    ViewNodeKind::KanbanBoard {
                        group_field,
                        on_move,
                        ..
                    } => Some((group_field.clone(), on_move.clone())),
                    _ => None,
                })
                .expect("home page must contain KanbanBoard"),
            other => panic!("expected Page view, got {other:?}"),
        },
        None => panic!("missing home view"),
    };
    let (entity_id, entity_spec) = plan
        .draft_ir
        .schema
        .entities
        .iter()
        .next()
        .expect("entity exists");
    let enum_values = entity_spec
        .fields
        .get(&group_field)
        .and_then(|f| f.enum_values.clone())
        .expect("group_field must have enum_values");
    assert!(enum_values.len() >= 2, "need at least 2 enum values");
    let first_enum = enum_values.first().unwrap().clone();
    let last_enum = enum_values.last().unwrap().clone();
    assert_ne!(first_enum, last_enum);

    // Ensure on_move.params does NOT hardcode the first enum literal.
    assert!(
        !on_move.params.contains_key("value"),
        "on_move.params must not use legacy `value` key: {:?}",
        on_move.params
    );
    assert_eq!(
        on_move.params.get("target_group").map(String::as_str),
        Some(format!("{{{{item.{group_field}}}}}").as_str())
    );

    // 2. Real SQLite execution: insert record with first_enum, invoke move_status with ONLY record_id + target_group = last_enum.
    let storage = HolmStorage::open_in_memory().expect("open in-memory storage");
    let ir_json = serde_json::to_string(&plan.draft_ir).expect("serialize IR");
    let island = storage
        .create_island(
            &plan.draft_ir.meta.island_id,
            &plan.draft_ir.meta.name,
            &ir_json,
            "seed",
            TEST_NOW_MS,
        )
        .expect("create island");
    let head = storage
        .get_head_revision(&island.island_id)
        .expect("head revision");
    let binding = entity_index_binding(entity_spec);

    let mut payload = BTreeMap::new();
    for (fname, fspec) in &entity_spec.fields {
        if fname == &group_field {
            payload.insert(fname.clone(), serde_json::Value::String(first_enum.clone()));
        } else if fspec.required {
            let val = match fspec.field_type {
                holm_ir::FieldType::Text => serde_json::Value::String("测试任务".to_string()),
                holm_ir::FieldType::Number => serde_json::json!(1.0),
                holm_ir::FieldType::Bool => serde_json::Value::Bool(false),
                holm_ir::FieldType::Timestamp => serde_json::json!(TEST_NOW_MS),
                holm_ir::FieldType::Enum => serde_json::Value::String(
                    fspec
                        .enum_values
                        .as_deref()
                        .and_then(|v| v.first())
                        .cloned()
                        .unwrap_or_default(),
                ),
            };
            payload.insert(fname.clone(), val);
        }
    }
    let inserted = storage
        .insert_record(
            &island.island_id,
            entity_id,
            head.schema_rev,
            payload,
            &binding,
            TEST_NOW_MS,
        )
        .expect("insert record");

    let args = BTreeMap::from([
        (
            "record_id".to_string(),
            HolmValue::Text(inserted.record_id.clone()),
        ),
        (
            "target_group".to_string(),
            HolmValue::Text(last_enum.clone()),
        ),
    ]);
    execute_action(
        &plan.draft_ir,
        &storage,
        ActionRequest {
            island_id: &island.island_id,
            action_id: &on_move.action,
            active_view_id: "home",
            args,
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock: EvalClock::new(TEST_NOW_MS + 1_000, TEST_TZ_SECS),
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("execute move_status action");

    let updated = storage
        .get_record(&island.island_id, entity_id, &inserted.record_id)
        .expect("get record")
        .expect("record exists");
    assert_eq!(
        updated.payload.get(&group_field).and_then(|v| v.as_str()),
        Some(last_enum.as_str()),
        "kanban move_status must persist target_group ({last_enum}), not reset to first enum ({first_enum})"
    );
}
