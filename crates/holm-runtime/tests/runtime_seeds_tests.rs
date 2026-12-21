use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{diff_ir, DesktopColumn, HolmValue, IslandIr, QuerySpec, ViewNode, ViewNodeKind};
use holm_runtime::{
    build_resolved_arena, evaluate_queries, execute_action, extract_menubar_snapshot,
    hydrate_record, ActionRequest, EvalClock, FlatNodeKind, NavigationInstruction, RefreshPolicy,
    RuntimeError,
};
use holm_storage::{HolmStorage, IndexSlotBinding};

const CAFFEINE_SEED: &str = include_str!("../../../seeds/caffeine_tracker.json");
const LEDGER_SEED: &str = include_str!("../../../seeds/daily_ledger.json");
const HABIT_SEED: &str = include_str!("../../../seeds/habit_pulse.json");

// 2026-12-17T12:00:00+08:00 (UTC 04:00:00)
const NOW_MS: i64 = 1_797_480_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

fn parse_seed(json: &str) -> IslandIr {
    serde_json::from_str(json).expect("valid seed JSON")
}

fn setup_storage_with_seed(ir: &IslandIr, raw_json: &str) -> HolmStorage {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            raw_json,
            "seed init",
            NOW_MS,
        )
        .expect("create island");
    storage
}

fn find_nodes<'a>(
    arena: &'a holm_runtime::ResolvedArena,
    ir_node_id: &str,
) -> Vec<&'a holm_runtime::FlatResolvedNode> {
    arena
        .nodes
        .iter()
        .filter(|n| n.ir_node_id == ir_node_id)
        .collect()
}

