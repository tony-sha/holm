use std::collections::HashMap;

use holm_ffi::{FfiActionRequest, FfiFlatNodeKind, FfiHolmValue, HolmEngine};

#[test]
fn ffi_life_lab_visual_plot_exposes_points_bands_ref_lines_and_annotations() {
    let engine = HolmEngine::open_in_memory().expect("open in-memory HolmEngine");
    let seed_json = include_str!("../../../seeds/life_lab.json").to_string();
    engine
        .install_seed_if_empty(seed_json)
        .expect("install life_lab seed");

    let base_ms: i64 = 1_797_480_000_000;
    let tz_secs: i32 = 8 * 3600;

    // Empty snapshot must still resolve cleanly with zero errors.
    let empty_snap = engine
        .load_island_snapshot(
            "life_lab".to_string(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            1,
            base_ms,
            tz_secs,
        )
        .expect("empty life_lab snapshot");
    let empty_max = empty_snap.arena.nodes.iter().find_map(|n| {
        if n.ir_node_id == "ll_card_peak" {
            if let FfiFlatNodeKind::MetricCard { value, .. } = &n.kind {
                return Some(value.clone());
            }
        }
        None
    });
    assert_eq!(empty_max.as_deref(), Some("0 分钟"));

    // Insert 7 realistic records via real FFI execute_action.
    for (day, mins, adhered, feeling) in [
        (1_i64, 25_i64, false, "tired"),
        (2, 35, false, "steady"),
        (3, 45, true, "steady"),
        (4, 52, true, "energized"),
        (5, 48, true, "steady"),
        (6, 60, true, "energized"),
        (7, 50, true, "steady"),
    ] {
        let mut form_draft = HashMap::new();
        form_draft.insert("day_num".to_string(), FfiHolmValue::Int { value: day });
        form_draft.insert("metric_val".to_string(), FfiHolmValue::Int { value: mins });
        form_draft.insert("adhered".to_string(), FfiHolmValue::Bool { value: adhered });
        form_draft.insert(
            "feeling".to_string(),
            FfiHolmValue::Text {
                value: feeling.to_string(),
            },
        );
        form_draft.insert(
            "logged_at".to_string(),
            FfiHolmValue::TimestampMs {
                value: base_ms + day * 86_400_000,
            },
        );
        form_draft.insert(
            "note".to_string(),
            FfiHolmValue::Text {
                value: format!("day {day}"),
            },
        );
        let outcome = engine
            .execute_action(FfiActionRequest {
                island_id: "life_lab".to_string(),
                action_id: "create_log".to_string(),
                active_view_id: "create_log".to_string(),
                args: HashMap::new(),
                form_draft,
                view_state: HashMap::new(),
                route_params: HashMap::new(),
                snapshot_seq: day as u64 + 1,
                now_ms: base_ms,
                tz_offset_secs: tz_secs,
            })
            .expect("execute create_log");
        assert!(
            outcome.succeeded,
            "create_log failed: {:?}",
            outcome.field_errors
        );
    }

    let snap = engine
        .load_island_snapshot(
            "life_lab".to_string(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            20,
            base_ms,
            tz_secs,
        )
        .expect("load populated life_lab snapshot");

    let plot_node = snap
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "ll_visual_band")
        .expect("missing ll_visual_band node");

    match &plot_node.kind {
        FfiFlatNodeKind::VisualPlot {
            points,
            band_ranges,
            reference_lines,
            annotations,
            ..
        } => {
            assert_eq!(points.len(), 7);
            assert_eq!(band_ranges.len(), 7);
            assert!(band_ranges
                .iter()
                .all(|b| b.low <= b.high && b.high > b.low));
            assert!(reference_lines
                .iter()
                .any(|r| (r.value - 45.0).abs() < 1e-6));
            assert!(!annotations.is_empty());
        }
        other => panic!("expected VisualPlot, got {other:?}"),
    }
}

#[test]
fn ffi_classic_three_islands_live_vector_and_pebble_jar_real_data() {
    let engine = HolmEngine::open_in_memory().expect("open in-memory HolmEngine");
    let base_ms: i64 = 1_797_480_000_000;
    let tz_secs: i32 = 8 * 3600;

    for seed in [
        include_str!("../../../seeds/caffeine_tracker.json"),
        include_str!("../../../seeds/daily_ledger.json"),
        include_str!("../../../seeds/habit_pulse.json"),
    ] {
        engine
            .install_seed_if_empty(seed.to_string())
            .expect("install classic seed");
    }

    // 1. caffeine_tracker: insert 200mg coffee -> liquid_cup ratio > 0, no {{...}} leak.
    let mut caf_form = HashMap::new();
    caf_form.insert(
        "drink".to_string(),
        FfiHolmValue::Text {
            value: "Iced Americano".to_string(),
        },
    );
    caf_form.insert("mg".to_string(), FfiHolmValue::Float { value: 200.0 });
    caf_form.insert("size_ml".to_string(), FfiHolmValue::Float { value: 350.0 });
    caf_form.insert(
        "taken_at".to_string(),
        FfiHolmValue::TimestampMs { value: base_ms },
    );
    let caf_res = engine
        .execute_action(FfiActionRequest {
            island_id: "caffeine_tracker".to_string(),
            action_id: "create_entry".to_string(),
            active_view_id: "home".to_string(),
            args: HashMap::new(),
            form_draft: caf_form,
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 1,
            now_ms: base_ms,
            tz_offset_secs: tz_secs,
        })
        .expect("caffeine create_entry");
    assert!(caf_res.succeeded, "{:?}", caf_res.field_errors);

    let caf_snap = engine
        .load_island_snapshot(
            "caffeine_tracker".to_string(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            2,
            base_ms,
            tz_secs,
        )
        .expect("caffeine snapshot");
    let caf_scene = caf_snap
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "scene_liquid_cup")
        .expect("missing scene_liquid_cup");
    match &caf_scene.kind {
        FfiFlatNodeKind::LivingScene {
            vector_frame,
            caption,
            title,
            ..
        } => {
            let vf = vector_frame.as_ref().expect("expected vector_frame");
            assert_eq!(vf.preset, holm_ffi::FfiLiveVectorPreset::LiquidCup);
            assert!(
                vf.value >= 199.0,
                "expected active_mg >= 199, got {}",
                vf.value
            );
            assert!(vf.max_value > 0.0);
            assert!(vf.ratio > 0.0 && vf.ratio <= 1.0);
            assert!(!title.as_deref().unwrap_or("").contains("{{"));
            assert!(!caption.as_deref().unwrap_or("").contains("{{"));
        }
        other => panic!("expected LivingScene, got {other:?}"),
    }

    // 2. daily_ledger: insert 600 expense -> budget_orb ratio > 0, {{state.monthly_budget}} resolved.
    let mut led_form = HashMap::new();
    led_form.insert(
        "title".to_string(),
        FfiHolmValue::Text {
            value: "Groceries".to_string(),
        },
    );
    led_form.insert("amount".to_string(), FfiHolmValue::Float { value: 600.0 });
    led_form.insert(
        "kind".to_string(),
        FfiHolmValue::Text {
            value: "expense".to_string(),
        },
    );
    led_form.insert(
        "category".to_string(),
        FfiHolmValue::Text {
            value: "餐饮".to_string(),
        },
    );
    led_form.insert(
        "occurred_at".to_string(),
        FfiHolmValue::TimestampMs { value: base_ms },
    );
    let led_res = engine
        .execute_action(FfiActionRequest {
            island_id: "daily_ledger".to_string(),
            action_id: "create_tx".to_string(),
            active_view_id: "create_tx".to_string(),
            args: HashMap::new(),
            form_draft: led_form,
            view_state: HashMap::new(),
            route_params: HashMap::new(),
            snapshot_seq: 3,
            now_ms: base_ms,
            tz_offset_secs: tz_secs,
        })
        .expect("ledger create_tx");
    assert!(led_res.succeeded, "{:?}", led_res.field_errors);

    let led_snap = engine
        .load_island_snapshot(
            "daily_ledger".to_string(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            4,
            base_ms,
            tz_secs,
        )
        .expect("ledger snapshot");
    let led_scene = led_snap
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "scene_budget_orb")
        .expect("missing scene_budget_orb");
    match &led_scene.kind {
        FfiFlatNodeKind::LivingScene {
            vector_frame,
            caption,
            title,
            ..
        } => {
            let vf = vector_frame.as_ref().expect("expected vector_frame");
            assert_eq!(vf.preset, holm_ffi::FfiLiveVectorPreset::BudgetOrb);
            assert!(
                vf.value >= 599.0,
                "expected expense >= 599, got {}",
                vf.value
            );
            assert!(vf.max_value > 0.0);
            assert!(vf.ratio > 0.0);
            assert!(!title.as_deref().unwrap_or("").contains("{{"));
            let cap = caption.as_deref().unwrap_or("");
            assert!(!cap.contains("{{"), "template leak in caption: {cap}");
            assert!(
                cap.contains("¥"),
                "expected resolved currency caption, got: {cap}"
            );
        }
        other => panic!("expected LivingScene, got {other:?}"),
    }

    // 3. habit_pulse: insert 14 checkins across consecutive days -> PebbleJar has 14 pebbles & sprout_pot stage > 0.
    let habits = ["力量训练", "慢跑", "阅读", "冥想"];
    for i in 0..14_i64 {
        let mut hab_form = HashMap::new();
        hab_form.insert(
            "habit".to_string(),
            FfiHolmValue::Text {
                value: habits[(i as usize) % habits.len()].to_string(),
            },
        );
        hab_form.insert(
            "duration_min".to_string(),
            FfiHolmValue::Int { value: 25 + i },
        );
        hab_form.insert(
            "checked_at".to_string(),
            FfiHolmValue::TimestampMs {
                value: base_ms - i * 86_400_000,
            },
        );
        let hab_res = engine
            .execute_action(FfiActionRequest {
                island_id: "habit_pulse".to_string(),
                action_id: "create_checkin".to_string(),
                active_view_id: "create_checkin".to_string(),
                args: HashMap::new(),
                form_draft: hab_form,
                view_state: HashMap::new(),
                route_params: HashMap::new(),
                snapshot_seq: 10 + i as u64,
                now_ms: base_ms,
                tz_offset_secs: tz_secs,
            })
            .expect("habit create_checkin");
        assert!(hab_res.succeeded, "{:?}", hab_res.field_errors);
    }

    let hab_snap = engine
        .load_island_snapshot(
            "habit_pulse".to_string(),
            "home".to_string(),
            HashMap::new(),
            HashMap::new(),
            30,
            base_ms,
            tz_secs,
        )
        .expect("habit snapshot");

    let sprout_scene = hab_snap
        .arena
        .nodes
        .iter()
        .find(|n| n.ir_node_id == "scene_sprout_pot")
        .expect("missing scene_sprout_pot");
    match &sprout_scene.kind {
        FfiFlatNodeKind::LivingScene { vector_frame, .. } => {
            let vf = vector_frame.as_ref().expect("expected vector_frame");
            assert_eq!(vf.preset, holm_ffi::FfiLiveVectorPreset::SproutPot);
            assert!(vf.value >= 1.0, "expected streak >= 1, got {}", vf.value);
            assert!(vf.stage >= 1);
            assert!(vf.ratio > 0.0);
        }
        other => panic!("expected LivingScene, got {other:?}"),
    }

    let jar_node = hab_snap
        .arena
        .nodes
        .iter()
        .find(|n| n.kind_is_pebble_jar())
        .expect("missing PebbleJar node");
    match &jar_node.kind {
        FfiFlatNodeKind::PebbleJar {
            pebbles,
            overflow_count,
            ..
        } => {
            assert_eq!(pebbles.len(), 14, "expected 14 real settled pebbles");
            assert_eq!(*overflow_count, 0);
            assert!(pebbles.iter().all(|p| !p.label.is_empty()));
            assert!(pebbles
                .iter()
                .all(|p| p.x.is_finite() && p.y.is_finite() && p.radius > 0.0));
        }
        other => panic!("expected PebbleJar, got {other:?}"),
    }
}

trait NodeKindExt {
    fn kind_is_pebble_jar(&self) -> bool;
}

impl NodeKindExt for holm_ffi::FfiFlatResolvedNode {
    fn kind_is_pebble_jar(&self) -> bool {
        matches!(self.kind, FfiFlatNodeKind::PebbleJar { .. })
    }
}
