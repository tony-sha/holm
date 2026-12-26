//! User-timezone calendar windows shared by metric cards and `aggregate_records`.
//!
//! This is the single calendar source of truth for date windows used by the
//! aggregate query core. The arithmetic is pure integer civil-calendar math
//! (Howard Hinnant's `civil_from_days` / `days_from_civil`) and deliberately
//! matches the existing cooldown bucket rules in
//! [`crate::routines::compute_cooldown_bucket_key`]:
//!
//! * local day index `days = floor((now_ms/1000 + tz_offset_secs) / 86400)`;
//! * weeks are **Monday-based** (`dow = (days + 3) mod 7`, epoch 1970-01-01 was
//!   Thursday).
//!
//! Every returned bound is an **inclusive** epoch-millisecond timestamp so it
//! can be pushed straight into [`holm_storage::RecordFilter::ts_1_min`] /
//! `ts_1_max` (which compile to `idx_ts_1 >= ?` / `idx_ts_1 <= ?`). Half-open
//! calendar ranges `[start_local_midnight, next_local_midnight)` are converted
//! to an inclusive upper bound of `next_midnight - 1`.

use serde::Serialize;

/// A named, user-calendar window. [`WindowKind::Custom`] is reserved for
/// explicit epoch-millisecond bounds supplied via `ts_min`/`ts_max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum WindowKind {
    /// No time restriction (all records).
    All,
    /// The local calendar day containing `now_ms`.
    Today,
    /// The local calendar day immediately before today.
    Yesterday,
    /// The Monday-based local week containing `now_ms`.
    ThisWeek,
    /// The seven local calendar days ending today (today plus previous six).
    Last7Days,
    /// The fourteen local calendar days ending today (today plus previous thirteen).
    Last14Days,
    /// The local calendar month containing `now_ms`.
    ThisMonth,
    /// The complete calendar month immediately before the current local month.
    LastMonth,
    /// The thirty local calendar days ending today.
    Last30Days,
    /// Explicit `ts_min`/`ts_max` epoch-millisecond bounds.
    Custom,
}

impl WindowKind {
    /// Stable machine token used in provenance output.
    #[must_use]
    pub fn token(self) -> &'static str {
        match self {
            WindowKind::All => "all",
            WindowKind::Today => "today",
            WindowKind::Yesterday => "yesterday",
            WindowKind::ThisWeek => "this_week",
            WindowKind::Last7Days => "last_7_days",
            WindowKind::Last14Days => "last_14_days",
            WindowKind::ThisMonth => "this_month",
            WindowKind::LastMonth => "last_month",
            WindowKind::Last30Days => "last_30_days",
            WindowKind::Custom => "custom",
        }
    }
}

/// A resolved, inclusive `[ts_min, ts_max]` epoch-ms window. `None` bound means
/// that side is unbounded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimeWindow {
    pub kind: WindowKind,
    /// Normalized token that produced this window (`"today"`, `"this_week"`,
    /// `"custom"`, `"all"` ...).
    pub token: String,
    pub ts_min: Option<i64>,
    pub ts_max: Option<i64>,
}

impl TimeWindow {
    #[must_use]
    pub fn all() -> Self {
        Self {
            kind: WindowKind::All,
            token: WindowKind::All.token().to_string(),
            ts_min: None,
            ts_max: None,
        }
    }

    /// True when neither side constrains the timestamp index.
    #[must_use]
    pub fn is_unbounded(&self) -> bool {
        self.ts_min.is_none() && self.ts_max.is_none()
    }
}

/// Local day index (days since 1970-01-01 in the user's timezone) for `now_ms`.
#[must_use]
pub fn local_day_index(now_ms: i64, tz_offset_secs: i32) -> i64 {
    let local_secs = now_ms
        .div_euclid(1000)
        .saturating_add(i64::from(tz_offset_secs));
    local_secs.div_euclid(86_400)
}

/// Howard Hinnant's branch-free Gregorian civil-from-days algorithm.
///
/// Returns `(year, month 1..=12, day 1..=31)` for a local day index.
#[must_use]
pub fn civil_from_days(z_in: i64) -> (i64, u32, u32) {
    let z = z_in + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y_adj = if m <= 2 { y + 1 } else { y };
    (y_adj, m as u32, d as u32)
}