#[test]
fn caffeine_tracker_end_to_end() {
    let ir = parse_seed(CAFFEINE_SEED);
    let storage = setup_storage_with_seed(&ir, CAFFEINE_SEED);
    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);

    // 1. Quick-add an espresso right now (65 mg)
    let mut quick_args = BTreeMap::new();
    quick_args.insert("drink".to_string(), HolmValue::Text("浓缩咖啡".to_string()));
    quick_args.insert("mg".to_string(), HolmValue::Int(65));
    quick_args.insert("size_ml".to_string(), HolmValue::Int(30));

    let quick_res = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "quick_add",
            active_view_id: "home",
            args: quick_args,
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("quick_add succeeds");
    assert!(quick_res.succeeded);
    assert!(quick_res.mutated);
    assert_eq!(quick_res.toasts[0].message, "已记录咖啡因摄入");

    // 2. Insert an Americano 5 hours ago (half-life = 5h -> 60mg active out of 120mg)
    let five_hours_ago = EvalClock::new(NOW_MS - 5 * 3_600_000, TZ_OFFSET_SECS);
    let mut create_draft = BTreeMap::new();
    create_draft.insert("drink".to_string(), HolmValue::Text("冰美式".to_string()));
    create_draft.insert("mg".to_string(), HolmValue::Int(120));
    create_draft.insert("size_ml".to_string(), HolmValue::Int(350));
    create_draft.insert(
        "taken_at".to_string(),
        HolmValue::TimestampMs(five_hours_ago.now_ms),
    );
    let create_res = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "create_entry",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: create_draft,
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock: five_hours_ago,
            snapshot_seq: 2,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("create_entry succeeds");
    assert!(create_res.succeeded);

    // 3. Insert an older entry 3 days ago (100mg) to verify 7-day empty bucket fill
    let three_days_ago = EvalClock::new(NOW_MS - 3 * 86_400_000, TZ_OFFSET_SECS);
    let mut old_draft = BTreeMap::new();
    old_draft.insert("drink".to_string(), HolmValue::Text("乌龙茶".to_string()));
    old_draft.insert("mg".to_string(), HolmValue::Int(100));
    old_draft.insert(
        "taken_at".to_string(),
        HolmValue::TimestampMs(three_days_ago.now_ms),
    );
    execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "create_entry",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: old_draft,
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock: three_days_ago,
            snapshot_seq: 3,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("old create_entry succeeds");

    // 4. Build home Arena at NOW_MS
    let arena = build_resolved_arena(
        &ir,
        &storage,
        &ir.meta.island_id,
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        clock,
        4,
        None,
    )
    .expect("build home arena");

    assert_eq!(arena.snapshot_seq, 4);
    assert_eq!(arena.refresh_policy, RefreshPolicy::OnMinuteTick);
    assert!(arena.error_placeholders().is_empty());

    // Check active_mg (65 + 120*0.5 = 125) and total_mg (185)
    let active_card = find_nodes(&arena, "card_active_mg")[0];
    match &active_card.kind {
        FlatNodeKind::MetricCard { value, .. } => assert_eq!(value, "125 mg"),
        other => panic!("unexpected kind: {other:?}"),
    }
    let total_card = find_nodes(&arena, "card_today_total")[0];
    match &total_card.kind {
        FlatNodeKind::MetricCard {
            value, subtitle, ..
        } => {
            assert_eq!(value, "185 mg");
            assert_eq!(subtitle.as_deref(), Some("建议上限 400 mg · 2 杯"));
        }
        other => panic!("unexpected kind: {other:?}"),
    }

    // Check 7-day trend chart has 7 zero-filled buckets
    let chart_node = find_nodes(&arena, "chart_last_7_days")[0];
    match &chart_node.kind {
        FlatNodeKind::Chart { points, .. } => {
            assert_eq!(points.len(), 7);
            assert_eq!(points[3].y, 100.0); // 3 days ago
            assert_eq!(points[6].y, 185.0); // today
            assert_eq!(points[0].y, 0.0);
        }
        other => panic!("unexpected kind: {other:?}"),
    }

    // Check List row render_id uniqueness vs ir_node_id
    let rows = find_nodes(&arena, "row_today_entry");
    assert_eq!(rows.len(), 2);
    let render_ids: BTreeSet<&str> = rows.iter().map(|r| r.render_id.as_str()).collect();
    assert_eq!(render_ids.len(), 2);
    for r in &rows {
        assert_eq!(r.ir_node_id, "row_today_entry");
        assert!(r.render_id.starts_with("row_today_entry#"));
    }

    // 5. Validation failure aborts cleanly and returns FieldErrors without mutating storage
    let mut bad_draft = BTreeMap::new();
    bad_draft.insert("drink".to_string(), HolmValue::Text(String::new()));
    bad_draft.insert("mg".to_string(), HolmValue::Int(120));
    let fail_res = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "create_entry",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: bad_draft,
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 5,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("validation outcome");
    assert!(!fail_res.succeeded);
    assert!(!fail_res.mutated);
    assert_eq!(
        fail_res
            .field_errors
            .get("create_input_drink")
            .map(String::as_str),
        Some("请输入饮品名称")
    );

    // 6. Edit Form hydration -> Update -> Delete
    let first_record_id = match &rows[0].kind {
        FlatNodeKind::RecordRow {
            on_tap: Some(binding),
            ..
        } => binding
            .params
            .get("record_id")
            .and_then(HolmValue::as_str)
            .expect("record_id param")
            .to_string(),
        other => panic!("unexpected row: {other:?}"),
    };

    let mut edit_params = BTreeMap::new();
    edit_params.insert(
        "record_id".to_string(),
        HolmValue::Text(first_record_id.clone()),
    );
    let edit_arena = build_resolved_arena(
        &ir,
        &storage,
        &ir.meta.island_id,
        "edit_entry",
        &BTreeMap::new(),
        &edit_params,
        clock,
        6,
        None,
    )
    .expect("edit_entry arena");
    let form_node = find_nodes(&edit_arena, "form_edit_entry")[0];
    match &form_node.kind {
        FlatNodeKind::Form {
            initial_values,
            field_defaults,
            record_id,
            ..
        } => {
            assert_eq!(record_id.as_deref(), Some(first_record_id.as_str()));
            assert!(initial_values.contains_key("drink"));
            assert_eq!(field_defaults.get("size_ml"), Some(&HolmValue::Int(240)));
        }
        other => panic!("unexpected form: {other:?}"),
    }

    // Update record
    let mut update_draft = BTreeMap::new();
    update_draft.insert("drink".to_string(), HolmValue::Text("手冲咖啡".to_string()));
    update_draft.insert("mg".to_string(), HolmValue::Int(95));
    update_draft.insert("taken_at".to_string(), HolmValue::TimestampMs(NOW_MS));
    let upd_res = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "update_entry",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: update_draft,
            view_state: BTreeMap::new(),
            route_params: edit_params.clone(),
            clock,
            snapshot_seq: 7,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("update_entry");
    assert!(upd_res.succeeded);
    assert!(upd_res.mutated);
    assert!(upd_res.navigation.contains(&NavigationInstruction::Dismiss));

    // Delete record
    let mut del_args = BTreeMap::new();
    del_args.insert("record_id".to_string(), HolmValue::Text(first_record_id));
    let del_res = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "delete_entry",
            active_view_id: "home",
            args: del_args,
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 8,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("delete_entry");
    assert!(del_res.succeeded);
    let post_del_arena = del_res.resolved_arena.expect("post delete arena");
    assert_eq!(find_nodes(&post_del_arena, "row_today_entry").len(), 1);
}

