use std::collections::BTreeMap;
use std::path::PathBuf;

use holm_ir::{
    ActionStep, IslandIr, QuerySpec, ReminderRule, ReminderSpec, ThemeBanner, ThemeDensity,
    ThemeSpec, ThemeStyle, ThemeSurface, ThemeTypography, ThresholdOperator, IR_VERSION_V0_5,
};
use serde_json::{json, Value};

fn load_seed_raw(name: &str) -> String {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let seed_path = manifest_dir.join("tests/fixtures/ir_v10_freeze").join(name);
    std::fs::read_to_string(&seed_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", seed_path.display()))
}

#[test]
fn all_seeds_deserialize_with_v030_defaults_and_omit_new_keys_on_serialize() {
    for seed in [
        "caffeine_tracker.v05.json",
        "daily_ledger.v05.json",
        "habit_pulse.v05.json",
    ] {
        let raw = load_seed_raw(seed);
        let ir: IslandIr =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("deserialize {seed}: {e}"));

        assert_eq!(ir.ir_version, IR_VERSION_V0_5);
        assert!(ir.theme.is_none(), "{seed}: theme must default to None");
        assert!(
            ir.reminders.is_empty(),
            "{seed}: reminders must default to empty"
        );
        for (qid, q) in &ir.queries {
            assert!(
                q.source_island_id.is_none(),
                "{seed}.queries.{qid}: source_island_id must default to None"
            );
            assert!(
                q.fallback_empty_label.is_none(),
                "{seed}.queries.{qid}: fallback_empty_label must default to None"
            );
        }

        let reserialized = serde_json::to_string(&ir).expect("serialize seed IR");
        let parsed_val: Value = serde_json::from_str(&reserialized).expect("parse reserialized");
        let obj = parsed_val.as_object().expect("top-level JSON object");
        assert!(
            !obj.contains_key("theme"),
            "{seed}: theme=None must be omitted during serialization"
        );
        assert!(
            !obj.contains_key("reminders"),
            "{seed}: empty reminders must be omitted during serialization"
        );
        if let Some(queries) = obj.get("queries").and_then(Value::as_object) {
            for (qid, qv) in queries {
                let qobj = qv.as_object().expect("query object");
                assert!(
                    !qobj.contains_key("source_island_id"),
                    "{seed}.queries.{qid}: source_island_id=None must be omitted"
                );
                assert!(
                    !qobj.contains_key("fallback_empty_label"),
                    "{seed}.queries.{qid}: fallback_empty_label=None must be omitted"
                );
            }
        }
    }
}

#[test]
fn theme_spec_defaults_and_all_six_styles_roundtrip() {
    let default_from_empty: ThemeSpec = serde_json::from_str("{}").expect("empty theme");
    assert_eq!(default_from_empty.style, ThemeStyle::Native);
    assert_eq!(default_from_empty.accent, None);
    assert_eq!(default_from_empty.surface, ThemeSurface::Auto);
    assert_eq!(default_from_empty.typography, ThemeTypography::Auto);
    assert_eq!(default_from_empty.density, ThemeDensity::Comfortable);
    assert_eq!(default_from_empty.banner, ThemeBanner::None);
    assert_eq!(
        serde_json::to_string(&default_from_empty).expect("serialize default theme"),
        "{}"
    );

    let styles = [
        (ThemeStyle::Native, "native"),
        (ThemeStyle::EditorialPaper, "editorial_paper"),
        (ThemeStyle::SwissBrutal, "swiss_brutal"),
        (ThemeStyle::CyberTelemetry, "cyber_telemetry"),
        (ThemeStyle::BentoGlass, "bento_glass"),
        (ThemeStyle::EinkMono, "eink_mono"),
    ];
    for (variant, expected_tag) in styles {
        assert_eq!(variant.as_str(), expected_tag);
        let spec = ThemeSpec {
            style: variant,
            accent: Some("indigo".to_string()),
            surface: ThemeSurface::Glass,
            typography: ThemeTypography::Serif,
            density: ThemeDensity::Compact,
            banner: ThemeBanner::Grid,
            pack_palette: None,
            chart_geometry: Default::default(),
            divider_style: Default::default(),
            elevation_model: Default::default(),
            progress_style: Default::default(),
            custom_design: None,
        };
        let json = serde_json::to_string(&spec).expect("serialize theme");
        let parsed: ThemeSpec = serde_json::from_str(&json).expect("deserialize theme");
        assert_eq!(parsed, spec);
        if variant != ThemeStyle::Native {
            let val: Value = serde_json::from_str(&json).expect("parse theme json");
            assert_eq!(val["style"], expected_tag);
        }
    }
}