/// Inverse of [`civil_from_days`]: local day index for a Gregorian date.
#[must_use]
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * i64::from(mp) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Monday-based day index of the week containing `days` (same rule as routines).
#[must_use]
pub fn monday_day_index(days: i64) -> i64 {
    let dow = (days + 3).rem_euclid(7);
    days - dow
}

/// UTC epoch milliseconds of local midnight for the given local day index.
fn local_midnight_utc_ms(day_index: i64, tz_offset_secs: i32) -> i64 {
    day_index * 86_400_000 - i64::from(tz_offset_secs) * 1000
}

/// Inclusive upper bound for a half-open window ending at local midnight
/// `end_exclusive_day` (i.e. `[start, end_exclusive)`).
fn inclusive_max(end_exclusive_day: i64, tz_offset_secs: i32) -> i64 {
    local_midnight_utc_ms(end_exclusive_day, tz_offset_secs) - 1
}

/// Parse a free-form window token into a [`WindowKind`].
///
/// Accepts the canonical snake_case tokens, their compact aliases and common
/// Chinese labels. Returns `None` for tokens that are not a supported window.
#[must_use]
pub fn parse_window_token(raw: &str) -> Option<WindowKind> {
    let compact: String = raw
        .trim()
        .chars()
        .filter(|c| !matches!(c, '_' | '-' | ' ' | '\t' | '\n'))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    Some(match compact.as_str() {
        "all" | "alltime" | "any" | "none" | "unlimited" | "全部" | "所有" | "不限" => {
            WindowKind::All
        }
        "today" | "今日" | "今天" | "当日" | "当天" => WindowKind::Today,
        "yesterday" | "昨天" | "昨日" => WindowKind::Yesterday,
        "thisweek" | "week" | "currentweek" | "本周" | "这周" | "本週" => {
            WindowKind::ThisWeek
        }
        "last7days" | "last7d" | "7d" | "7days" | "近7天" | "最近7天" | "过去7天" | "過去7天" => {
            WindowKind::Last7Days
        }
        "last14days" | "last14d" | "14d" | "14days" | "fortnight" | "two weeks" | "twoweeks"
        | "近两周" | "最近两周" | "过去两周" | "近兩週" | "最近兩週" | "過去兩週" => {
            WindowKind::Last14Days
        }
        "thismonth" | "month" | "currentmonth" | "本月" | "这个月" | "這個月" => {
            WindowKind::ThisMonth
        }
        "lastmonth" | "previousmonth" | "prevmonth" | "上月" | "上个月" | "上個月" => {
            WindowKind::LastMonth
        }
        "last30days" | "last30d" | "30d" | "30days" | "近30天" | "最近30天" | "过去30天" => {
            WindowKind::Last30Days
        }
        _ => return None,
    })
}