#[test]
fn daily_ledger_month_paging_search_and_cross_query_shares() {
    let ir = parse_seed(LEDGER_SEED);
    let storage = setup_storage_with_seed(&ir, LEDGER_SEED);
    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);

    // Insert 2 expenses + 1 income in 2026-12
    for (title, amount, kind, cat, note) in [
        ("团队午餐", 100.0, "expense", "餐饮", "拉面"),
        ("地铁通勤", 50.0, "expense", "交通", "早高峰"),
        ("十二月薪资", 5000.0, "income", "薪资", "工资"),
    ] {
        let mut draft = BTreeMap::new();
        draft.insert("title".to_string(), HolmValue::Text(title.to_string()));
        draft.insert("amount".to_string(), HolmValue::Float(amount));
        draft.insert("kind".to_string(), HolmValue::Text(kind.to_string()));
        draft.insert("category".to_string(), HolmValue::Text(cat.to_string()));
        draft.insert("spent_at".to_string(), HolmValue::TimestampMs(NOW_MS));
        draft.insert("note".to_string(), HolmValue::Text(note.to_string()));

        let res = execute_action(
            &ir,
            &storage,
            ActionRequest {
                island_id: &ir.meta.island_id,
                action_id: "create_tx",
                active_view_id: "home",
                args: BTreeMap::new(),
                form_draft: draft,
                view_state: BTreeMap::new(),
                route_params: BTreeMap::new(),
                clock,
                snapshot_seq: 1,
                dry_run: false,
                cross_island_depth: 0,
            },
        )
        .expect("create_tx");
        assert!(res.succeeded);
    }

    // Insert 1 expense in previous month (2026-11)
    let prev_month_ms = NOW_MS - 30 * 86_400_000;
    let mut prev_draft = BTreeMap::new();
    prev_draft.insert("title".to_string(), HolmValue::Text("上月聚餐".to_string()));
    prev_draft.insert("amount".to_string(), HolmValue::Float(80.0));
    prev_draft.insert("kind".to_string(), HolmValue::Text("expense".to_string()));
    prev_draft.insert("category".to_string(), HolmValue::Text("餐饮".to_string()));
    prev_draft.insert(
        "spent_at".to_string(),
        HolmValue::TimestampMs(prev_month_ms),
    );
    execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "create_tx",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: prev_draft,
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 2,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("prev month tx");

    // Verify cross-query category breakdown shares and Home arena
    let arena = build_resolved_arena(
        &ir,
        &storage,
        &ir.meta.island_id,
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        clock,
        3,
        None,
    )
    .expect("home arena");
    assert!(arena.error_placeholders().is_empty());

    match &find_nodes(&arena, "card_month_expense")[0].kind {
        FlatNodeKind::MetricCard { value, .. } => assert_eq!(value, "¥150"),
        other => panic!("unexpected: {other:?}"),
    }
    match &find_nodes(&arena, "card_month_income")[0].kind {
        FlatNodeKind::MetricCard { value, .. } => assert_eq!(value, "¥5000"),
        other => panic!("unexpected: {other:?}"),
    }

    let share_rows = find_nodes(&arena, "row_category_share");
    assert_eq!(share_rows.len(), 2);
    match &share_rows[0].kind {
        FlatNodeKind::RecordRow {
            title,
            subtitle,
            progress,
            ..
        } => {
            assert_eq!(title, "餐饮");
            assert_eq!(subtitle.as_deref(), Some("1 笔 · 占比 66.7%"));
            let p = progress.expect("progress value");
            assert!((p - (100.0 / 150.0)).abs() < 1e-6);
        }
        other => panic!("unexpected: {other:?}"),
    }

    // Page to previous month (-1) via prev_month action
    let prev_res = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "prev_month",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 4,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("prev_month");
    assert_eq!(
        prev_res.new_state.get("month_offset"),
        Some(&HolmValue::Int(-1))
    );
    let prev_arena = prev_res.resolved_arena.expect("prev arena");
    match &find_nodes(&prev_arena, "ledger_home_page")[0].kind {
        FlatNodeKind::Page { subtitle, .. } => assert_eq!(subtitle.as_deref(), Some("2026-11")),
        other => panic!("unexpected: {other:?}"),
    }
    match &find_nodes(&prev_arena, "card_month_expense")[0].kind {
        FlatNodeKind::MetricCard { value, .. } => assert_eq!(value, "¥80"),
        other => panic!("unexpected: {other:?}"),
    }

    // Search + kind_filter on current month
    let mut search_state = BTreeMap::new();
    search_state.insert("search".to_string(), HolmValue::Text("拉面".to_string()));
    let search_arena = build_resolved_arena(
        &ir,
        &storage,
        &ir.meta.island_id,
        "home",
        &search_state,
        &BTreeMap::new(),
        clock,
        5,
        None,
    )
    .expect("search arena");
    let tx_rows = find_nodes(&search_arena, "row_transaction");
    assert_eq!(tx_rows.len(), 1);
    match &tx_rows[0].kind {
        FlatNodeKind::RecordRow { title, .. } => assert_eq!(title, "团队午餐"),
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn habit_pulse_streak_and_branch_toggle() {
    let ir = parse_seed(HABIT_SEED);
    let storage = setup_storage_with_seed(&ir, HABIT_SEED);
    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);
    let binding = holm_runtime::ir_entity_binding(&ir, "checkins");

    // Seed checkins for yesterday and 2 days ago
    for day_offset in [1, 2] {
        let ts = NOW_MS - day_offset * 86_400_000;
        let mut payload = BTreeMap::new();
        payload.insert(
            "habit".to_string(),
            serde_json::Value::String("力量训练".to_string()),
        );
        payload.insert("checked_at".to_string(), serde_json::json!(ts));
        payload.insert("duration_min".to_string(), serde_json::json!(45));
        storage
            .insert_record(&ir.meta.island_id, "checkins", 1, payload, &binding, ts)
            .expect("seed checkin");
    }

    // Initially streak is 2, today_count is 0
    let q_before = evaluate_queries(
        &ir,
        &storage,
        &ir.meta.island_id,
        &BTreeMap::new(),
        &BTreeMap::new(),
        clock,
    )
    .expect("eval queries before toggle");
    assert_eq!(
        q_before.rows("habit_summary").unwrap()[0].get("streak_days"),
        Some(&HolmValue::Int(2))
    );
    assert_eq!(
        q_before.rows("today_status").unwrap()[0].get("today_count"),
        Some(&HolmValue::Int(0))
    );

    // First toggle -> branch else_steps -> inserts today's checkin -> streak becomes 3!
    let toggle_on = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "toggle_today_checkin",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("toggle on");
    assert!(toggle_on.succeeded);
    assert_eq!(toggle_on.toasts[0].message, "今日打卡成功！");
    let arena_on = toggle_on.resolved_arena.expect("arena on");
    match &find_nodes(&arena_on, "card_streak")[0].kind {
        FlatNodeKind::MetricCard {
            value, subtitle, ..
        } => {
            assert_eq!(value, "3 天");
            assert_eq!(subtitle.as_deref(), Some("保持节奏，今日已打卡 1 次"));
        }
        other => panic!("unexpected: {other:?}"),
    }

    // Second toggle -> branch then -> deletes today's checkin via queries.today_latest._id
    let toggle_off = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "toggle_today_checkin",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 2,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("toggle off");
    assert!(toggle_off.succeeded);
    assert_eq!(toggle_off.toasts[0].message, "已撤销今日打卡");
    let arena_off = toggle_off.resolved_arena.expect("arena off");
    match &find_nodes(&arena_off, "card_streak")[0].kind {
        FlatNodeKind::MetricCard {
            value, subtitle, ..
        } => {
            assert_eq!(value, "2 天");
            assert_eq!(subtitle.as_deref(), Some("保持节奏，今日已打卡 0 次"));
        }
        other => panic!("unexpected: {other:?}"),
    }

    // Switch habit to 晨跑 5km -> shows EmptyState
    let mut sel_args = BTreeMap::new();
    sel_args.insert("habit".to_string(), HolmValue::Text("晨跑 5km".to_string()));
    let switched = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: &ir.meta.island_id,
            action_id: "select_habit",
            active_view_id: "home",
            args: sel_args,
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 3,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .expect("select_habit");
    let switched_arena = switched.resolved_arena.expect("switched arena");
    match &find_nodes(&switched_arena, "list_checkins")[0].kind {
        FlatNodeKind::List { is_empty, .. } => assert!(*is_empty),
        other => panic!("unexpected: {other:?}"),
    }
    assert_eq!(find_nodes(&switched_arena, "empty_checkins").len(), 1);
}

