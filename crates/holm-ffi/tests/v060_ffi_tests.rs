//! Holm v0.6.0 end-to-end UniFFI integration tests:
//! - SQLite v8 schema migration & island delete cascade across v8 tables
//! - Hard-isolated read-only routine tool dispatch
//! - `prepare_pin_mini_widget` -> `confirm_agent_sandbox_preview` round-trip
//! - Today Space pin CRUD & multi-island aggregation
//! - Morphological tokens & IR v1.0 flat node payloads over FFI

use std::collections::HashMap;

use holm_ffi::{
    FfiAgentToolContext, FfiFlatNodeKind, FfiThemeBanner, FfiThemeChartGeometry, FfiThemeDensity,
    FfiThemeDividerStyle, FfiThemeElevationModel, FfiThemeProgressStyle, FfiThemeSpec,
    FfiThemeStyle, FfiThemeSurface, FfiThemeTypography, FfiUpsertAgentRoutineInput, HolmEngine,
};
use holm_storage::{HolmStorage, NewAgentRoutineRun, UpsertAgentRoutine};

const CAFFEINE_SEED: &str = include_str!("../../../seeds/caffeine_tracker.json");
const HABIT_SEED: &str = include_str!("../../../seeds/habit_pulse.json");
const NOW_MS: i64 = 1_797_818_400_000;
const TZ_OFFSET_SECS: i32 = 28_800;

fn sample_ctx(island_id: Option<String>) -> FfiAgentToolContext {
    FfiAgentToolContext {
        active_island_id: island_id,
        focused_node_id: None,
        focused_record_id: None,
        attached_image_ref: None,
        allowed_export_roots: vec![],
        session_id: None,
        now_ms: NOW_MS,
        tz_offset_secs: TZ_OFFSET_SECS,
        locale: "zh-Hans".to_string(),
        run_mutation_count: 0,
        platform_uses_file_picker: true,
    }
}