#[test]
fn query_spec_cross_island_fields_roundtrip_and_default() {
    let legacy_json = json!({ "entity": "entry" });
    let legacy: QuerySpec = serde_json::from_value(legacy_json).expect("legacy query");
    assert_eq!(legacy.source_island_id, None);
    assert_eq!(legacy.fallback_empty_label, None);

    let cross = QuerySpec {
        source_island_id: Some("daily_ledger".to_string()),
        fallback_empty_label: Some("源小岛不可用".to_string()),
        ..legacy
    };
    let encoded = serde_json::to_string(&cross).expect("serialize cross query");
    let decoded: QuerySpec = serde_json::from_str(&encoded).expect("deserialize cross query");
    assert_eq!(decoded, cross);
}

#[test]
fn cross_island_action_steps_roundtrip() {
    let steps = vec![
        ActionStep::NavigateIsland {
            target_island_id: "daily_ledger".to_string(),
            view_id: Some("home".to_string()),
            params: BTreeMap::from([("month".to_string(), "2026-12".to_string())]),
        },
        ActionStep::DispatchIslandAction {
            target_island_id: "habit_pulse".to_string(),
            action_id: "toggle_today_checkin".to_string(),
            args: BTreeMap::from([("habit".to_string(), "'water'".to_string())]),
        },
        ActionStep::InsertCrossIslandRecord {
            target_island_id: "daily_ledger".to_string(),
            entity: "transaction".to_string(),
            data: BTreeMap::from([
                ("title".to_string(), "form.drink".to_string()),
                ("amount".to_string(), "28".to_string()),
            ]),
        },
    ];

    for (step, expected_op) in steps.into_iter().zip([
        "navigate_island",
        "dispatch_island_action",
        "insert_cross_island_record",
    ]) {
        let val = serde_json::to_value(&step).expect("serialize step");
        assert_eq!(val["op"], expected_op);
        let decoded: ActionStep = serde_json::from_value(val).expect("deserialize step");
        assert_eq!(decoded, step);
    }
}

#[test]
fn reminder_specs_all_three_rule_kinds_roundtrip() {
    let reminders = vec![
        ReminderSpec {
            id: "rem_daily".to_string(),
            title: "晚间复盘".to_string(),
            body: Some("记录今天的阅读时长".to_string()),
            target_view_id: Some("home".to_string()),
            enabled: true,
            rule: ReminderRule::RecurringSchedule {
                hour: 21,
                minute: 0,
                weekdays: vec![1, 3, 5],
            },
        },
        ReminderSpec {
            id: "rem_due".to_string(),
            title: "订阅即将续费".to_string(),
            body: None,
            target_view_id: None,
            enabled: true,
            rule: ReminderRule::RecordDateLeadTime {
                entity: "subscription".to_string(),
                date_field: "renew_at".to_string(),
                lead_days: 3,
                filter_expr: Some("active == true".to_string()),
                hour: Some(9),
                minute: Some(30),
            },
        },
        ReminderSpec {
            id: "rem_budget".to_string(),
            title: "预算接近上限".to_string(),
            body: Some("本月支出已达 80%".to_string()),
            target_view_id: Some("home".to_string()),
            enabled: false,
            rule: ReminderRule::LocalThreshold {
                query_id: "month_total".to_string(),
                metric_field: "expense_total".to_string(),
                operator: ThresholdOperator::Gte,
                threshold: 4000.0,
                cooldown_bucket: "2026-12".to_string(),
            },
        },
    ];

    for (rem, expected_kind) in reminders.into_iter().zip([
        "recurring_schedule",
        "record_date_lead_time",
        "local_threshold",
    ]) {
        let val = serde_json::to_value(&rem).expect("serialize reminder");
        assert_eq!(val["rule"]["kind"], expected_kind);
        let decoded: ReminderSpec = serde_json::from_value(val).expect("deserialize reminder");
        assert_eq!(decoded, rem);
    }

    // `enabled` defaults to true when omitted.
    let minimal: ReminderSpec = serde_json::from_value(json!({
        "id": "rem_min",
        "title": "打卡提醒",
        "rule": { "kind": "recurring_schedule", "hour": 8, "minute": 0 }
    }))
    .expect("minimal reminder");
    assert!(minimal.enabled);
}
