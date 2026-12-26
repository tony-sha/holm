//! Item 129 Slice A (A1 + A5) regression tests for `holm-expr`:
//! - `date(1)` and `today(0)` builtins (timezone-aware, null-safe, overflow-safe, no panic)
//! - `date(spent_at) == today()` evaluation and `OnDayBoundary` refresh policy
//! - `ExprValue::to_display_string_in_tz` and timezone-aware `eval_template` / `eval_template_group`

use holm_expr::{
    analyze_expr, eval_group_str, eval_row_str, eval_template, eval_template_group, parse_expr,
    EvalClock, EvalLevel, ExprError, ExprValue, GroupEvalContext, RefreshPolicy, RowEvalContext,
};

// 2026-12-25 18:30:00 +08:00 == 2026-12-25 10:30:00 UTC
const NOW_2026_12_25_CN_1830: i64 = 1_798_194_600_000;
// 2026-12-25 00:00:00 +08:00 == 2026-12-24 16:00:00 UTC
const CN_2026_12_25_MIDNIGHT: i64 = 1_798_128_000_000;
// 2026-12-24 23:30:00 +08:00 == 2026-12-24 15:30:00 UTC
const CN_2026_12_24_2330: i64 = 1_798_126_200_000;
const TZ_PLUS_8: i32 = 8 * 3600;
const TZ_UTC: i32 = 0;

#[test]
fn a1_today_and_date_builtins_evaluate_with_timezone_and_null_safety() {
    let mut ctx_cn = RowEvalContext::new(EvalClock::new(NOW_2026_12_25_CN_1830, TZ_PLUS_8));
    ctx_cn.fields.insert(
        "spent_at".to_string(),
        ExprValue::TimestampMs(CN_2026_12_25_MIDNIGHT),
    );
    ctx_cn.fields.insert(
        "yesterday_at".to_string(),
        ExprValue::TimestampMs(CN_2026_12_24_2330),
    );
    ctx_cn
        .fields
        .insert("missing_at".to_string(), ExprValue::Null);
    ctx_cn.fields.insert(
        "iso_utc".to_string(),
        ExprValue::Text("2026-12-24T17:15:00Z".to_string()),
    );
    ctx_cn.fields.insert(
        "iso_date".to_string(),
        ExprValue::Text("2026-12-25".to_string()),
    );
    ctx_cn.fields.insert(
        "bad_text".to_string(),
        ExprValue::Text("not-a-timestamp".to_string()),
    );
    ctx_cn
        .fields
        .insert("overflow_ts".to_string(), ExprValue::TimestampMs(i64::MAX));
    ctx_cn
        .fields
        .insert("bool_val".to_string(), ExprValue::Bool(true));

    assert_eq!(
        eval_row_str("today()", &ctx_cn).unwrap(),
        ExprValue::Text("2026-12-25".to_string())
    );
    assert_eq!(
        eval_row_str("date(spent_at)", &ctx_cn).unwrap(),
        ExprValue::Text("2026-12-25".to_string())
    );
    assert_eq!(
        eval_row_str("date(spent_at) == today()", &ctx_cn).unwrap(),
        ExprValue::Bool(true)
    );
    assert_eq!(
        eval_row_str("date(yesterday_at) == today()", &ctx_cn).unwrap(),
        ExprValue::Bool(false)
    );
    assert_eq!(
        eval_row_str("date(missing_at)", &ctx_cn).unwrap(),
        ExprValue::Null
    );
    assert_eq!(
        eval_row_str("date(missing_at) == today()", &ctx_cn).unwrap(),
        ExprValue::Bool(false)
    );
    // 2026-12-24T17:15:00Z is 2026-12-25 01:15 +08:00.
    assert_eq!(
        eval_row_str("date(iso_utc) == today()", &ctx_cn).unwrap(),
        ExprValue::Bool(true)
    );
    assert_eq!(
        eval_row_str("date(iso_date) == today()", &ctx_cn).unwrap(),
        ExprValue::Bool(true)
    );

    // Same epoch ms evaluated in UTC crosses the midnight boundary back to 2026-12-24.
    let mut ctx_utc = RowEvalContext::new(EvalClock::new(CN_2026_12_25_MIDNIGHT, TZ_UTC));
    ctx_utc.fields.insert(
        "spent_at".to_string(),
        ExprValue::TimestampMs(CN_2026_12_25_MIDNIGHT),
    );
    assert_eq!(
        eval_row_str("today()", &ctx_utc).unwrap(),
        ExprValue::Text("2026-12-24".to_string())
    );
    assert_eq!(
        eval_row_str("date(spent_at)", &ctx_utc).unwrap(),
        ExprValue::Text("2026-12-24".to_string())
    );

    // Invalid/overflow inputs return deterministic ExprError without panicking.
    assert!(matches!(
        eval_row_str("date(bad_text)", &ctx_cn),
        Err(ExprError::MathDomain { .. })
    ));
    assert!(matches!(
        eval_row_str("date(overflow_ts)", &ctx_cn),
        Err(ExprError::MathDomain { .. })
    ));
    assert!(matches!(
        eval_row_str("date(bool_val)", &ctx_cn),
        Err(ExprError::TypeMismatch { .. })
    ));
}