#[test]
fn component_error_isolation_diff_attachment_and_default_backfill() {
    let base_ir = parse_seed(CAFFEINE_SEED);
    let mut broken_ir = base_ir.clone();
    let storage = setup_storage_with_seed(&base_ir, CAFFEINE_SEED);
    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);

    // Insert a legacy record missing `size_ml` and `note` to verify schema default backfill
    let mut legacy_payload = BTreeMap::new();
    legacy_payload.insert("drink".to_string(), serde_json::json!("冷萃"));
    legacy_payload.insert("mg".to_string(), serde_json::json!(150));
    legacy_payload.insert("taken_at".to_string(), serde_json::json!(NOW_MS));
    let stored = storage
        .insert_record(
            &base_ir.meta.island_id,
            "entry",
            1,
            legacy_payload,
            &IndexSlotBinding {
                ts_1: Some("taken_at".to_string()),
                num_1: Some("mg".to_string()),
                text_1: Some("drink".to_string()),
            },
            NOW_MS,
        )
        .expect("insert legacy record");
    let hydrated = hydrate_record(&stored, "entry", &base_ir.schema.entities["entry"])
        .expect("hydrate with defaults");
    assert_eq!(hydrated.get("size_ml"), Some(&HolmValue::Int(240)));
    assert_eq!(hydrated.get("note"), Some(&HolmValue::Text(String::new())));

    // Break ONLY card_active_mg while keeping card_today_total valid
    if let ViewNodeKind::Page { children, .. } = &mut broken_ir.views.get_mut("home").unwrap().kind
    {
        if let ViewNodeKind::MetricGrid {
            children: cards, ..
        } = &mut children[0].kind
        {
            if let ViewNodeKind::MetricCard { value, .. } = &mut cards[0].kind {
                *value = "{{queries.nonexistent_query.bad_col}}".to_string();
            }
        }
    }

    let diff = diff_ir(&base_ir, &broken_ir);
    let arena = build_resolved_arena(
        &broken_ir,
        &storage,
        &broken_ir.meta.island_id,
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        clock,
        9,
        Some(&diff),
    )
    .expect("arena still builds despite single node failure");

    let placeholders = arena.error_placeholders();
    assert_eq!(placeholders.len(), 1);
    assert_eq!(placeholders[0].1, "card_active_mg");
    assert!(find_nodes(&arena, "card_active_mg")[0]
        .diff_status
        .is_some());

    // Sibling card_today_total still renders properly
    match &find_nodes(&arena, "card_today_total")[0].kind {
        FlatNodeKind::MetricCard { value, .. } => assert_eq!(value, "150 mg"),
        other => panic!("unexpected: {other:?}"),
    }
}

