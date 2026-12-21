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