#[test]
fn a1_date_and_today_static_analysis_arity_and_unknown_fn() {
    let ast = parse_expr("date(spent_at) == today()").unwrap();
    let analysis = analyze_expr(&ast, EvalLevel::Row).unwrap();
    assert_eq!(analysis.refresh_policy, RefreshPolicy::OnDayBoundary);
    assert!(analysis.field_names.contains("spent_at"));

    // Wrong arities are rejected statically (either at parse or analyze time).
    assert!(matches!(
        parse_expr("date()").and_then(|ast| analyze_expr(&ast, EvalLevel::Row)),
        Err(ExprError::InvalidArity { .. })
    ));
    assert!(matches!(
        parse_expr("date(a, b)").and_then(|ast| analyze_expr(&ast, EvalLevel::Row)),
        Err(ExprError::InvalidArity { .. })
    ));
    assert!(matches!(
        parse_expr("today(1)").and_then(|ast| analyze_expr(&ast, EvalLevel::Row)),
        Err(ExprError::InvalidArity { .. })
    ));
    // Unregistered function is still rejected statically.
    assert!(matches!(
        parse_expr("bogus_fn(spent_at) == today()").and_then(|ast| analyze_expr(&ast, EvalLevel::Row)),
        Err(ExprError::UnknownFunction { name }) if name == "bogus_fn"
    ));
}

#[test]
fn a5_timestamp_display_formatting_in_tz_and_templates_preserves_canonical_eval() {
    // Non-midnight local time renders YYYY-MM-DD HH:MM.
    assert_eq!(
        ExprValue::TimestampMs(NOW_2026_12_25_CN_1830).to_display_string_in_tz(TZ_PLUS_8),
        "2026-12-25 18:30"
    );
    // Exact local midnight renders YYYY-MM-DD.
    assert_eq!(
        ExprValue::TimestampMs(CN_2026_12_25_MIDNIGHT).to_display_string_in_tz(TZ_PLUS_8),
        "2026-12-25"
    );
    // Non-timestamp variants are untouched.
    assert_eq!(ExprValue::Int(42).to_display_string_in_tz(TZ_PLUS_8), "42");
    assert_eq!(
        ExprValue::Float(12.5).to_display_string_in_tz(TZ_PLUS_8),
        "12.5"
    );
    assert_eq!(
        ExprValue::Text("餐饮".to_string()).to_display_string_in_tz(TZ_PLUS_8),
        "餐饮"
    );
    assert_eq!(ExprValue::Null.to_display_string_in_tz(TZ_PLUS_8), "");

    let mut ctx = RowEvalContext::new(EvalClock::new(NOW_2026_12_25_CN_1830, TZ_PLUS_8));
    ctx.fields.insert(
        "spent_at".to_string(),
        ExprValue::TimestampMs(NOW_2026_12_25_CN_1830),
    );
    ctx.fields.insert(
        "date".to_string(),
        ExprValue::TimestampMs(CN_2026_12_25_MIDNIGHT),
    );
    ctx.fields
        .insert("category".to_string(), ExprValue::Text("餐饮".to_string()));

    // R1: `eval_template`, `eval_template_group`, and `concat()` stay strictly canonical
    // (`TimestampMs` renders as raw epoch ms) so non-display action params and expressions
    // never receive localized display strings.
    let canonical = eval_template("{{category}} · {{spent_at}} · {{date}}", &ctx).unwrap();
    assert_eq!(canonical, "餐饮 · 1798194600000 · 1798128000000");
    assert_eq!(
        eval_row_str("concat('ts=', spent_at)", &ctx).unwrap(),
        ExprValue::Text("ts=1798194600000".to_string())
    );

    let mut gctx = GroupEvalContext::new(EvalClock::new(NOW_2026_12_25_CN_1830, TZ_PLUS_8));
    gctx.rows.push(ctx.fields.clone());
    assert_eq!(
        eval_group_str("max(spent_at)", &gctx).unwrap(),
        ExprValue::TimestampMs(NOW_2026_12_25_CN_1830)
    );
    let grendered = eval_template_group("最近 {{max(spent_at)}}", &gctx).unwrap();
    assert_eq!(grendered, "最近 1798194600000");

    // Raw eval_row comparison still works on canonical TimestampMs.
    assert_eq!(
        eval_row_str("spent_at > date", &ctx).unwrap(),
        ExprValue::Bool(true)
    );
}
