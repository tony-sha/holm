//! Rich, deterministic resolution helpers for Holm v0.4.0 WS-B Time & Rhythm primitives:
//! `HeatmapGrid`, `LiveTimer`, and `Timeline`.
//!
//! All date bucketing honors `EvalClock::tz_offset_secs` so local days match the user's wall clock.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, FixedOffset, NaiveDate};
use holm_expr::EvalClock;
use holm_ir::{HolmValue, TimerMode, Tone};

use crate::arena::{FlatNodeKind, HeatmapCell, ResolvedActionBinding, TimelineEntry};

/// Default lookback window for `HeatmapGrid` when `days` is omitted.
pub const DEFAULT_HEATMAP_DAYS: u32 = 90;
/// Hard lower/upper bounds for `HeatmapGrid.days`.
pub const MIN_HEATMAP_DAYS: u32 = 1;
pub const MAX_HEATMAP_DAYS: u32 = 366;

/// Hard lower/upper bounds for `LiveTimer` durations (4 hours).
pub const MIN_TIMER_SECONDS: u32 = 1;
pub const MAX_TIMER_SECONDS: u32 = 14_400;
/// Default countdown presets (5m, 15m, 25m, 45m) when omitted in IR.
pub const DEFAULT_COUNTDOWN_PRESETS: [u32; 4] = [300, 900, 1_500, 2_700];

/// Returns the inclusive local `YYYY-MM-DD` date window ending at `clock.now_ms` with length `days`.
#[must_use]
pub fn heatmap_date_window(clock: EvalClock, days: u32) -> Vec<String> {
    let clamped = days.clamp(MIN_HEATMAP_DAYS, MAX_HEATMAP_DAYS);
    let today = local_date_for_ms(clock.now_ms, clock.tz_offset_secs);
    let Some(today) = today else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(clamped as usize);
    let span = i64::from(clamped.saturating_sub(1));
    for offset in (0..=span).rev() {
        let date = today - Duration::days(offset);
        out.push(date.format("%Y-%m-%d").to_string());
    }
    out
}

/// Maps a finite bucket value and positive `scale_max` into a discrete intensity level `0..=4`.
#[must_use]
pub fn heatmap_level(value: f64, scale_max: f64) -> u8 {
    if !value.is_finite() || value <= 0.0 || !scale_max.is_finite() || scale_max <= 0.0 {
        return 0;
    }
    let ratio = (value / scale_max).clamp(0.0, 1.0);
    ((ratio * 4.0).ceil() as u8).clamp(1, 4)
}

/// Converts a millisecond timestamp to the user's local `NaiveDate` using `tz_offset_secs`.
#[must_use]
pub fn local_date_for_ms(ms: i64, tz_offset_secs: i32) -> Option<NaiveDate> {
    let offset = FixedOffset::east_opt(tz_offset_secs)
        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC offset is always valid"));
    DateTime::from_timestamp_millis(ms).map(|dt| dt.with_timezone(&offset).date_naive())
}

/// Formats a `HolmValue` date/timestamp into a local `YYYY-MM-DD` string honoring `tz_offset_secs`.
#[must_use]
pub fn value_to_local_date_iso(val: &HolmValue, tz_offset_secs: i32) -> String {
    match val {
        HolmValue::TimestampMs(ms) => local_date_for_ms(*ms, tz_offset_secs)
            .map(|d| d.format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        HolmValue::Text(s) => {
            let trimmed = s.trim();
            if trimmed.len() >= 10 && NaiveDate::parse_from_str(&trimmed[..10], "%Y-%m-%d").is_ok()
            {
                trimmed[..10].to_string()
            } else {
                trimmed.to_string()
            }
        }
        _ => String::new(),
    }
}

/// Extracts a sortable epoch-millisecond key for chronological ordering in `Timeline`.
#[must_use]
pub fn value_to_sort_ms(val: &HolmValue, tz_offset_secs: i32) -> Option<i64> {
    match val {
        HolmValue::TimestampMs(ms) => Some(*ms),
        HolmValue::Text(s) => {
            let trimmed = s.trim();
            if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
                return Some(dt.timestamp_millis());
            }
            if trimmed.len() >= 10 {
                if let Ok(date) = NaiveDate::parse_from_str(&trimmed[..10], "%Y-%m-%d") {
                    let offset = FixedOffset::east_opt(tz_offset_secs)
                        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC offset valid"));
                    return date
                        .and_hms_opt(0, 0, 0)
                        .and_then(|ndt| ndt.and_local_timezone(offset).earliest())
                        .map(|dt| dt.timestamp_millis());
                }
            }
            None
        }
        _ => None,
    }
}

/// Validates that a media field value matches strict 64-char lowercase hex SHA-256.
#[must_use]
pub fn valid_attachment_id(val: &HolmValue) -> Option<String> {
    let s = val.as_str()?.trim();
    if s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Some(s.to_string())
    } else {
        None
    }
}