#[test]
fn v8_migration_and_delete_island_cascade() {
    let dir = std::env::temp_dir().join(format!("holm-v060-ffi-v8-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let db_path = dir.join("holm.db");
    let db_str = db_path.to_string_lossy().to_string();

    let engine = HolmEngine::open(db_str.clone()).expect("open v8 db");
    let coffee_id = engine
        .install_seed_if_empty(CAFFEINE_SEED.to_string())
        .expect("seed coffee");
    let habit_id = engine
        .install_seed_if_empty(HABIT_SEED.to_string())
        .expect("seed habit");

    let routine = engine
        .upsert_agent_routine(FfiUpsertAgentRoutineInput {
            routine_id: "r_morning_coffee".to_string(),
            island_id: Some(coffee_id.clone()),
            title: "晨间咖啡简报".to_string(),
            prompt_text: "看看今天咖啡因摄入".to_string(),
            trigger_kind: "schedule".to_string(),
            trigger_json: r#"{"hour":9,"minute":0}"#.to_string(),
            cooldown_bucket: "day".to_string(),
            enabled: true,
        })
        .expect("upsert routine");
    assert!(
        routine.read_only,
        "routines must always be forced read_only"
    );

    engine
        .upsert_today_space_pin(coffee_id.clone(), 0, "2".to_string(), true)
        .expect("pin coffee");
    engine
        .upsert_today_space_pin(habit_id.clone(), 1, "1".to_string(), false)
        .expect("pin habit");
    assert_eq!(engine.list_today_space_pins().expect("list pins").len(), 2);

    // Insert a routine run directly via storage to verify cascade delete on delete_island.
    {
        let storage = HolmStorage::open(&db_path).expect("open storage");
        storage
            .upsert_agent_routine(&UpsertAgentRoutine {
                routine_id: "r_morning_coffee",
                island_id: Some(&coffee_id),
                title: "晨间咖啡简报",
                prompt_text: "看看今天咖啡因摄入",
                trigger_kind: "schedule",
                trigger_json: r#"{"hour":9,"minute":0}"#,
                cooldown_bucket: "day",
                enabled: true,
                now_ms: NOW_MS,
            })
            .expect("ensure routine");
        storage
            .insert_agent_routine_run(&NewAgentRoutineRun {
                run_id: "run_coffee_1",
                routine_id: "r_morning_coffee",
                island_id: Some(&coffee_id),
                dedup_key: "dedup_coffee_1",
                status: "unread",
                title: "今日总结",
                summary_markdown: "已摄入 1 杯",
                widget_json: None,
                engine_mode: "offline_template",
                created_at: NOW_MS,
            })
            .expect("insert run");
    }

    // Deleting coffee island must cascade its routine, run, and Today Space pin without touching habit.
    engine
        .delete_island(coffee_id.clone(), NOW_MS + 100)
        .expect("delete coffee island");

    let pins = engine
        .list_today_space_pins()
        .expect("list pins after delete");
    assert_eq!(pins.len(), 1);
    assert_eq!(pins[0].island_id, habit_id);

    let routines = engine
        .list_agent_routines(Some(coffee_id.clone()), false)
        .expect("list routines after delete");
    assert!(routines.is_empty());

    let runs = engine
        .list_agent_routine_runs(None, 20)
        .expect("list runs after delete");
    assert!(
        runs.iter()
            .all(|r| r.island_id.as_deref() != Some(&coffee_id)),
        "deleted island's routine runs must be cascaded"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn readonly_routine_tool_dispatch_is_hard_isolated() {
    let engine = HolmEngine::open_in_memory().expect("open engine");
    let coffee_id = engine
        .install_seed_if_empty(CAFFEINE_SEED.to_string())
        .expect("seed coffee");
    let ctx = sample_ctx(Some(coffee_id));

    for forbidden in [
        "add_record",
        "update_record",
        "delete_record",
        "create_todo",
        "patch_island",
        "set_theme",
        "export_html",
        "sync_markdown",
    ] {
        let out = engine
            .dispatch_readonly_routine_tool_call(ctx.clone(), forbidden.to_string(), "{}".into())
            .expect("dispatch forbidden");
        assert!(!out.ok, "routine must block mutating tool '{forbidden}'");
        assert_eq!(
            out.error_code.as_deref(),
            Some("routine_tool_forbidden"),
            "unexpected error code for '{forbidden}'"
        );
    }

    let ok_out = engine
        .dispatch_readonly_routine_tool_call(ctx, "list_islands".to_string(), "{}".into())
        .expect("dispatch list_islands");
    assert!(ok_out.ok);
    assert!(ok_out.payload_json.contains("caffeine_tracker"));
}

#[test]
fn pin_mini_widget_roundtrip_via_sandbox_preview() {
    let engine = HolmEngine::open_in_memory().expect("open engine");
    let coffee_id = engine
        .install_seed_if_empty(CAFFEINE_SEED.to_string())
        .expect("seed coffee");

    let before_revs = engine
        .list_revisions(coffee_id.clone())
        .expect("list revisions before")
        .len();

    let payload = serde_json::json!({
        "widget_kind": "metric_card",
        "target_island_id": coffee_id,
        "title": "咖啡因上限提醒",
        "preview_node": {
            "id": "pin_preview_card",
            "type": "metric_card",
            "label": "今日余量",
            "value": "400"
        },
        "pin_node": {
            "id": "pin_home_card",
            "type": "metric_card",
            "label": "今日余量",
            "value": "400"
        }
    });

    let prepared = engine
        .prepare_pin_mini_widget(
            coffee_id.clone(),
            payload.to_string(),
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("prepare_pin_mini_widget");
    assert!(prepared.ok);
    let preview_id = prepared.preview_id.expect("preview_id returned");

    // Preparing must NOT mutate SQLite.
    assert_eq!(
        engine
            .list_revisions(coffee_id.clone())
            .expect("list revisions mid")
            .len(),
        before_revs
    );

    let committed = engine
        .confirm_agent_sandbox_preview(preview_id, NOW_MS + 1_000)
        .expect("confirm pin widget preview");
    assert_eq!(committed.island_id, coffee_id);
    assert!(!committed.is_create);
    assert_eq!(
        engine
            .list_revisions(coffee_id.clone())
            .expect("list revisions after")
            .len(),
        before_revs + 1
    );

    let snap = engine
        .load_island_snapshot(
            coffee_id,
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            2,
            NOW_MS + 2_000,
            TZ_OFFSET_SECS,
        )
        .expect("load snapshot after pin");
    assert!(snap
        .arena
        .nodes
        .iter()
        .any(|n| n.ir_node_id == "pin_home_card"));
}

#[test]
fn today_space_aggregation_and_morphology_theme_roundtrip() {
    let engine = HolmEngine::open_in_memory().expect("open engine");
    let coffee_id = engine
        .install_seed_if_empty(CAFFEINE_SEED.to_string())
        .expect("seed coffee");
    let habit_id = engine
        .install_seed_if_empty(HABIT_SEED.to_string())
        .expect("seed habit");

    engine
        .set_island_theme(
            coffee_id.clone(),
            FfiThemeSpec {
                style: FfiThemeStyle::BotanicalZen,
                accent: Some("emerald".to_string()),
                surface: FfiThemeSurface::Textured,
                typography: FfiThemeTypography::Serif,
                density: FfiThemeDensity::Comfortable,
                banner: FfiThemeBanner::Wash,
                progress_style: FfiThemeProgressStyle::InkBrush,
                divider_style: FfiThemeDividerStyle::Spacer,
                chart_geometry: FfiThemeChartGeometry::Smooth,
                elevation_model: FfiThemeElevationModel::SoftShadow,
            },
            NOW_MS,
        )
        .expect("set theme with morphology");

    engine
        .upsert_today_space_pin(habit_id.clone(), 0, "1".to_string(), true)
        .expect("pin habit first");
    engine
        .upsert_today_space_pin(coffee_id.clone(), 1, "2".to_string(), true)
        .expect("pin coffee second");

    let pins = engine.list_today_space_pins().expect("list today pins");
    assert_eq!(pins.len(), 2);
    assert_eq!(pins[0].island_id, habit_id);
    assert_eq!(pins[1].island_id, coffee_id);
    assert_eq!(pins[1].tile_span, "2");
    assert!(pins[1].show_live_vector);

    let snap = engine
        .load_island_snapshot(
            coffee_id.clone(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            1,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load coffee snapshot");
    let theme = snap.arena.theme.expect("theme present");
    assert_eq!(theme.progress_style, FfiThemeProgressStyle::InkBrush);
    assert_eq!(theme.divider_style, FfiThemeDividerStyle::Spacer);
    assert_eq!(theme.chart_geometry, FfiThemeChartGeometry::Smooth);
    assert_eq!(theme.elevation_model, FfiThemeElevationModel::SoftShadow);
    assert!(matches!(
        snap.arena.nodes[snap.arena.root_index as usize].kind,
        FfiFlatNodeKind::Page { .. }
    ));

    assert!(engine
        .remove_today_space_pin(habit_id)
        .expect("remove habit pin"));
    assert_eq!(
        engine
            .list_today_space_pins()
            .expect("remaining pins")
            .len(),
        1
    );
}

#[test]
fn live_vector_evaluates_real_expressions_and_routine_reminders_have_unique_ids() {
    use holm_runtime::reminders::compute_reminder_schedule;
    use holm_storage::{HolmStorage, UpsertAgentRoutine};

    let dir = std::env::temp_dir().join(format!("holm-v060-ffi-rem-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let db_path = dir.join("holm.db");
    let storage = HolmStorage::open(&db_path).expect("open storage");
    storage
        .upsert_agent_routine(&UpsertAgentRoutine {
            routine_id: "r_daily_check",
            island_id: None,
            title: "每日盘点",
            prompt_text: "盘点今日状态",
            trigger_kind: "schedule",
            trigger_json: r#"{"hour":9,"minute":0}"#,
            cooldown_bucket: "day",
            enabled: true,
            now_ms: NOW_MS,
        })
        .expect("upsert routine");
    let scheduled = compute_reminder_schedule(&storage, NOW_MS, TZ_OFFSET_SECS, 3)
        .expect("compute scheduled notifications");
    let routine_ids: Vec<&str> = scheduled
        .iter()
        .filter(|n| n.identifier.starts_with("holm.rem.routine.r_daily_check."))
        .map(|n| n.identifier.as_str())
        .collect();
    assert!(
        routine_ids.len() >= 2,
        "expected multiple daily occurrences, got {routine_ids:?}"
    );
    let unique: std::collections::BTreeSet<&str> = routine_ids.iter().copied().collect();
    assert_eq!(
        unique.len(),
        routine_ids.len(),
        "routine reminder identifiers must be unique per occurrence bucket"
    );

    // Verify LiveVector evaluates real expressions instead of hardcoded 0.0 / 100.0.
    let engine = HolmEngine::open_in_memory().expect("open engine");
    let mut ir: serde_json::Value =
        serde_json::from_str(CAFFEINE_SEED).expect("parse caffeine seed");
    ir["views"]["home"]["children"]
        .as_array_mut()
        .expect("children array")
        .push(serde_json::json!({
            "id": "live_orb_test",
            "type": "living_scene",
            "scene_kind": "live_vector",
            "vector_preset": "budget_orb",
            "value_expr": "300",
            "max_expr": "400",
            "title": "今日预算球"
        }));
    let island_id = engine
        .install_seed_if_empty(ir.to_string())
        .expect("install seed with live_vector");
    let snap = engine
        .load_island_snapshot(
            island_id,
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            1,
            NOW_MS,
            TZ_OFFSET_SECS,
        )
        .expect("load snapshot");
    let node = snap
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "live_orb_test")
        .expect("live_orb_test node present");
    match &node.kind {
        holm_ffi::FfiFlatNodeKind::LivingScene { vector_frame, .. } => {
            let vf = vector_frame.as_ref().expect("vector_frame computed");
            assert!(
                (vf.ratio - 0.75).abs() < 1e-6,
                "expected ratio 0.75, got {}",
                vf.ratio
            );
        }
        other => panic!("expected LivingScene, got {other:?}"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}
