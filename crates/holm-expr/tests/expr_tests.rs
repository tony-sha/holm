use std::collections::{BTreeMap, BTreeSet};

use chrono::{TimeZone, Utc};
use holm_expr::{
    analyze_expr, analyze_template, eval_group, eval_group_str, eval_row, eval_row_str,
    eval_template, eval_template_group, parse_expr, EvalClock, EvalLevel, ExprError, ExprValue,
    GroupEvalContext, RefreshPolicy, RowEvalContext, MAX_AST_DEPTH, MAX_AST_NODES, MAX_EVAL_STEPS,
};

fn utc_ms(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> i64 {
    Utc.with_ymd_and_hms(year, month, day, hour, min, sec)
        .single()
        .expect("valid test datetime")
        .timestamp_millis()
}

fn row(pairs: Vec<(&str, ExprValue)>) -> BTreeMap<String, ExprValue> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

#[test]
fn expr_value_helpers_and_display() {
    assert!(ExprValue::Null.is_null());
    assert_eq!(ExprValue::Null.to_display_string(), "");
    assert_eq!(ExprValue::Bool(true).as_bool(), Some(true));
    assert_eq!(ExprValue::Bool(false).to_display_string(), "false");
    assert_eq!(ExprValue::Int(42).as_f64(), Some(42.0));
    assert_eq!(ExprValue::Int(42).as_i64(), Some(42));
    assert_eq!(ExprValue::Float(12.5).as_f64(), Some(12.5));
    assert_eq!(ExprValue::Float(120.0).to_display_string(), "120");
    assert_eq!(ExprValue::Float(12.35).to_display_string(), "12.35");
    assert_eq!(ExprValue::Text("coffee".into()).as_str(), Some("coffee"));
    assert_eq!(
        ExprValue::TimestampMs(1_700_000_000_000).as_timestamp_ms(),
        Some(1_700_000_000_000)
    );
    assert!(ExprValue::float(f64::NAN).is_err());
    assert!(ExprValue::float(f64::INFINITY).is_err());
    assert_eq!(ExprValue::float(-0.0).unwrap(), ExprValue::Float(0.0));
    assert_eq!(ExprValue::float(-0.0).unwrap().to_display_string(), "0");
}

#[test]
fn caffeine_half_life_seed_formula() {
    // 2026-12-17 18:00:00 UTC+8 (10:00:00 UTC)
    let now = utc_ms(2026, 12, 17, 10, 0, 0);
    let clock = EvalClock::new(now, 8 * 3600);

    let rows = vec![
        // 0 hours ago -> 200 * 0.5^0 = 200
        row(vec![
            ("mg", ExprValue::Int(200)),
            ("taken_at", ExprValue::TimestampMs(now)),
        ]),
        // 5 hours ago -> 100 * 0.5^1 = 50
        row(vec![
            ("mg", ExprValue::Int(100)),
            ("taken_at", ExprValue::TimestampMs(now - 5 * 3_600_000)),
        ]),
        // 10 hours ago -> 200 * 0.5^2 = 50
        row(vec![
            ("mg", ExprValue::Int(200)),
            ("taken_at", ExprValue::TimestampMs(now - 10 * 3_600_000)),
        ]),
    ];

    let ctx = GroupEvalContext::new(clock).with_rows(rows);
    let val = eval_group_str("sum(mg * pow(0.5, hours_since(taken_at) / 5.0))", &ctx).unwrap();
    assert_eq!(val, ExprValue::Float(300.0));

    let expr = parse_expr("sum(mg * pow(0.5, hours_since(taken_at) / 5.0))").unwrap();
    let analysis = analyze_expr(&expr, EvalLevel::Group).unwrap();
    assert_eq!(analysis.refresh_policy, RefreshPolicy::OnMinuteTick);
    assert!(analysis.uses_aggregates);
    assert_eq!(
        analysis.field_names,
        BTreeSet::from(["mg".to_string(), "taken_at".to_string()])
    );
}

#[test]
fn streak_across_timezone_midnight_and_dedup() {
    // UTC+8: now is 2026-12-17 00:10:00+08:00 == 2026-12-16 16:10:00 UTC
    let now = utc_ms(2026, 12, 16, 16, 10, 0);
    let tz_utc8 = 8 * 3600;
    let clock_utc8 = EvalClock::new(now, tz_utc8);

    let rows = vec![
        // Today (2026-12-17 00:05+08:00) + duplicate today (2026-12-17 00:01+08:00)
        row(vec![(
            "checked_at",
            ExprValue::TimestampMs(utc_ms(2026, 12, 16, 16, 5, 0)),
        )]),
        row(vec![(
            "checked_at",
            ExprValue::TimestampMs(utc_ms(2026, 12, 16, 16, 1, 0)),
        )]),
        // Yesterday cross-midnight (2026-12-16 23:55+08:00 -> 15:55 UTC)
        row(vec![(
            "checked_at",
            ExprValue::TimestampMs(utc_ms(2026, 12, 16, 15, 55, 0)),
        )]),
        // 2 days ago (2026-12-15 08:00+08:00 -> 2026-12-15 00:00 UTC)
        row(vec![(
            "checked_at",
            ExprValue::TimestampMs(utc_ms(2026, 12, 15, 0, 0, 0)),
        )]),
        // Gap on 2026-12-14, older record on 2026-12-13 should not be counted
        row(vec![(
            "checked_at",
            ExprValue::TimestampMs(utc_ms(2026, 12, 13, 4, 0, 0)),
        )]),
    ];

    let ctx_utc8 = GroupEvalContext::new(clock_utc8).with_rows(rows.clone());
    assert_eq!(
        eval_group_str("streak(checked_at)", &ctx_utc8).unwrap(),
        ExprValue::Int(3)
    );

    // Same exact UTC timestamps in UTC (tz=0):
    // now is 2026-12-16, records are on 12-16, 12-15, 12-13 -> streak = 2 (12-16 and 12-15)
    let ctx_utc0 = GroupEvalContext::new(EvalClock::new(now, 0)).with_rows(rows);
    assert_eq!(
        eval_group_str("streak(checked_at)", &ctx_utc0).unwrap(),
        ExprValue::Int(2)
    );
}

#[test]
fn streak_yesterday_anchor_and_broken_streak() {
    let now = utc_ms(2026, 12, 17, 12, 0, 0);
    let clock = EvalClock::new(now, 0);

    // Checked in yesterday (12-16) and 12-15, not yet today (12-17) -> streak = 2
    let yesterday_rows = vec![
        row(vec![(
            "checked_at",
            ExprValue::TimestampMs(utc_ms(2026, 12, 16, 9, 0, 0)),
        )]),
        row(vec![(
            "checked_at",
            ExprValue::TimestampMs(utc_ms(2026, 12, 15, 20, 0, 0)),
        )]),
    ];
    let ctx_y = GroupEvalContext::new(clock).with_rows(yesterday_rows);
    assert_eq!(
        eval_group_str("streak(checked_at)", &ctx_y).unwrap(),
        ExprValue::Int(2)
    );

    // Only 2 days ago (12-15) -> streak = 0
    let stale_rows = vec![row(vec![(
        "checked_at",
        ExprValue::TimestampMs(utc_ms(2026, 12, 15, 20, 0, 0)),
    )])];
    let ctx_stale = GroupEvalContext::new(clock).with_rows(stale_rows);
    assert_eq!(
        eval_group_str("streak(checked_at)", &ctx_stale).unwrap(),
        ExprValue::Int(0)
    );
}

#[test]
fn month_paging_and_cross_query_category_ratio() {
    // 2026-01-15 10:00 UTC+8
    let now_jan = utc_ms(2026, 1, 15, 2, 0, 0);
    let clock_jan = EvalClock::new(now_jan, 8 * 3600);

    let rctx = RowEvalContext::new(clock_jan)
        .with_state("month_offset", 0)
        .with_field(
            "paid_at",
            ExprValue::TimestampMs(utc_ms(2025, 12, 31, 17, 0, 0)),
        ); // 2026-01-01 01:00 UTC+8

    assert_eq!(
        eval_row_str("format_month(state.month_offset)", &rctx).unwrap(),
        ExprValue::Text("2026-01".to_string())
    );
    assert_eq!(
        eval_row_str("format_month(-1)", &rctx).unwrap(),
        ExprValue::Text("2025-12".to_string())
    );
    assert_eq!(
        eval_row_str("format_month(1)", &rctx).unwrap(),
        ExprValue::Text("2026-02".to_string())
    );
    assert_eq!(
        eval_row_str("format_month(-13)", &rctx).unwrap(),
        ExprValue::Text("2024-12".to_string())
    );
    assert_eq!(
        eval_row_str("in_month(paid_at, state.month_offset)", &rctx).unwrap(),
        ExprValue::Bool(true)
    );
    assert_eq!(
        eval_row_str("in_month(paid_at, -1)", &rctx).unwrap(),
        ExprValue::Bool(false)
    );

    // 2026-12 -> +1 wraps to 2027-01
    let dec_ctx = RowEvalContext::new(EvalClock::new(utc_ms(2026, 12, 17, 10, 0, 0), 0));
    assert_eq!(
        eval_row_str("format_month(1)", &dec_ctx).unwrap(),
        ExprValue::Text("2027-01".to_string())
    );

    // Cross-query category ratio
    let gctx = GroupEvalContext::new(clock_jan)
        .with_query_scalar("month_total", "total", ExprValue::Float(250.0))
        .with_row(row(vec![("amount", ExprValue::Float(50.0))]))
        .with_row(row(vec![("amount", ExprValue::Float(25.0))]));

    let pct = eval_group_str(
        "round(sum(amount) / max(queries.month_total.total, 1) * 100)",
        &gctx,
    )
    .unwrap();
    assert_eq!(pct, ExprValue::Float(30.0));
}

#[test]
fn empty_collection_deterministic_semantics() {
    let clock = EvalClock::new(utc_ms(2026, 12, 17, 12, 0, 0), 0);
    let empty = GroupEvalContext::new(clock);

    assert_eq!(
        eval_group_str("count()", &empty).unwrap(),
        ExprValue::Int(0)
    );
    assert_eq!(
        eval_group_str("sum(mg)", &empty).unwrap(),
        ExprValue::Float(0.0)
    );
    assert_eq!(eval_group_str("avg(mg)", &empty).unwrap(), ExprValue::Null);
    assert_eq!(eval_group_str("min(mg)", &empty).unwrap(), ExprValue::Null);
    assert_eq!(eval_group_str("max(mg)", &empty).unwrap(), ExprValue::Null);
    assert_eq!(
        eval_group_str("streak(checked_at)", &empty).unwrap(),
        ExprValue::Int(0)
    );

    // Rows where every value is Null
    let all_null = GroupEvalContext::new(clock)
        .with_row(row(vec![("mg", ExprValue::Null)]))
        .with_row(row(vec![]));
    assert_eq!(
        eval_group_str("count()", &all_null).unwrap(),
        ExprValue::Int(2)
    );
    assert_eq!(
        eval_group_str("sum(mg)", &all_null).unwrap(),
        ExprValue::Float(0.0)
    );
    assert_eq!(
        eval_group_str("avg(mg)", &all_null).unwrap(),
        ExprValue::Null
    );
    assert_eq!(
        eval_group_str("min(mg)", &all_null).unwrap(),
        ExprValue::Null
    );
    assert_eq!(
        eval_group_str("max(mg)", &all_null).unwrap(),
        ExprValue::Null
    );
    assert_eq!(
        eval_group_str("streak(checked_at)", &all_null).unwrap(),
        ExprValue::Int(0)
    );
}

#[test]
fn two_level_isolation_and_nested_aggregate_blocking() {
    let clock = EvalClock::new(utc_ms(2026, 12, 17, 12, 0, 0), 0);
    let rctx = RowEvalContext::new(clock).with_field("mg", 100);
    let gctx = GroupEvalContext::new(clock).with_row(row(vec![("mg", ExprValue::Int(100))]));
    let empty_gctx = GroupEvalContext::new(clock);

    // Aggregates blocked in Row level (static + runtime)
    for expr_str in [
        "sum(mg)",
        "avg(mg)",
        "min(mg)",
        "max(mg)",
        "count()",
        "streak(ts)",
    ] {
        let expr = parse_expr(expr_str).unwrap();
        assert!(matches!(
            analyze_expr(&expr, EvalLevel::Row),
            Err(ExprError::AggregateNotAllowedInRowContext { .. })
        ));
        assert!(matches!(
            eval_row(&expr, &rctx),
            Err(ExprError::AggregateNotAllowedInRowContext { .. })
        ));
    }

    // 2-arg min/max IS scalar and allowed in Row level
    assert_eq!(
        eval_row_str("max(mg, 150)", &rctx).unwrap(),
        ExprValue::Int(150)
    );
    assert_eq!(
        eval_row_str("min(mg, 50)", &rctx).unwrap(),
        ExprValue::Int(50)
    );

    // Nested aggregates blocked in Group level (even when rows are empty!)
    for expr_str in [
        "sum(avg(mg))",
        "avg(min(mg))",
        "min(max(mg))",
        "sum(count())",
        "streak(min(ts))",
    ] {
        let expr = parse_expr(expr_str).unwrap();
        assert!(matches!(
            analyze_expr(&expr, EvalLevel::Group),
            Err(ExprError::NestedAggregate { .. })
        ));
        assert!(matches!(
            eval_group(&expr, &gctx),
            Err(ExprError::NestedAggregate { .. })
        ));
        assert!(matches!(
            eval_group(&expr, &empty_gctx),
            Err(ExprError::NestedAggregate { .. })
        ));
    }

    // Bare row field outside aggregate blocked in Group level
    let bad_group = parse_expr("sum(mg) + mg").unwrap();
    assert!(matches!(
        analyze_expr(&bad_group, EvalLevel::Group),
        Err(ExprError::RowFieldOutsideAggregate { .. })
    ));
    assert!(matches!(
        eval_group(&bad_group, &gctx),
        Err(ExprError::RowFieldOutsideAggregate { .. })
    ));
}

#[test]
fn math_domain_and_safety_budgets() {
    let clock = EvalClock::new(utc_ms(2026, 12, 17, 12, 0, 0), 0);
    let rctx = RowEvalContext::new(clock);

    // Division & modulo by zero
    assert!(matches!(
        eval_row_str("10 / 0", &rctx),
        Err(ExprError::MathDomain { .. })
    ));
    assert!(matches!(
        eval_row_str("10 / 0.0", &rctx),
        Err(ExprError::MathDomain { .. })
    ));
    assert!(matches!(
        eval_row_str("10 % 0", &rctx),
        Err(ExprError::MathDomain { .. })
    ));

    // NaN / Inf prevention
    assert!(matches!(
        eval_row_str("pow(-1.0, 0.5)", &rctx),
        Err(ExprError::MathDomain { .. })
    ));
    assert!(matches!(
        eval_row_str("pow(10.0, 1000.0)", &rctx),
        Err(ExprError::MathDomain { .. })
    ));
    assert!(matches!(
        eval_row_str("pow(0.0, -1.0)", &rctx),
        Err(ExprError::MathDomain { .. })
    ));
    assert!(matches!(
        eval_row_str("clamp(5, 10, 1)", &rctx),
        Err(ExprError::MathDomain { .. })
    ));

    // AST depth > 32
    let mut deep_expr = "1".to_string();
    for _ in 0..MAX_AST_DEPTH {
        deep_expr = format!("abs({deep_expr})");
    }
    // 32 abs calls + 1 literal = depth 33 > 32
    assert!(matches!(
        parse_expr(&deep_expr),
        Err(ExprError::BudgetExceeded {
            kind: "ast_depth",
            limit: MAX_AST_DEPTH,
            ..
        })
    ));

    // Deep parentheses shouldn't stack overflow
    let parens = format!("{}1{}", "(".repeat(100), ")".repeat(100));
    assert!(matches!(
        parse_expr(&parens),
        Err(ExprError::BudgetExceeded {
            kind: "ast_depth",
            ..
        })
    ));

    // AST nodes > 256 (balanced binary tree of additions stays shallow in depth)
    let mut terms = vec!["1"; 130];
    fn build_balanced(slice: &[&str]) -> String {
        if slice.len() == 1 {
            slice[0].to_string()
        } else {
            let mid = slice.len() / 2;
            format!(
                "({} + {})",
                build_balanced(&slice[..mid]),
                build_balanced(&slice[mid..])
            )
        }
    }
    let wide = build_balanced(&terms);
    terms.clear();
    // 130 literals + 129 Binary nodes = 259 nodes > 256 (depth ~8)
    assert!(matches!(
        parse_expr(&wide),
        Err(ExprError::BudgetExceeded {
            kind: "ast_nodes",
            limit: MAX_AST_NODES,
            ..
        })
    ));

    // Eval steps > 4096
    let many_rows: Vec<_> = (0..1500)
        .map(|i| row(vec![("x", ExprValue::Int(i))]))
        .collect();
    let big_ctx = GroupEvalContext::new(clock).with_rows(many_rows);
    // `x + 1 + 2` has 5 AST nodes per row * 1500 rows = 7500 > 4096
    assert!(matches!(
        eval_group_str("sum(x + 1 + 2)", &big_ctx),
        Err(ExprError::BudgetExceeded {
            kind: "eval_steps",
            limit: MAX_EVAL_STEPS,
            ..
        })
    ));

    // Invalid clock timezone offset never panics
    let bad_clock_ctx = RowEvalContext::new(EvalClock::new(0, 100_000));
    assert!(matches!(
        eval_row_str("now()", &bad_clock_ctx),
        Err(ExprError::InvalidClock { .. })
    ));
}

#[test]
fn builtins_time_text_logic_and_paths() {
    let now = utc_ms(2026, 12, 17, 10, 30, 0); // 18:30 UTC+8
    let clock = EvalClock::new(now, 8 * 3600);
    let ctx = RowEvalContext::new(clock)
        .with_field("_id", "rec_1")
        .with_field("note", "  Iced Americano ")
        .with_field("rating", ExprValue::Null)
        .with_field("taken_at", ExprValue::TimestampMs(now - 90 * 60_000)) // 1.5h ago
        .with_state("search", "americano")
        .with_param("record_id", "rec_1")
        .with_arg("drink", "espresso")
        .with_form("amount", 120)
        .with_query_scalar("today_total", "total_mg", ExprValue::Float(185.6));

    assert_eq!(
        eval_row_str("item._id == params.record_id", &ctx).unwrap(),
        ExprValue::Bool(true)
    );
    assert_eq!(
        eval_row_str("args.drink", &ctx).unwrap(),
        ExprValue::Text("espresso".into())
    );
    assert_eq!(
        eval_row_str("form.amount * 2", &ctx).unwrap(),
        ExprValue::Int(240)
    );
    assert_eq!(
        eval_row_str("round(queries.today_total.total_mg)", &ctx).unwrap(),
        ExprValue::Float(186.0)
    );
    assert_eq!(
        eval_row_str("round(12.345, 2)", &ctx).unwrap(),
        ExprValue::Float(12.35)
    );
    assert_eq!(
        eval_row_str("round(1234, -2)", &ctx).unwrap(),
        ExprValue::Float(1200.0)
    );
    assert_eq!(
        eval_row_str("floor(3.9)", &ctx).unwrap(),
        ExprValue::Float(3.0)
    );
    assert_eq!(
        eval_row_str("ceil(3.1)", &ctx).unwrap(),
        ExprValue::Float(4.0)
    );
    assert_eq!(eval_row_str("abs(-42)", &ctx).unwrap(), ExprValue::Int(42));
    assert_eq!(
        eval_row_str("clamp(150, 0, 100)", &ctx).unwrap(),
        ExprValue::Int(100)
    );

    assert_eq!(
        eval_row_str("now()", &ctx).unwrap(),
        ExprValue::TimestampMs(now)
    );
    assert_eq!(
        eval_row_str("is_today(taken_at)", &ctx).unwrap(),
        ExprValue::Bool(true)
    );
    assert_eq!(
        eval_row_str("hours_since(taken_at)", &ctx).unwrap(),
        ExprValue::Float(1.5)
    );
    assert_eq!(
        eval_row_str("days_since(taken_at)", &ctx).unwrap(),
        ExprValue::Int(0)
    );
    assert_eq!(
        eval_row_str("day(taken_at)", &ctx).unwrap(),
        ExprValue::Text("2026-12-17".into())
    );
    assert_eq!(
        eval_row_str("year(taken_at)", &ctx).unwrap(),
        ExprValue::Int(2026)
    );
    assert_eq!(
        eval_row_str("month(taken_at)", &ctx).unwrap(),
        ExprValue::Int(12)
    );

    assert_eq!(
        eval_row_str("coalesce(rating, 5)", &ctx).unwrap(),
        ExprValue::Int(5)
    );
    assert_eq!(
        eval_row_str("len('咖啡')", &ctx).unwrap(),
        ExprValue::Int(2)
    );
    assert_eq!(
        eval_row_str("contains(lower(note), lower(state.search))", &ctx).unwrap(),
        ExprValue::Bool(true)
    );
    assert_eq!(
        eval_row_str("concat('drink=', args.drink, ',mg=', form.amount)", &ctx).unwrap(),
        ExprValue::Text("drink=espresso,mg=120".into())
    );

    // Short-circuiting &&, ||, ?: and coalesce
    assert_eq!(
        eval_row_str("rating == null || rating > 0", &ctx).unwrap(),
        ExprValue::Bool(true)
    );
    assert_eq!(
        eval_row_str("rating != null && rating > 0", &ctx).unwrap(),
        ExprValue::Bool(false)
    );
    assert_eq!(
        eval_row_str("rating == null ? 'none' : concat(rating)", &ctx).unwrap(),
        ExprValue::Text("none".into())
    );
    assert_eq!(
        eval_row_str("coalesce(42, 1 / 0)", &ctx).unwrap(),
        ExprValue::Int(42)
    );
}

#[test]
fn template_interpolation_expr_prefix_and_static_analysis() {
    let now = utc_ms(2026, 12, 17, 12, 0, 0);
    let clock = EvalClock::new(now, 0);
    let ctx = RowEvalContext::new(clock)
        .with_field("mg", 150)
        .with_field("taken_at", ExprValue::TimestampMs(now - 3_600_000))
        .with_state("month_offset", 0)
        .with_param("record_id", "r1")
        .with_arg("kind", "latte")
        .with_form("note", "morning")
        .with_query_scalar("today_total", "total_mg", ExprValue::Float(185.6));

    assert_eq!(
        eval_template("今日 {{round(queries.today_total.total_mg)}} mg", &ctx).unwrap(),
        "今日 186 mg"
    );
    assert_eq!(
        eval_template("expr(round(queries.today_total.total_mg))", &ctx).unwrap(),
        "186"
    );
    assert_eq!(
        eval_template("{{ concat('{{', '}}') }}", &ctx).unwrap(),
        "{{}}"
    );
    assert_eq!(eval_template("纯文本标签", &ctx).unwrap(), "纯文本标签");

    assert!(eval_template("unclosed {{mg", &ctx).is_err());
    assert!(eval_template("stray }}", &ctx).is_err());
    assert!(eval_template("empty {{ }}", &ctx).is_err());
    assert!(eval_template("expr(1) + 2", &ctx).is_err());

    // Group template
    let gctx = GroupEvalContext::new(clock)
        .with_state("month_offset", -1)
        .with_row(row(vec![("amount", ExprValue::Float(42.5))]));
    assert_eq!(
        eval_template_group(
            "{{format_month(state.month_offset)}}: ¥{{sum(amount)}}",
            &gctx
        )
        .unwrap(),
        "2026-11: ¥42.5"
    );

    // analyze_expr dependency extraction + RefreshPolicy
    let expr = parse_expr(
        "mg + queries.today_total.total_mg + state.month_offset + params.record_id == args.kind ? form.note : item._id",
    )
    .unwrap();
    let analysis = analyze_expr(&expr, EvalLevel::Row).unwrap();
    assert_eq!(
        analysis.queries,
        BTreeSet::from([("today_total".to_string(), "total_mg".to_string())])
    );
    assert_eq!(
        analysis.state_keys,
        BTreeSet::from(["month_offset".to_string()])
    );
    assert_eq!(
        analysis.field_names,
        BTreeSet::from(["mg".to_string(), "_id".to_string()])
    );
    assert_eq!(
        analysis.param_keys,
        BTreeSet::from(["record_id".to_string()])
    );
    assert_eq!(analysis.arg_keys, BTreeSet::from(["kind".to_string()]));
    assert_eq!(analysis.form_keys, BTreeSet::from(["note".to_string()]));
    assert_eq!(analysis.refresh_policy, RefreshPolicy::OnMutationOnly);

    // RefreshPolicy tiers
    assert_eq!(
        analyze_expr(&parse_expr("is_today(taken_at)").unwrap(), EvalLevel::Row)
            .unwrap()
            .refresh_policy,
        RefreshPolicy::OnDayBoundary
    );
    assert_eq!(
        analyze_expr(&parse_expr("days_since(taken_at)").unwrap(), EvalLevel::Row)
            .unwrap()
            .refresh_policy,
        RefreshPolicy::OnDayBoundary
    );
    assert_eq!(
        analyze_expr(&parse_expr("day(taken_at)").unwrap(), EvalLevel::Row)
            .unwrap()
            .refresh_policy,
        RefreshPolicy::OnDayBoundary
    );
    assert_eq!(
        analyze_expr(
            &parse_expr("in_month(taken_at, state.month_offset)").unwrap(),
            EvalLevel::Row
        )
        .unwrap()
        .refresh_policy,
        RefreshPolicy::OnDayBoundary
    );
    assert_eq!(
        analyze_expr(&parse_expr("streak(checked_at)").unwrap(), EvalLevel::Group)
            .unwrap()
            .refresh_policy,
        RefreshPolicy::OnDayBoundary
    );
    assert_eq!(
        analyze_template(
            "{{is_today(taken_at)}} / {{hours_since(taken_at)}}",
            EvalLevel::Row
        )
        .unwrap()
        .refresh_policy,
        RefreshPolicy::OnMinuteTick
    );
}

#[test]
fn precedence_overflow_errors_and_midnight_days_since() {
    // 2026-12-17 00:01:00 UTC+8 (2026-12-16 16:01:00 UTC)
    let now = utc_ms(2026, 12, 16, 16, 1, 0);
    let clock = EvalClock::new(now, 8 * 3600);
    // 2026-12-16 23:59:00 UTC+8 (only 2 minutes earlier, but previous calendar day!)
    let two_mins_ago = utc_ms(2026, 12, 16, 15, 59, 0);
    let ctx = RowEvalContext::new(clock)
        .with_field("ts", ExprValue::TimestampMs(two_mins_ago))
        .with_field("min_i64", ExprValue::Int(i64::MIN))
        .with_field("max_i64", ExprValue::Int(i64::MAX));

    assert_eq!(
        eval_row_str("is_today(ts)", &ctx).unwrap(),
        ExprValue::Bool(false)
    );
    assert_eq!(
        eval_row_str("days_since(ts)", &ctx).unwrap(),
        ExprValue::Int(1)
    );

    // Precedence & right-associative ternary
    assert_eq!(eval_row_str("1 + 2 * 3", &ctx).unwrap(), ExprValue::Int(7));
    assert_eq!(
        eval_row_str("(1 + 2) * 3", &ctx).unwrap(),
        ExprValue::Int(9)
    );
    assert_eq!(
        eval_row_str("false || true && false", &ctx).unwrap(),
        ExprValue::Bool(false)
    );
    assert_eq!(
        eval_row_str("false ? 1 : true ? 2 : 3", &ctx).unwrap(),
        ExprValue::Int(2)
    );

    // Checked integer overflow
    assert!(matches!(
        eval_row_str("-min_i64", &ctx),
        Err(ExprError::MathDomain { .. })
    ));
    assert!(matches!(
        eval_row_str("max_i64 + 1", &ctx),
        Err(ExprError::MathDomain { .. })
    ));
    assert!(matches!(
        eval_row_str("min_i64 % -1", &ctx),
        Err(ExprError::MathDomain { .. })
    ));

    // Unknown function, arity, path, missing query
    assert!(matches!(
        parse_expr("eval_js('1')"),
        Err(ExprError::UnknownFunction { .. })
    ));
    assert!(matches!(
        parse_expr("round()"),
        Err(ExprError::InvalidArity { .. })
    ));
    assert!(matches!(
        parse_expr("queries.only_two"),
        Err(ExprError::InvalidPath { .. })
    ));
    assert!(matches!(
        eval_row_str("queries.missing.col", &ctx),
        Err(ExprError::MissingQueryValue { .. })
    ));
}

#[test]
fn if_builtin_selects_branch_only_on_literal_true() {
    let clock = EvalClock::new(1_700_000_000_000, 0);
    let visited = RowEvalContext::new(clock).with_field("visited", ExprValue::Bool(true));
    let not_visited = RowEvalContext::new(clock).with_field("visited", ExprValue::Bool(false));
    let missing = RowEvalContext::new(clock);

    assert_eq!(
        eval_row_str("if(visited, \"已打卡\", \"未打卡\")", &visited).unwrap(),
        ExprValue::Text("已打卡".to_string())
    );
    assert_eq!(
        eval_row_str("if(visited, \"已打卡\", \"未打卡\")", &not_visited).unwrap(),
        ExprValue::Text("未打卡".to_string())
    );
    // Missing/null condition falls to else rather than rendering a debug bool.
    assert_eq!(
        eval_row_str("if(missing, \"yes\", \"no\")", &missing).unwrap(),
        ExprValue::Text("no".to_string())
    );
    assert_eq!(
        eval_row_str("if(1 == 1, \"a\", \"b\")", &visited).unwrap(),
        ExprValue::Text("a".to_string())
    );
    // Arity is enforced.
    assert!(eval_row_str("if(visited, \"a\")", &visited).is_err());
    assert!(eval_row_str("if(visited, \"a\", \"b\", \"c\")", &visited).is_err());

    // End-to-end template usage mirroring the Item114 projection.
    let tmpl = "{{if(visited, \"已打卡\", \"未打卡\")}}";
    assert_eq!(eval_template(tmpl, &visited).unwrap(), "已打卡");
    assert_eq!(eval_template(tmpl, &not_visited).unwrap(), "未打卡");
}