#[test]
fn query_cycle_is_rejected_and_default_limit_500_applies() {
    let mut ir = parse_seed(CAFFEINE_SEED);
    let storage = setup_storage_with_seed(&ir, CAFFEINE_SEED);
    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);

    // 1. Test default limit 500 when limit is None
    let binding = holm_runtime::ir_entity_binding(&ir, "entry");
    for i in 0..505 {
        let mut p = BTreeMap::new();
        p.insert("drink".to_string(), serde_json::json!(format!("cup_{i}")));
        p.insert("mg".to_string(), serde_json::json!(50));
        p.insert("taken_at".to_string(), serde_json::json!(NOW_MS));
        storage
            .insert_record(&ir.meta.island_id, "entry", 1, p, &binding, NOW_MS)
            .expect("insert");
    }
    ir.queries.insert(
        "all_entries".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "entry".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::new(),
            compute: BTreeMap::new(),
            order_by: None,
            limit: None,
        },
    );
    let eval_res = evaluate_queries(
        &ir,
        &storage,
        &ir.meta.island_id,
        &BTreeMap::new(),
        &BTreeMap::new(),
        clock,
    )
    .expect("eval with default limit");
    assert_eq!(eval_res.rows("all_entries").unwrap().len(), 500);

    // 2. Test cyclic query detection
    ir.queries.insert(
        "cycle_a".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "entry".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::from([("v".to_string(), "count()".to_string())]),
            compute: BTreeMap::from([("x".to_string(), "queries.cycle_b.y + 1".to_string())]),
            order_by: None,
            limit: None,
        },
    );
    ir.queries.insert(
        "cycle_b".to_string(),
        QuerySpec {
            source_island_id: None,
            fallback_empty_label: None,
            entity: "entry".to_string(),
            filter: None,
            group_by: None,
            group_alias: None,
            fill_empty_buckets: None,
            aggregate: BTreeMap::from([("v".to_string(), "count()".to_string())]),
            compute: BTreeMap::from([("y".to_string(), "queries.cycle_a.x + 1".to_string())]),
            order_by: None,
            limit: None,
        },
    );
    let cycle_err = evaluate_queries(
        &ir,
        &storage,
        &ir.meta.island_id,
        &BTreeMap::new(),
        &BTreeMap::new(),
        clock,
    )
    .unwrap_err();
    assert!(matches!(cycle_err, RuntimeError::QueryCycle { .. }));

    // Ensure ViewNode unused warning doesn't exist
    let _ = ViewNode {
        id: "unused".to_string(),
        column: None,
        kind: ViewNodeKind::ActionChips {
            children: Vec::new(),
        },
        cross_filter: None,
        node_style: None,
        tone_expr: None,
    };
}

