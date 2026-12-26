use std::cmp::Ordering;
use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, NaiveDateTime};

use crate::analyze::RefreshPolicy;
use crate::context::EvalClock;
use crate::error::ExprError;
use crate::value::{normalize_float, ExprValue};

/// Classification of a built-in function call at a given arity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuiltinKind {
    Scalar,
    Aggregate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BuiltinSpec {
    pub kind: BuiltinKind,
    pub refresh_policy: RefreshPolicy,
}

/// Validates that `name` is in the Holm sandbox whitelist and accepts `arg_count` arguments.
pub(crate) fn validate_call(name: &str, arg_count: usize) -> Result<BuiltinSpec, ExprError> {
    let spec = match name {
        // Math
        "round" => {
            require_arity_range(name, arg_count, 1, 2)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        "floor" | "ceil" | "abs" => {
            require_arity_exact(name, arg_count, 1)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        "pow" => {
            require_arity_exact(name, arg_count, 2)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        "clamp" => {
            require_arity_exact(name, arg_count, 3)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        // Dual-arity min/max: 1 arg = aggregate, 2 args = scalar math
        "min" | "max" => match arg_count {
            1 => BuiltinSpec {
                kind: BuiltinKind::Aggregate,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            },
            2 => BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            },
            _ => {
                return Err(ExprError::InvalidArity {
                    name: name.to_string(),
                    expected: "1 or 2".to_string(),
                    actual: arg_count,
                });
            }
        },
        // Aggregates
        "sum" | "avg" => {
            require_arity_exact(name, arg_count, 1)?;
            BuiltinSpec {
                kind: BuiltinKind::Aggregate,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        "count" => {
            require_arity_exact(name, arg_count, 0)?;
            BuiltinSpec {
                kind: BuiltinKind::Aggregate,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        "streak" => {
            require_arity_exact(name, arg_count, 1)?;
            BuiltinSpec {
                kind: BuiltinKind::Aggregate,
                refresh_policy: RefreshPolicy::OnDayBoundary,
            }
        }
        // Time
        "now" => {
            require_arity_exact(name, arg_count, 0)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMinuteTick,
            }
        }
        "hours_since" => {
            require_arity_exact(name, arg_count, 1)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMinuteTick,
            }
        }
        "today" => {
            require_arity_exact(name, arg_count, 0)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnDayBoundary,
            }
        }
        "is_today" | "days_since" | "day" | "date" | "format_month" => {
            require_arity_exact(name, arg_count, 1)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnDayBoundary,
            }
        }
        "in_month" => {
            require_arity_exact(name, arg_count, 2)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnDayBoundary,
            }
        }
        "year" | "month" => {
            require_arity_exact(name, arg_count, 1)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        // Text & Null
        "if" => {
            require_arity_exact(name, arg_count, 3)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        "coalesce" | "concat" => {
            if arg_count == 0 {
                return Err(ExprError::InvalidArity {
                    name: name.to_string(),
                    expected: "at least 1".to_string(),
                    actual: arg_count,
                });
            }
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        "len" | "lower" => {
            require_arity_exact(name, arg_count, 1)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        "contains" => {
            require_arity_exact(name, arg_count, 2)?;
            BuiltinSpec {
                kind: BuiltinKind::Scalar,
                refresh_policy: RefreshPolicy::OnMutationOnly,
            }
        }
        _ => {
            return Err(ExprError::UnknownFunction {
                name: name.to_string(),
            });
        }
    };
    Ok(spec)
}

fn require_arity_exact(name: &str, actual: usize, expected: usize) -> Result<(), ExprError> {
    if actual != expected {
        return Err(ExprError::InvalidArity {
            name: name.to_string(),
            expected: expected.to_string(),
            actual,
        });
    }
    Ok(())
}

fn require_arity_range(name: &str, actual: usize, min: usize, max: usize) -> Result<(), ExprError> {
    if actual < min || actual > max {
        return Err(ExprError::InvalidArity {
            name: name.to_string(),
            expected: format!("{min}..={max}"),
            actual,
        });
    }
    Ok(())
}

/// Evaluates a scalar built-in function given already-evaluated arguments.
pub(crate) fn eval_scalar_builtin(
    name: &str,
    args: Vec<ExprValue>,
    clock: EvalClock,
) -> Result<ExprValue, ExprError> {
    match name {
        "round" => {
            if matches!(&args[0], ExprValue::Null) {
                return Ok(ExprValue::Null);
            }
            let x = require_number(&args[0], "round")?;
            let digits = if args.len() == 2 {
                require_int(&args[1], "round digits")?
            } else {
                0
            };
            if !(-15..=15).contains(&digits) {
                return Err(ExprError::MathDomain {
                    message: format!("round digits {digits} must be within -15..=15"),
                });
            }
            let rounded = if digits == 0 {
                x.round()
            } else if digits > 0 {
                let factor = 10_f64.powi(digits as i32);
                (x * factor).round() / factor
            } else {
                let div = 10_f64.powi((-digits) as i32);
                (x / div).round() * div
            };
            ExprValue::float(rounded)
        }
        "floor" => {
            if matches!(&args[0], ExprValue::Null) {
                return Ok(ExprValue::Null);
            }
            let x = require_number(&args[0], "floor")?;
            ExprValue::float(x.floor())
        }
        "ceil" => {
            if matches!(&args[0], ExprValue::Null) {
                return Ok(ExprValue::Null);
            }
            let x = require_number(&args[0], "ceil")?;
            ExprValue::float(x.ceil())
        }
        "abs" => match &args[0] {
            ExprValue::Null => Ok(ExprValue::Null),
            ExprValue::Int(n) => {
                let v = n.checked_abs().ok_or_else(|| ExprError::MathDomain {
                    message: "integer overflow in abs".to_string(),
                })?;
                Ok(ExprValue::Int(v))
            }
            ExprValue::Float(f) => ExprValue::float(f.abs()),
            other => Err(ExprError::TypeMismatch {
                context: "abs".to_string(),
                expected: "number".to_string(),
                actual: other.type_name().to_string(),
            }),
        },
        "pow" => {
            let a = require_number(&args[0], "pow base")?;
            let b = require_number(&args[1], "pow exponent")?;
            ExprValue::float(a.powf(b))
        }
        "min" => scalar_min_max(&args[0], &args[1], Ordering::Less, "min"),
        "max" => scalar_min_max(&args[0], &args[1], Ordering::Greater, "max"),
        "clamp" => eval_clamp(&args[0], &args[1], &args[2]),
        "now" => {
            let _ = local_datetime(clock.now_ms, clock.tz_offset_secs)?;
            Ok(ExprValue::TimestampMs(clock.now_ms))
        }
        "is_today" => {
            let ts = require_timestamp(&args[0], "is_today")?;
            let now_date = local_datetime(clock.now_ms, clock.tz_offset_secs)?.date_naive();
            let ts_date = local_datetime(ts, clock.tz_offset_secs)?.date_naive();
            Ok(ExprValue::Bool(ts_date == now_date))
        }
        "hours_since" => {
            let ts = require_timestamp(&args[0], "hours_since")?;
            let _ = local_datetime(clock.now_ms, clock.tz_offset_secs)?;
            let hours = (clock.now_ms as f64 - ts as f64) / 3_600_000.0;
            ExprValue::float(hours)
        }
        "days_since" => {
            let ts = require_timestamp(&args[0], "days_since")?;
            let now_date = local_datetime(clock.now_ms, clock.tz_offset_secs)?.date_naive();
            let ts_date = local_datetime(ts, clock.tz_offset_secs)?.date_naive();
            Ok(ExprValue::Int((now_date - ts_date).num_days()))
        }
        "day" => {
            let ts = require_timestamp(&args[0], "day")?;
            let d = local_datetime(ts, clock.tz_offset_secs)?.date_naive();
            Ok(ExprValue::Text(format!(
                "{:04}-{:02}-{:02}",
                d.year(),
                d.month(),
                d.day()
            )))
        }
        "date" => eval_date(&args[0], clock),
        "today" => {
            let d = local_datetime(clock.now_ms, clock.tz_offset_secs)?.date_naive();
            Ok(ExprValue::Text(format!(
                "{:04}-{:02}-{:02}",
                d.year(),
                d.month(),
                d.day()
            )))
        }
        "year" => {
            let ts = require_timestamp(&args[0], "year")?;
            let d = local_datetime(ts, clock.tz_offset_secs)?.date_naive();
            Ok(ExprValue::Int(i64::from(d.year())))
        }
        "month" => {
            let ts = require_timestamp(&args[0], "month")?;
            let d = local_datetime(ts, clock.tz_offset_secs)?.date_naive();
            Ok(ExprValue::Int(i64::from(d.month())))
        }
        "in_month" => {
            let ts = require_timestamp(&args[0], "in_month")?;
            let offset = require_int(&args[1], "in_month offset")?;
            let now_date = local_datetime(clock.now_ms, clock.tz_offset_secs)?.date_naive();
            let (target_year, target_month) =
                offset_year_month(now_date.year(), now_date.month(), offset)?;
            let ts_date = local_datetime(ts, clock.tz_offset_secs)?.date_naive();
            Ok(ExprValue::Bool(
                i64::from(ts_date.year()) == target_year && ts_date.month() == target_month,
            ))
        }
        "format_month" => {
            let offset = require_int(&args[0], "format_month offset")?;
            let now_date = local_datetime(clock.now_ms, clock.tz_offset_secs)?.date_naive();
            let (target_year, target_month) =
                offset_year_month(now_date.year(), now_date.month(), offset)?;
            Ok(ExprValue::Text(format!(
                "{target_year:04}-{target_month:02}"
            )))
        }
        "coalesce" => {
            for val in args {
                if !val.is_null() {
                    return Ok(val);
                }
            }
            Ok(ExprValue::Null)
        }
        "if" => {
            // Eager evaluation is acceptable for row templates: arguments are
            // already evaluated [`ExprValue`]s. Only the literal `true` selects
            // the then-branch; missing/null/false values select else.
            let condition_true = matches!(&args[0], ExprValue::Bool(true));
            Ok(if condition_true {
                args[1].clone()
            } else {
                args[2].clone()
            })
        }
        "len" => {
            let s = require_text(&args[0], "len")?;
            Ok(ExprValue::Int(s.chars().count() as i64))
        }
        "contains" => {
            let s = require_text(&args[0], "contains")?;
            let sub = require_text(&args[1], "contains substring")?;
            Ok(ExprValue::Bool(s.contains(sub)))
        }
        "lower" => {
            let s = require_text(&args[0], "lower")?;
            Ok(ExprValue::Text(s.to_lowercase()))
        }
        "concat" => {
            let mut out = String::new();
            for val in args {
                out.push_str(&val.to_display_string());
            }
            Ok(ExprValue::Text(out))
        }
        _ => Err(ExprError::UnknownFunction {
            name: name.to_string(),
        }),
    }
}

fn eval_date(val: &ExprValue, clock: EvalClock) -> Result<ExprValue, ExprError> {
    let fmt_date =
        |d: NaiveDate| ExprValue::Text(format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day()));
    match val {
        ExprValue::Null => Ok(ExprValue::Null),
        ExprValue::TimestampMs(ms) | ExprValue::Int(ms) => {
            let d = local_datetime(*ms, clock.tz_offset_secs)?.date_naive();
            Ok(fmt_date(d))
        }
        ExprValue::Text(raw) => {
            let s = raw.trim();
            if s.is_empty() {
                return Ok(ExprValue::Null);
            }
            if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
                return Ok(fmt_date(d));
            }
            if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
                let d = local_datetime(dt.timestamp_millis(), clock.tz_offset_secs)?.date_naive();
                return Ok(fmt_date(d));
            }
            for pattern in [
                "%Y-%m-%dT%H:%M:%S",
                "%Y-%m-%dT%H:%M",
                "%Y-%m-%d %H:%M:%S",
                "%Y-%m-%d %H:%M",
            ] {
                if let Ok(ndt) = NaiveDateTime::parse_from_str(s, pattern) {
                    return Ok(fmt_date(ndt.date()));
                }
            }
            if let Ok(ms) = s.parse::<i64>() {
                let d = local_datetime(ms, clock.tz_offset_secs)?.date_naive();
                return Ok(fmt_date(d));
            }
            Err(ExprError::MathDomain {
                message: "date argument is not a valid timestamp or ISO date".to_string(),
            })
        }
        other => Err(ExprError::TypeMismatch {
            context: "date".to_string(),
            expected: "timestamp_ms or ISO date text".to_string(),
            actual: other.type_name().to_string(),
        }),
    }
}

pub(crate) fn local_datetime(
    ms: i64,
    tz_offset_secs: i32,
) -> Result<DateTime<FixedOffset>, ExprError> {
    let offset = FixedOffset::east_opt(tz_offset_secs).ok_or_else(|| ExprError::InvalidClock {
        message: format!("tz_offset_secs {tz_offset_secs} is out of valid range (-86399..=86399)"),
    })?;
    let utc = DateTime::from_timestamp_millis(ms).ok_or_else(|| ExprError::MathDomain {
        message: format!("timestamp_ms {ms} is out of valid datetime range"),
    })?;
    Ok(utc.with_timezone(&offset))
}

fn offset_year_month(year: i32, month: u32, offset: i64) -> Result<(i64, u32), ExprError> {
    let total = i64::from(year) * 12 + i64::from(month - 1);
    let target = total
        .checked_add(offset)
        .ok_or_else(|| ExprError::MathDomain {
            message: "month offset overflow".to_string(),
        })?;
    let target_year = target.div_euclid(12);
    let target_month = (target.rem_euclid(12) + 1) as u32;
    Ok((target_year, target_month))
}

pub(crate) fn require_number(val: &ExprValue, context: &str) -> Result<f64, ExprError> {
    match val {
        ExprValue::Int(n) => Ok(*n as f64),
        ExprValue::Float(f) => normalize_float(*f),
        other => Err(ExprError::TypeMismatch {
            context: context.to_string(),
            expected: "number".to_string(),
            actual: other.type_name().to_string(),
        }),
    }
}

fn require_int(val: &ExprValue, context: &str) -> Result<i64, ExprError> {
    match val {
        ExprValue::Int(n) => Ok(*n),
        other => Err(ExprError::TypeMismatch {
            context: context.to_string(),
            expected: "int".to_string(),
            actual: other.type_name().to_string(),
        }),
    }
}

pub(crate) fn require_timestamp(val: &ExprValue, context: &str) -> Result<i64, ExprError> {
    match val {
        ExprValue::TimestampMs(ms) | ExprValue::Int(ms) => Ok(*ms),
        other => Err(ExprError::TypeMismatch {
            context: context.to_string(),
            expected: "timestamp_ms".to_string(),
            actual: other.type_name().to_string(),
        }),
    }
}

fn require_text<'a>(val: &'a ExprValue, context: &str) -> Result<&'a str, ExprError> {
    match val {
        ExprValue::Text(s) => Ok(s.as_str()),
        other => Err(ExprError::TypeMismatch {
            context: context.to_string(),
            expected: "text".to_string(),
            actual: other.type_name().to_string(),
        }),
    }
}

fn scalar_min_max(
    a: &ExprValue,
    b: &ExprValue,
    want: Ordering,
    context: &str,
) -> Result<ExprValue, ExprError> {
    match (a, b) {
        (ExprValue::Int(x), ExprValue::Int(y)) => {
            if x.cmp(y) == want {
                Ok(ExprValue::Int(*x))
            } else {
                Ok(ExprValue::Int(*y))
            }
        }
        (ExprValue::Int(_), ExprValue::Float(_))
        | (ExprValue::Float(_), ExprValue::Int(_))
        | (ExprValue::Float(_), ExprValue::Float(_)) => {
            let xf = require_number(a, context)?;
            let yf = require_number(b, context)?;
            let ord = xf.total_cmp(&yf);
            let chosen = if ord == want { xf } else { yf };
            ExprValue::float(chosen)
        }
        (ExprValue::TimestampMs(x), ExprValue::TimestampMs(y)) => {
            if x.cmp(y) == want {
                Ok(ExprValue::TimestampMs(*x))
            } else {
                Ok(ExprValue::TimestampMs(*y))
            }
        }
        (ExprValue::Text(x), ExprValue::Text(y)) => {
            if x.cmp(y) == want {
                Ok(ExprValue::Text(x.clone()))
            } else {
                Ok(ExprValue::Text(y.clone()))
            }
        }
        _ => Err(ExprError::TypeMismatch {
            context: context.to_string(),
            expected: "comparable matching types".to_string(),
            actual: format!("({}, {})", a.type_name(), b.type_name()),
        }),
    }
}

fn eval_clamp(x: &ExprValue, lo: &ExprValue, hi: &ExprValue) -> Result<ExprValue, ExprError> {
    if let (ExprValue::Int(xv), ExprValue::Int(lov), ExprValue::Int(hiv)) = (x, lo, hi) {
        if lov > hiv {
            return Err(ExprError::MathDomain {
                message: "clamp lower bound exceeds upper bound".to_string(),
            });
        }
        return Ok(ExprValue::Int((*xv).clamp(*lov, *hiv)));
    }
    let xf = require_number(x, "clamp value")?;
    let lof = require_number(lo, "clamp min")?;
    let hif = require_number(hi, "clamp max")?;
    if lof > hif {
        return Err(ExprError::MathDomain {
            message: "clamp lower bound exceeds upper bound".to_string(),
        });
    }
    ExprValue::float(xf.clamp(lof, hif))
}

/// Computes `streak` over deduplicated local calendar days (`today` or `yesterday` anchor).
pub(crate) fn compute_streak(
    dates: &BTreeSet<NaiveDate>,
    clock: EvalClock,
) -> Result<i64, ExprError> {
    let today = local_datetime(clock.now_ms, clock.tz_offset_secs)?.date_naive();
    let yesterday = today.pred_opt().ok_or_else(|| ExprError::MathDomain {
        message: "date underflow computing yesterday".to_string(),
    })?;

    let mut cursor = if dates.contains(&today) {
        today
    } else if dates.contains(&yesterday) {
        yesterday
    } else {
        return Ok(0);
    };

    let mut streak: i64 = 0;
    while dates.contains(&cursor) {
        streak += 1;
        match cursor.pred_opt() {
            Some(prev) => cursor = prev,
            None => break,
        }
    }
    Ok(streak)
}

/// Compares two non-null values for ordering (`<`, `<=`, `>`, `>=`, `min`, `max`).
pub(crate) fn compare_values(
    a: &ExprValue,
    b: &ExprValue,
    context: &str,
) -> Result<Ordering, ExprError> {
    match (a, b) {
        (ExprValue::Int(x), ExprValue::Int(y)) => Ok(x.cmp(y)),
        (ExprValue::Float(x), ExprValue::Float(y)) => {
            let x = normalize_float(*x)?;
            let y = normalize_float(*y)?;
            Ok(x.total_cmp(&y))
        }
        (ExprValue::Int(x), ExprValue::Float(y)) => {
            let y = normalize_float(*y)?;
            Ok((*x as f64).total_cmp(&y))
        }
        (ExprValue::Float(x), ExprValue::Int(y)) => {
            let x = normalize_float(*x)?;
            Ok(x.total_cmp(&(*y as f64)))
        }
        (ExprValue::TimestampMs(x), ExprValue::TimestampMs(y)) => Ok(x.cmp(y)),
        (ExprValue::Text(x), ExprValue::Text(y)) => Ok(x.cmp(y)),
        _ => Err(ExprError::TypeMismatch {
            context: context.to_string(),
            expected: "comparable matching types".to_string(),
            actual: format!("({}, {})", a.type_name(), b.type_name()),
        }),
    }
}