/// Extracts a finite `f64` from a `HolmValue`.
#[must_use]
pub fn value_to_finite_f64(val: &HolmValue) -> Option<f64> {
    match val {
        HolmValue::Int(i) => Some(*i as f64),
        HolmValue::Float(f) if f.is_finite() => Some(*f),
        HolmValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// Builds a rich, contiguous date-bucketed [`FlatNodeKind::HeatmapGrid`].
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn resolve_heatmap_grid(
    rows: &[BTreeMap<String, HolmValue>],
    date_field: &str,
    value_field: Option<&str>,
    scale_max: Option<f64>,
    days: Option<u32>,
    title: Option<String>,
    tone: Option<Tone>,
    on_day_tap: Option<ResolvedActionBinding>,
    clock: EvalClock,
) -> FlatNodeKind {
    let window_days = days
        .unwrap_or(DEFAULT_HEATMAP_DAYS)
        .clamp(MIN_HEATMAP_DAYS, MAX_HEATMAP_DAYS);
    // Always populate a full 365-day cell history so client 28d/90d/year switchers work live
    // regardless of the IR's default `days` window (which remains the initial selected range).
    let fetch_days = window_days
        .max(365)
        .clamp(MIN_HEATMAP_DAYS, MAX_HEATMAP_DAYS);
    let mut buckets: BTreeMap<String, (u32, f64)> = BTreeMap::new();

    for row in rows {
        let key = row
            .get(date_field)
            .map(|v| value_to_local_date_iso(v, clock.tz_offset_secs))
            .unwrap_or_default();
        if key.is_empty() {
            continue;
        }
        let val = match value_field {
            Some(f) => row
                .get(f)
                .and_then(value_to_finite_f64)
                .unwrap_or(0.0)
                .max(0.0),
            None => 1.0,
        };
        let entry = buckets.entry(key).or_insert((0, 0.0));
        entry.0 = entry.0.saturating_add(1);
        entry.1 += val;
    }

    let window_dates = heatmap_date_window(clock, fetch_days);
    let max_val = scale_max
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or_else(|| {
            buckets
                .values()
                .map(|(_, v)| *v)
                .filter(|v| v.is_finite())
                .fold(0.0_f64, f64::max)
                .max(1.0)
        });

    let cells = if window_dates.is_empty() {
        buckets
            .into_iter()
            .map(|(date_iso, (count, value))| HeatmapCell {
                level: heatmap_level(value, max_val),
                date_iso,
                count,
                value,
            })
            .collect()
    } else {
        window_dates
            .into_iter()
            .map(|date_iso| {
                let (count, value) = buckets.get(&date_iso).copied().unwrap_or((0, 0.0));
                HeatmapCell {
                    level: heatmap_level(value, max_val),
                    date_iso,
                    count,
                    value,
                }
            })
            .collect()
    };

    FlatNodeKind::HeatmapGrid {
        title,
        days: window_days,
        scale_max: max_val,
        tone,
        cells,
        on_day_tap,
    }
}

/// Normalizes timer presets: clamps to `1..=14400`, deduplicates, sorts ascending, and
/// supplies calm defaults for countdown timers when no presets are specified.
#[must_use]
pub fn normalize_timer_presets(mode: TimerMode, raw: Option<&[u32]>) -> Vec<u32> {
    let mut presets: Vec<u32> = match raw {
        Some(list) if !list.is_empty() => list
            .iter()
            .copied()
            .filter(|s| (MIN_TIMER_SECONDS..=MAX_TIMER_SECONDS).contains(s))
            .collect(),
        _ if mode == TimerMode::Countdown => DEFAULT_COUNTDOWN_PRESETS.to_vec(),
        _ => Vec::new(),
    };
    presets.sort_unstable();
    presets.dedup();
    presets.truncate(12);
    presets
}

/// Builds a normalized [`FlatNodeKind::LiveTimer`].
#[must_use]
pub fn resolve_live_timer(
    title: Option<String>,
    mode: TimerMode,
    default_seconds: u32,
    preset_seconds: Option<&[u32]>,
    tone: Option<Tone>,
    on_complete: Option<ResolvedActionBinding>,
) -> FlatNodeKind {
    FlatNodeKind::LiveTimer {
        title,
        mode,
        default_seconds: default_seconds.clamp(MIN_TIMER_SECONDS, MAX_TIMER_SECONDS),
        preset_seconds: normalize_timer_presets(mode, preset_seconds),
        tone,
        on_complete,
    }
}

/// Sorts timeline entries descending by timestamp (falling back to lexical `date_label` desc)
/// so the latest story/milestone always appears at the top.
pub fn sort_timeline_entries_desc(items: &mut [(Option<i64>, TimelineEntry)]) {
    items.sort_by(|(ts_a, a), (ts_b, b)| {
        ts_b.cmp(ts_a)
            .then_with(|| b.date_label.cmp(&a.date_label))
            .then_with(|| a.record_id.cmp(&b.record_id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW_UTC_MS: i64 = 1_766_200_000_000; // 2025-12-20T03:06:40Z
    const TZ_UTC8: i32 = 8 * 3600;

    fn row(date_ms: i64, val: f64) -> BTreeMap<String, HolmValue> {
        let mut m = BTreeMap::new();
        m.insert("at".to_string(), HolmValue::TimestampMs(date_ms));
        m.insert("score".to_string(), HolmValue::Float(val));
        m
    }

    #[test]
    fn heatmap_builds_contiguous_window_in_local_timezone() {
        let clock = EvalClock::new(NOW_UTC_MS, TZ_UTC8);
        // 2025-12-19T16:30:00Z is 2025-12-20 00:30:00 in UTC+8!
        let local_today_ms = NOW_UTC_MS - 10 * 3600 * 1000;
        let rows = vec![
            row(local_today_ms, 2.0),
            row(NOW_UTC_MS, 2.0),
            row(NOW_UTC_MS - 86_400_000, 1.0),
        ];

        let FlatNodeKind::HeatmapGrid {
            days,
            scale_max,
            cells,
            ..
        } = resolve_heatmap_grid(
            &rows,
            "at",
            Some("score"),
            None,
            Some(28),
            Some("Mood".into()),
            Some(Tone::Accent),
            None,
            clock,
        )
        else {
            panic!("expected HeatmapGrid");
        };

        assert_eq!(days, 28);
        assert_eq!(cells.len(), 365);
        assert!((scale_max - 4.0).abs() < 1e-9);
        let today = cells.last().expect("today cell");
        assert_eq!(today.date_iso, "2025-12-20");
        assert_eq!(today.count, 2);
        assert!((today.value - 4.0).abs() < 1e-9);
        assert_eq!(today.level, 4);
        assert_eq!(cells[cells.len() - 28].level, 0);
    }

    #[test]
    fn heatmap_level_handles_edge_values() {
        assert_eq!(heatmap_level(0.0, 10.0), 0);
        assert_eq!(heatmap_level(-2.0, 10.0), 0);
        assert_eq!(heatmap_level(f64::NAN, 10.0), 0);
        assert_eq!(heatmap_level(1.0, 10.0), 1);
        assert_eq!(heatmap_level(5.0, 10.0), 2);
        assert_eq!(heatmap_level(7.5, 10.0), 3);
        assert_eq!(heatmap_level(10.0, 10.0), 4);
        assert_eq!(heatmap_level(99.0, 10.0), 4);
    }

    #[test]
    fn live_timer_clamps_duration_and_normalizes_presets() {
        let FlatNodeKind::LiveTimer {
            default_seconds,
            preset_seconds,
            ..
        } = resolve_live_timer(
            Some("Focus".into()),
            TimerMode::Countdown,
            99_999,
            Some(&[1_500, 0, 300, 1_500, 20_000, 900]),
            Some(Tone::Accent),
            None,
        )
        else {
            panic!("expected LiveTimer");
        };

        assert_eq!(default_seconds, MAX_TIMER_SECONDS);
        assert_eq!(preset_seconds, vec![300, 900, 1_500]);

        let default_presets = normalize_timer_presets(TimerMode::Countdown, None);
        assert_eq!(default_presets, vec![300, 900, 1_500, 2_700]);
        assert!(normalize_timer_presets(TimerMode::Stopwatch, None).is_empty());
    }

    #[test]
    fn timeline_entries_sort_descending_by_timestamp() {
        let mk = |id: &str, date: &str| TimelineEntry {
            record_id: id.to_string(),
            date_label: date.to_string(),
            title: id.to_string(),
            subtitle: None,
            badge: None,
            attachment_id: None,
            on_tap: None,
        };
        let mut items = vec![
            (Some(100), mk("r1", "2025-12-01")),
            (Some(300), mk("r3", "2025-12-03")),
            (Some(200), mk("r2", "2025-12-02")),
            (None, mk("r0", "2025-11-30")),
        ];
        sort_timeline_entries_desc(&mut items);
        let ids: Vec<&str> = items.iter().map(|(_, e)| e.record_id.as_str()).collect();
        assert_eq!(ids, vec!["r3", "r2", "r1", "r0"]);
    }

    #[test]
    fn valid_attachment_id_enforces_lowercase_64_hex() {
        let good = "a".repeat(64);
        assert_eq!(
            valid_attachment_id(&HolmValue::Text(good.clone())),
            Some(good)
        );
        assert_eq!(valid_attachment_id(&HolmValue::Text("A".repeat(64))), None);
        assert_eq!(
            valid_attachment_id(&HolmValue::Text(format!("holm-media://{}", "a".repeat(64)))),
            None
        );
        assert_eq!(valid_attachment_id(&HolmValue::Text("short".into())), None);
    }
}