#[test]
fn desktop_column_propagation_and_menubar_snapshot_extraction() {
    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);
    let storage = HolmStorage::open_in_memory().expect("open memory storage");

    // 1. Caffeine tracker: explicit integrations.menubar_pill (inline JSON object in seed)
    let mut caffeine_ir = parse_seed(CAFFEINE_SEED);
    if let ViewNodeKind::Page { children, .. } =
        &mut caffeine_ir.views.get_mut("home").unwrap().kind
    {
        children[1].column = Some(DesktopColumn::Full);
    }
    let caffeine_json = serde_json::to_string(&caffeine_ir).unwrap();
    storage
        .create_island(
            &caffeine_ir.meta.island_id,
            &caffeine_ir.meta.name,
            &caffeine_json,
            "seed",
            clock.now_ms,
        )
        .unwrap();

    // Propagates ViewNode.column to FlatResolvedNode.desktop_column.
    let arena = build_resolved_arena(
        &caffeine_ir,
        &storage,
        &caffeine_ir.meta.island_id,
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        clock,
        7,
        None,
    )
    .unwrap();
    let quick_add = arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "sec_quick_add")
        .unwrap();
    assert_eq!(quick_add.desktop_column, Some(DesktopColumn::Full));

    execute_action(
        &caffeine_ir,
        &storage,
        ActionRequest {
            island_id: "caffeine_tracker",
            action_id: "quick_add",
            active_view_id: "home",
            args: BTreeMap::from([
                ("drink".to_string(), HolmValue::Text("冰美式".to_string())),
                ("mg".to_string(), HolmValue::Int(120)),
                ("size_ml".to_string(), HolmValue::Int(350)),
            ]),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 8,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .unwrap();

    let caffeine_snap = extract_menubar_snapshot(
        &caffeine_ir,
        &storage,
        "caffeine_tracker",
        &BTreeMap::new(),
        clock,
        9,
    )
    .unwrap();
    assert_eq!(caffeine_snap.pill_icon.as_deref(), Some("☕"));
    assert_eq!(caffeine_snap.pill_text, "120mg");
    assert_eq!(caffeine_snap.arena.snapshot_seq, 9);
    assert_eq!(
        caffeine_snap.arena.refresh_policy,
        RefreshPolicy::OnMinuteTick
    );

    // 2. Habit pulse: view_state changes selected_habit -> streak changes -> pill_text updates.
    let habit_ir = parse_seed(HABIT_SEED);
    let habit_json = serde_json::to_string(&habit_ir).unwrap();
    storage
        .create_island(
            &habit_ir.meta.island_id,
            &habit_ir.meta.name,
            &habit_json,
            "seed",
            clock.now_ms,
        )
        .unwrap();
    execute_action(
        &habit_ir,
        &storage,
        ActionRequest {
            island_id: "habit_pulse",
            action_id: "toggle_today_checkin",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::from([(
                "selected_habit".to_string(),
                HolmValue::Text("晨跑 5km".to_string()),
            )]),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 10,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .unwrap();

    let default_habit_snap = extract_menubar_snapshot(
        &habit_ir,
        &storage,
        "habit_pulse",
        &BTreeMap::new(),
        clock,
        11,
    )
    .unwrap();
    assert_eq!(default_habit_snap.pill_icon.as_deref(), Some("🔥"));
    assert_eq!(default_habit_snap.pill_text, "0天");

    let run_habit_snap = extract_menubar_snapshot(
        &habit_ir,
        &storage,
        "habit_pulse",
        &BTreeMap::from([(
            "selected_habit".to_string(),
            HolmValue::Text("晨跑 5km".to_string()),
        )]),
        clock,
        12,
    )
    .unwrap();
    assert_eq!(run_habit_snap.pill_icon.as_deref(), Some("🔥"));
    assert_eq!(run_habit_snap.pill_text, "1天");

    // 3. Daily ledger: no integrations -> falls back to first MetricCard in pre-order (`¥...`), pill_icon = None.
    let ledger_ir = parse_seed(LEDGER_SEED);
    let ledger_json = serde_json::to_string(&ledger_ir).unwrap();
    storage
        .create_island(
            &ledger_ir.meta.island_id,
            &ledger_ir.meta.name,
            &ledger_json,
            "seed",
            clock.now_ms,
        )
        .unwrap();
    let ledger_snap = extract_menubar_snapshot(
        &ledger_ir,
        &storage,
        "daily_ledger",
        &BTreeMap::new(),
        clock,
        13,
    )
    .unwrap();
    assert_eq!(ledger_snap.pill_icon, None);
    assert_eq!(ledger_snap.sf_symbol, "yensign.circle.fill");
    assert!(ledger_snap.pill_text.starts_with('¥'));

    // 4. Fallback compaction & >18 char truncation preserving trailing unit, plus JSON string integrations & broken template fallback.
    let mut custom_ir = caffeine_ir.clone();
    // Broken template -> falls back to first MetricCard compacted ("120mg") with pill_icon = None.
    custom_ir.integrations = Some(
        r#"{"menubar_pill":{"icon":"☕","template":"{{queries.missing_q.val}}"}}"#.to_string(),
    );
    let broken_tmpl_snap = extract_menubar_snapshot(
        &custom_ir,
        &storage,
        "caffeine_tracker",
        &BTreeMap::new(),
        clock,
        14,
    )
    .unwrap();
    assert_eq!(broken_tmpl_snap.pill_icon, None);
    assert_eq!(broken_tmpl_snap.pill_text, "120mg");

    // Overlong MetricCard value with unit -> truncated to <= 18 chars keeping trailing "mg".
    custom_ir.integrations = None;
    if let ViewNodeKind::Page { children, .. } = &mut custom_ir.views.get_mut("home").unwrap().kind
    {
        if let ViewNodeKind::MetricGrid {
            children: cards, ..
        } = &mut children[0].kind
        {
            if let ViewNodeKind::MetricCard { value, .. } = &mut cards[0].kind {
                *value = "12345678901234567890 mg".to_string();
            }
        }
    }
    let truncated_snap = extract_menubar_snapshot(
        &custom_ir,
        &storage,
        "caffeine_tracker",
        &BTreeMap::new(),
        clock,
        15,
    )
    .unwrap();
    assert_eq!(truncated_snap.pill_icon, None);
    assert_eq!(truncated_snap.pill_text.chars().count(), 18);
    assert!(truncated_snap.pill_text.ends_with("…mg"));

    // No MetricCard -> falls back to ir.meta.name.
    if let ViewNodeKind::Page { children, .. } = &mut custom_ir.views.get_mut("home").unwrap().kind
    {
        children.retain(|n| n.id != "today_metrics");
    }
    let name_fallback_snap = extract_menubar_snapshot(
        &custom_ir,
        &storage,
        "caffeine_tracker",
        &BTreeMap::new(),
        clock,
        16,
    )
    .unwrap();
    assert_eq!(name_fallback_snap.pill_icon, None);
    assert_eq!(name_fallback_snap.pill_text, custom_ir.meta.name);
}

#[test]
fn action_outcome_reports_exact_inserted_records_and_had_delete() {
    let storage = HolmStorage::open_in_memory().unwrap();
    let seed_json = include_str!("../../../seeds/caffeine_tracker.json");
    let ir: IslandIr = serde_json::from_str(seed_json).unwrap();
    storage
        .create_island("caffeine_tracker", &ir.meta.name, seed_json, "seed", 1_000)
        .unwrap();

    let clock = EvalClock::new(1_700_000_000_000, 0);
    let mut args = BTreeMap::new();
    args.insert("drink".to_string(), HolmValue::Text("Espresso".to_string()));
    args.insert("mg".to_string(), HolmValue::Int(65));
    args.insert("size_ml".to_string(), HolmValue::Int(30));

    let insert_outcome = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: "caffeine_tracker",
            action_id: "quick_add",
            active_view_id: "home",
            args,
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .unwrap();
    assert!(insert_outcome.succeeded);
    assert!(insert_outcome.mutated);
    assert!(!insert_outcome.had_delete);
    assert_eq!(insert_outcome.inserted_records.len(), 1);
    let created = &insert_outcome.inserted_records[0];
    assert_eq!(created.entity_id, "entry");
    assert!(!created.record_id.is_empty());

    // Delete action must set had_delete = true and leave inserted_records empty.
    let mut del_args = BTreeMap::new();
    del_args.insert(
        "record_id".to_string(),
        HolmValue::Text(created.record_id.clone()),
    );
    let del_outcome = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: "caffeine_tracker",
            action_id: "delete_entry",
            active_view_id: "home",
            args: del_args,
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 2,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .unwrap();
    assert!(del_outcome.succeeded);
    assert!(del_outcome.mutated);
    assert!(del_outcome.had_delete);
    assert!(del_outcome.inserted_records.is_empty());
}

#[test]
fn end_to_end_crud_form_blank_optional_string_number_quick_add_undo_delete_island() {
    let ir_json = serde_json::json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "crud_e2e_island",
            "name": "记账测试",
            "icon": "creditcard.fill",
            "accent": "teal"
        },
        "schema": {
            "entities": {
                "expense": {
                    "fields": {
                        "title": { "field_type": "text", "required": true, "default": "" },
                        "amount": { "field_type": "number", "required": true, "min": 1, "default": 1 },
                        "category": { "field_type": "enum", "required": true, "enum_values": ["food", "transit"], "default": "food" },
                        "note": { "field_type": "text", "required": false, "default": "" }
                    }
                }
            }
        },
        "state": {
            "filter_category": { "field_type": "text", "default": "all" }
        },
        "queries": {
            "filtered": {
                "entity": "expense",
                "filter": "state.filter_category == 'all' || item.category == state.filter_category"
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "主页",
                "children": []
            }
        },
        "actions": {
            "create_expense": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "expense",
                        "data": {
                            "title": "form.title",
                            "amount": "form.amount",
                            "category": "form.category",
                            "note": "coalesce(form.note, '')"
                        }
                    }
                ]
            },
            "edit_expense": {
                "steps": [
                    {
                        "op": "update_record",
                        "entity": "expense",
                        "record_id": "params.record_id",
                        "data": {
                            "title": "form.title",
                            "amount": "form.amount"
                        }
                    }
                ]
            },
            "quick_coffee": {
                "steps": [
                    {
                        "op": "insert_record",
                        "entity": "expense",
                        "data": {
                            "title": "'咖啡'",
                            "amount": "28",
                            "category": "'food'"
                        }
                    }
                ]
            },
            "delete_expense": {
                "steps": [
                    {
                        "op": "delete_record",
                        "entity": "expense",
                        "record_id": "args.record_id"
                    }
                ]
            }
        }
    });
    let ir: IslandIr = serde_json::from_value(ir_json.clone()).expect("valid CRUD IR");
    let storage = HolmStorage::open_in_memory().unwrap();
    storage
        .create_island(
            &ir.meta.island_id,
            &ir.meta.name,
            &serde_json::to_string(&ir).unwrap(),
            "init",
            NOW_MS,
        )
        .unwrap();
    let clock = EvalClock::new(NOW_MS, TZ_OFFSET_SECS);

    // 1. Form create with stringified number "1" and optional `note` omitted.
    let mut create_draft = BTreeMap::new();
    create_draft.insert("title".to_string(), HolmValue::Text("午餐".to_string()));
    create_draft.insert("amount".to_string(), HolmValue::Text("1".to_string()));
    create_draft.insert("category".to_string(), HolmValue::Text("food".to_string()));
    let created = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: "crud_e2e_island",
            action_id: "create_expense",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: create_draft,
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 1,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .unwrap();
    assert!(created.succeeded && created.field_errors.is_empty());
    assert_eq!(created.inserted_records.len(), 1);
    let rec_id = created.inserted_records[0].record_id.clone();

    // 2. Verify record persisted in DB.
    let rows = storage
        .list_records("crud_e2e_island", "expense", None)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].payload["title"], serde_json::json!("午餐"));
    assert_eq!(rows[0].payload["amount"], serde_json::json!(1));

    // 3. Edit and save.
    let mut edit_draft = BTreeMap::new();
    edit_draft.insert("title".to_string(), HolmValue::Text("商务午餐".to_string()));
    edit_draft.insert("amount".to_string(), HolmValue::Text("32.5".to_string()));
    let mut edit_params = BTreeMap::new();
    edit_params.insert("record_id".to_string(), HolmValue::Text(rec_id.clone()));
    let edited = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: "crud_e2e_island",
            action_id: "edit_expense",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: edit_draft,
            view_state: BTreeMap::new(),
            route_params: edit_params,
            clock,
            snapshot_seq: 2,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .unwrap();
    assert!(edited.succeeded && edited.mutated);

    // 4. Quick-add + exact undo via inserted_records + soft_delete_record.
    let quick = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: "crud_e2e_island",
            action_id: "quick_coffee",
            active_view_id: "home",
            args: BTreeMap::new(),
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 3,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .unwrap();
    assert_eq!(quick.inserted_records.len(), 1);
    let quick_ref = &quick.inserted_records[0];
    assert_eq!(
        storage
            .list_records("crud_e2e_island", "expense", None)
            .unwrap()
            .len(),
        2
    );

    // Filter state check: transit has 0, food has 2.
    let mut transit_state = BTreeMap::new();
    transit_state.insert(
        "filter_category".to_string(),
        HolmValue::Text("transit".to_string()),
    );
    let q_transit = evaluate_queries(
        &ir,
        &storage,
        "crud_e2e_island",
        &transit_state,
        &BTreeMap::new(),
        clock,
    )
    .unwrap();
    assert_eq!(q_transit.rows("filtered").unwrap().len(), 0);

    // Exact undo deletes only quick_coffee.
    storage
        .soft_delete_record(
            "crud_e2e_island",
            &quick_ref.entity_id,
            &quick_ref.record_id,
            NOW_MS + 10,
        )
        .unwrap();
    let remaining = storage
        .list_records("crud_e2e_island", "expense", None)
        .unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].record_id, rec_id);

    // 5. Delete remaining record via action, then delete island atomically.
    let mut del_args = BTreeMap::new();
    del_args.insert("record_id".to_string(), HolmValue::Text(rec_id));
    let deleted = execute_action(
        &ir,
        &storage,
        ActionRequest {
            island_id: "crud_e2e_island",
            action_id: "delete_expense",
            active_view_id: "home",
            args: del_args,
            form_draft: BTreeMap::new(),
            view_state: BTreeMap::new(),
            route_params: BTreeMap::new(),
            clock,
            snapshot_seq: 4,
            dry_run: false,
            cross_island_depth: 0,
        },
    )
    .unwrap();
    assert!(deleted.succeeded && deleted.had_delete);
    assert_eq!(
        storage
            .list_records("crud_e2e_island", "expense", None)
            .unwrap()
            .len(),
        0
    );

    storage
        .delete_island("crud_e2e_island", NOW_MS + 20)
        .unwrap();
    assert!(storage.list_islands().unwrap().is_empty());
}