/// Resolve a named window to inclusive epoch-ms bounds at the given clock.
///
/// # Errors
/// Returns a human-readable error when `token` is not a supported window.
pub fn resolve_named_window(
    token: &str,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<TimeWindow, String> {
    let kind = parse_window_token(token).ok_or_else(|| {
        format!(
            "unsupported window/range {token:?}; supported: today, yesterday, this_week, \
             last_7_days, last_14_days, this_month, last_month, last_30_days, all \
             (or explicit ts_min/ts_max epoch ms)"
        )
    })?;
    Ok(resolve_window_kind(kind, now_ms, tz_offset_secs))
}

/// Resolve a known [`WindowKind`] to bounds at the given clock.
#[must_use]
pub fn resolve_window_kind(kind: WindowKind, now_ms: i64, tz_offset_secs: i32) -> TimeWindow {
    if kind == WindowKind::All {
        return TimeWindow::all();
    }
    let days = local_day_index(now_ms, tz_offset_secs);
    let (start_day, end_exclusive_day) = match kind {
        WindowKind::Today => (days, days + 1),
        WindowKind::Yesterday => (days - 1, days),
        WindowKind::ThisWeek => {
            let monday = monday_day_index(days);
            (monday, monday + 7)
        }
        WindowKind::Last7Days => (days - 6, days + 1),
        WindowKind::Last14Days => (days - 13, days + 1),
        WindowKind::ThisMonth => {
            let (y, m, _d) = civil_from_days(days);
            let next_month_first = if m == 12 {
                days_from_civil(y + 1, 1, 1)
            } else {
                days_from_civil(y, m + 1, 1)
            };
            (days_from_civil(y, m, 1), next_month_first)
        }
        WindowKind::LastMonth => {
            let (y, m, _d) = civil_from_days(days);
            let (prev_y, prev_m) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
            let this_month_first = days_from_civil(y, m, 1);
            (days_from_civil(prev_y, prev_m, 1), this_month_first)
        }
        WindowKind::Last30Days => (days - 29, days + 1),
        WindowKind::All | WindowKind::Custom => unreachable!("handled above / built by caller"),
    };
    TimeWindow {
        kind,
        token: kind.token().to_string(),
        ts_min: Some(local_midnight_utc_ms(start_day, tz_offset_secs)),
        ts_max: Some(inclusive_max(end_exclusive_day, tz_offset_secs)),
    }
}

/// Build a [`TimeWindow`] from explicit inclusive epoch-ms bounds.
#[must_use]
pub fn custom_window(ts_min: Option<i64>, ts_max: Option<i64>) -> TimeWindow {
    TimeWindow {
        kind: WindowKind::Custom,
        token: "custom".to_string(),
        ts_min,
        ts_max,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fixed clock shared with the production replay harness:
    // 2025-12-20 11:06:40 UTC+8 (Saturday), tz +08:00.
    const NOW: i64 = 1_766_200_000_000;
    const TZ: i32 = 28_800;

    #[test]
    fn fixed_clock_is_expected_saturday() {
        let (y, m, d) = civil_from_days(local_day_index(NOW, TZ));
        assert_eq!((y, m, d), (2025, 12, 20));
        assert_eq!(local_day_index(NOW, TZ), 20_442);
    }

    #[test]
    fn today_bounds_are_local_midnight_to_next_midnight_minus_one() {
        let w = resolve_named_window("today", NOW, TZ).unwrap();
        assert_eq!(w.ts_min, Some(1_766_160_000_000)); // 2025-12-20 00:00 +08
        assert_eq!(w.ts_max, Some(1_766_246_399_999)); // 2025-12-21 00:00 - 1ms
    }

    #[test]
    fn yesterday_bounds() {
        let w = resolve_named_window("yesterday", NOW, TZ).unwrap();
        assert_eq!(w.ts_min, Some(1_766_073_600_000)); // 2025-12-19 00:00 +08
        assert_eq!(w.ts_max, Some(1_766_159_999_999));
    }

    #[test]
    fn this_week_is_monday_based_and_excludes_next_monday() {
        let w = resolve_named_window("this_week", NOW, TZ).unwrap();
        // Mon 2025-12-15 00:00 +08 -> Mon 2025-12-22 00:00 - 1ms.
        assert_eq!(w.ts_min, Some(1_765_728_000_000));
        assert_eq!(w.ts_max, Some(1_766_332_799_999));
        let monday = civil_from_days(monday_day_index(local_day_index(NOW, TZ)));
        assert_eq!(monday, (2025, 12, 15));
    }

    #[test]
    fn last_7_days_covers_seven_calendar_days() {
        let w = resolve_named_window("last_7_days", NOW, TZ).unwrap();
        // 2025-12-14 00:00 +08 .. 2025-12-21 00:00 - 1ms.
        assert_eq!(w.ts_min, Some(1_765_641_600_000));
        assert_eq!(w.ts_max, Some(1_766_246_399_999));
    }

    #[test]
    fn last_14_days_covers_fourteen_calendar_days() {
        let w = resolve_named_window("last_14_days", NOW, TZ).unwrap();
        // 2025-12-07 00:00 +08 .. 2025-12-21 00:00 - 1ms.
        assert_eq!(w.ts_min, Some(1_765_036_800_000));
        assert_eq!(w.ts_max, Some(1_766_246_399_999));
        assert_eq!(w.token, "last_14_days");
        assert_eq!(
            parse_window_token("fortnight"),
            Some(WindowKind::Last14Days)
        );
        assert_eq!(parse_window_token("近两周"), Some(WindowKind::Last14Days));
    }

    #[test]
    fn this_month_bounds_cross_year_and_month() {
        let w = resolve_named_window("this_month", NOW, TZ).unwrap();
        assert_eq!(w.ts_min, Some(1_764_518_400_000)); // 2025-12-01 00:00 +08
        assert_eq!(w.ts_max, Some(1_767_196_799_999)); // 2026-01-01 00:00 +08 - 1ms

        // Year boundary: 2025-01-15 12:00 +08 -> Jan 1 .. Feb 1.
        let jan = 1_736_913_600_000;
        let wj = resolve_named_window("this_month", jan, TZ).unwrap();
        assert_eq!(wj.ts_min, Some(1_735_660_800_000)); // 2025-01-01 00:00 +08
        assert_eq!(wj.ts_max, Some(1_738_339_199_999)); // 2025-02-01 00:00 +08 - 1ms
    }

    #[test]
    fn last_month_is_previous_calendar_month() {
        let w = resolve_named_window("last_month", NOW, TZ).unwrap();
        // 2025-11-01 00:00 +08 .. 2025-12-01 00:00 - 1ms.
        assert_eq!(w.ts_min, Some(1_761_926_400_000));
        assert_eq!(w.ts_max, Some(1_764_518_399_999));
        assert_eq!(w.token, "last_month");
        assert_eq!(parse_window_token("上月"), Some(WindowKind::LastMonth));

        // Year boundary: clock 2026-01-15 -> December 2025.
        let jan = 1_768_420_800_000; // 2026-01-15 00:00 +08
        let wj = resolve_named_window("last_month", jan, TZ).unwrap();
        assert_eq!(wj.ts_min, Some(1_764_518_400_000)); // 2025-12-01 00:00 +08
        assert_eq!(wj.ts_max, Some(1_767_196_799_999)); // 2026-01-01 00:00 +08 - 1ms
    }

    #[test]
    fn eval_fixed_clock_2026_12_23_windows() {
        // Reproducible eval clock: 2026-12-23 12:00 +08.
        const EVAL_NOW: i64 = 1_797_998_400_000;
        assert_eq!(
            civil_from_days(local_day_index(EVAL_NOW, TZ)),
            (2026, 12, 23)
        );
        let recent = resolve_named_window("last_14_days", EVAL_NOW, TZ).unwrap();
        // 2026-12-10 00:00 +08 .. 2026-12-24 00:00 - 1ms.
        assert_eq!(recent.ts_min, Some(1_796_832_000_000));
        assert_eq!(recent.ts_max, Some(1_798_041_599_999));
        let previous = resolve_named_window("last_month", EVAL_NOW, TZ).unwrap();
        // 2026-11-01 00:00 +08 .. 2026-12-01 00:00 - 1ms.
        assert_eq!(previous.ts_min, Some(1_793_462_400_000));
        assert_eq!(previous.ts_max, Some(1_796_054_399_999));
    }

    #[test]
    fn chinese_and_compact_aliases_parse() {
        assert_eq!(parse_window_token("今日"), Some(WindowKind::Today));
        assert_eq!(parse_window_token("本周"), Some(WindowKind::ThisWeek));
        assert_eq!(parse_window_token("7d"), Some(WindowKind::Last7Days));
        assert_eq!(
            parse_window_token("last-30-days"),
            Some(WindowKind::Last30Days)
        );
        assert_eq!(parse_window_token("all"), Some(WindowKind::All));
    }

    #[test]
    fn unknown_window_is_error() {
        assert!(resolve_named_window("biannual", NOW, TZ).is_err());
    }

    #[test]
    fn days_from_civil_round_trips() {
        for (y, m, d) in [
            (2025, 12, 20),
            (2025, 1, 1),
            (2024, 2, 29),
            (1970, 1, 1),
            (2026, 12, 31),
        ] {
            let idx = days_from_civil(y, m, d);
            assert_eq!(civil_from_days(idx), (y, m, d));
        }
    }

    #[test]
    fn timezone_shifts_day_boundary() {
        // Same instant 2025-12-20 00:30 +08 (2025-12-19 16:30 UTC). In +08 the
        // local day is already Dec 20; in UTC it is still Dec 19.
        let instant = 1_766_161_800_000;
        let w_cn = resolve_named_window("today", instant, 28_800).unwrap();
        let w_utc = resolve_named_window("today", instant, 0).unwrap();
        assert_eq!(w_cn.ts_min, Some(1_766_160_000_000)); // Dec20 00:00 +08 = Dec19 16:00 UTC
        assert_eq!(w_utc.ts_min, Some(1_766_102_400_000)); // Dec19 00:00 UTC
        assert_ne!(w_cn.ts_min, w_utc.ts_min);
    }
}
