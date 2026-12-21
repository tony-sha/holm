//! Pure deterministic runtime helpers for v0.4.0 WS-D gamification & local media primitives:
//! - [`StampGrid`]: rolling calendar cells + accurate `current_streak` / `longest_streak`
//! - [`RandomPicker`]: flattened candidate list (static or query-backed, <= 64) + unbiased draw
//! - [`MediaGallery`]: validated 64-hex `attachment_id` extraction + thumbnail presence check
//!
//! Designed to be plugged directly into `crates/holm-runtime/src/arena.rs` by the Integrator.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Duration, FixedOffset, NaiveDate, TimeZone};
use holm_expr::EvalClock;
use holm_ir::HolmValue;

use crate::arena::{MediaGalleryItem, PickerCandidate, ResolvedActionBinding, StampCell};

/// Maximum static or query-derived candidate count accepted by `RandomPicker`.
pub const MAX_PICKER_CANDIDATES: usize = 64;

/// Default rolling day window rendered by `StampGrid`.
pub const DEFAULT_STAMP_TARGET_COUNT: u32 = 30;

/// Maximum rolling day window accepted by `StampGrid`.
pub const MAX_STAMP_TARGET_COUNT: u32 = 366;

/// Output of [`compute_stamp_grid`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputedStampGrid {
    pub cells: Vec<StampCell>,
    pub target_count: u32,
    pub stamped_count: u32,
    pub current_streak: u32,
    pub longest_streak: u32,
}

/// Validates that `id` is strictly a 64-character lowercase ASCII hex SHA-256 digest.
#[must_use]
pub fn is_valid_hex_attachment_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Extracts a validated 64-hex attachment ID from a [`HolmValue`].
#[must_use]
pub fn extract_valid_attachment_id(val: &HolmValue) -> Option<String> {
    match val {
        HolmValue::Text(s) => {
            let trimmed = s.trim();
            if is_valid_hex_attachment_id(trimmed) {
                Some(trimmed.to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Converts a [`HolmValue`] (epoch ms timestamp or ISO date string) to a `NaiveDate` in `tz_offset_secs`.
#[must_use]
pub fn holm_value_to_local_date(val: &HolmValue, tz_offset_secs: i32) -> Option<NaiveDate> {
    match val {
        HolmValue::TimestampMs(ms) | HolmValue::Int(ms) => {
            let offset = FixedOffset::east_opt(tz_offset_secs)
                .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC offset"));
            offset
                .timestamp_millis_opt(*ms)
                .single()
                .map(|dt| dt.date_naive())
        }
        HolmValue::Text(s) => {
            let trimmed = s.trim();
            if trimmed.len() >= 10 {
                NaiveDate::parse_from_str(&trimmed[..10], "%Y-%m-%d").ok()
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Returns the local calendar date corresponding to `clock`.
#[must_use]
pub fn clock_local_date(clock: EvalClock) -> NaiveDate {
    let offset = FixedOffset::east_opt(clock.tz_offset_secs)
        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC offset"));
    offset
        .timestamp_millis_opt(clock.now_ms)
        .single()
        .map(|dt| dt.date_naive())
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).expect("valid fallback date"))
}

/// Computes a full rolling `target_count`-day stamp grid ending at `clock`'s local today,
/// together with accurate `current_streak` (ending today or yesterday) and all-time `longest_streak`.
#[must_use]
pub fn compute_stamp_grid(
    rows: &[BTreeMap<String, HolmValue>],
    date_field: &str,
    target_count: Option<u32>,
    clock: EvalClock,
) -> ComputedStampGrid {
    let clamped_target = target_count
        .unwrap_or(DEFAULT_STAMP_TARGET_COUNT)
        .clamp(1, MAX_STAMP_TARGET_COUNT);

    let mut stamped_dates: BTreeSet<NaiveDate> = BTreeSet::new();
    for row in rows {
        if let Some(date) = row
            .get(date_field)
            .and_then(|v| holm_value_to_local_date(v, clock.tz_offset_secs))
        {
            stamped_dates.insert(date);
        }
    }

    let today = clock_local_date(clock);
    let mut cells = Vec::with_capacity(clamped_target as usize);
    let mut stamped_count: u32 = 0;

    for offset in (0..clamped_target).rev() {
        let day = today - Duration::days(i64::from(offset));
        let stamped = stamped_dates.contains(&day);
        if stamped {
            stamped_count = stamped_count.saturating_add(1);
        }
        cells.push(StampCell {
            date_iso: day.format("%Y-%m-%d").to_string(),
            stamped,
            label: day.format("%m/%d").to_string(),
        });
    }

    let current_streak = compute_current_streak(&stamped_dates, today);
    let longest_streak = compute_longest_streak(&stamped_dates);

    ComputedStampGrid {
        cells,
        target_count: clamped_target,
        stamped_count,
        current_streak,
        longest_streak,
    }
}

/// Counts consecutive stamped days ending at `today` (or `today - 1` if today is not yet stamped).
#[must_use]
pub fn compute_current_streak(stamped_dates: &BTreeSet<NaiveDate>, today: NaiveDate) -> u32 {
    let mut cursor = if stamped_dates.contains(&today) {
        today
    } else if stamped_dates.contains(&(today - Duration::days(1))) {
        today - Duration::days(1)
    } else {
        return 0;
    };

    let mut streak: u32 = 0;
    while stamped_dates.contains(&cursor) {
        streak = streak.saturating_add(1);
        cursor -= Duration::days(1);
    }
    streak
}

/// Counts the longest run of consecutive calendar days across all stamped dates.
#[must_use]
pub fn compute_longest_streak(stamped_dates: &BTreeSet<NaiveDate>) -> u32 {
    let mut longest: u32 = 0;
    let mut current: u32 = 0;
    let mut prev: Option<NaiveDate> = None;

    for &day in stamped_dates {
        if let Some(p) = prev {
            if day == p + Duration::days(1) {
                current = current.saturating_add(1);
            } else {
                current = 1;
            }
        } else {
            current = 1;
        }
        if current > longest {
            longest = current;
        }
        prev = Some(day);
    }
    longest
}

/// Flattens either static `options` or evaluated query `rows` into bounded [`PickerCandidate`]s.
/// Guarantees at most [`MAX_PICKER_CANDIDATES`] non-empty candidates.
#[must_use]
pub fn resolve_picker_candidates(
    static_options: Option<&[String]>,
    query_rows: Option<&[BTreeMap<String, HolmValue>]>,
    label_field: Option<&str>,
) -> Vec<PickerCandidate> {
    if let Some(opts) = static_options {
        return opts
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .take(MAX_PICKER_CANDIDATES)
            .enumerate()
            .map(|(i, s)| PickerCandidate {
                id: format!("opt_{i}"),
                label: s.to_string(),
                value: s.to_string(),
            })
            .collect();
    }

    if let Some(rows) = query_rows {
        return rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                let raw = label_field
                    .and_then(|f| row.get(f))
                    .or_else(|| row.get("title"))
                    .or_else(|| row.get("name"))?;
                let display = holm_value_to_label(raw);
                if display.trim().is_empty() {
                    return None;
                }
                let id = row
                    .get("_id")
                    .or_else(|| row.get("record_id"))
                    .or_else(|| row.get("id"))
                    .map(holm_value_to_label)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("row_{i}"));
                Some(PickerCandidate {
                    id,
                    label: display.clone(),
                    value: display,
                })
            })
            .take(MAX_PICKER_CANDIDATES)
            .collect();
    }

    Vec::new()
}

/// Selects a uniformly distributed index in `0..len` from a caller-provided 64-bit seed
/// using SplitMix64 mixing + Lemire's fast unbiased range reduction (no modulo bias).
#[must_use]
pub fn pick_unbiased_index(len: usize, seed: u64) -> Option<usize> {
    if len == 0 {
        return None;
    }
    if len == 1 {
        return Some(0);
    }
    let mixed = splitmix64(seed);
    let idx = ((u128::from(mixed) * u128::from(len as u64)) >> 64) as usize;
    Some(idx.min(len - 1))
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn holm_value_to_label(val: &HolmValue) -> String {
    match val {
        HolmValue::Text(s) => s.clone(),
        HolmValue::Int(n) => n.to_string(),
        HolmValue::Float(f) => {
            if f.is_finite() {
                if f.fract() == 0.0 {
                    format!("{f:.0}")
                } else {
                    format!("{f}")
                }
            } else {
                String::new()
            }
        }
        HolmValue::Bool(b) => b.to_string(),
        HolmValue::TimestampMs(ms) => ms.to_string(),
        HolmValue::Null => String::new(),
    }
}

/// Builds [`MediaGalleryItem`] rows from query results, enforcing strict 64-hex `attachment_id`
/// format and marking `has_thumb` honestly from `available_thumb_ids`.
#[must_use]
pub fn build_media_gallery_items(
    rows: &[BTreeMap<String, HolmValue>],
    media_field: &str,
    caption_field: Option<&str>,
    date_field: Option<&str>,
    tz_offset_secs: i32,
    available_thumb_ids: &BTreeSet<String>,
    mut on_tap_builder: impl FnMut(usize, &BTreeMap<String, HolmValue>) -> Option<ResolvedActionBinding>,
) -> Vec<MediaGalleryItem> {
    rows.iter()
        .enumerate()
        .map(|(idx, row)| {
            let record_id = row
                .get("_id")
                .or_else(|| row.get("record_id"))
                .or_else(|| row.get("id"))
                .map(holm_value_to_label)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("row_{idx}"));
            let attachment_id = row.get(media_field).and_then(extract_valid_attachment_id);
            let has_thumb = attachment_id
                .as_deref()
                .is_some_and(|id| available_thumb_ids.contains(id));
            let caption = caption_field
                .and_then(|f| row.get(f))
                .map(holm_value_to_label)
                .filter(|s| !s.is_empty());
            let date_label = date_field
                .and_then(|f| row.get(f))
                .and_then(|v| holm_value_to_local_date(v, tz_offset_secs))
                .map(|d| d.format("%Y-%m-%d").to_string());
            MediaGalleryItem {
                record_id,
                attachment_id,
                caption,
                date_label,
                has_thumb,
                on_tap: on_tap_builder(idx, row),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_with_date(iso: &str) -> BTreeMap<String, HolmValue> {
        let mut map = BTreeMap::new();
        map.insert("logged_at".to_string(), HolmValue::Text(iso.to_string()));
        map
    }

    #[test]
    fn stamp_grid_computes_rolling_window_and_accurate_streaks() {
        // 2026-06-10T12:00:00Z
        let clock = EvalClock::new(1_781_092_800_000, 0);
        let rows = vec![
            // Old 4-day streak (Jun 1..=Jun 4)
            row_with_date("2026-06-01"),
            row_with_date("2026-06-02"),
            row_with_date("2026-06-03"),
            row_with_date("2026-06-04"),
            // Gap on Jun 5..Jun 7
            // Active 3-day streak ending today (Jun 8..=Jun 10)
            row_with_date("2026-06-08"),
            row_with_date("2026-06-09"),
            row_with_date("2026-06-10"),
            // Duplicate stamp same day should not double count
            row_with_date("2026-06-10"),
        ];

        let grid = compute_stamp_grid(&rows, "logged_at", Some(10), clock);
        assert_eq!(grid.cells.len(), 10);
        assert_eq!(grid.target_count, 10);
        assert_eq!(grid.stamped_count, 7);
        assert_eq!(grid.current_streak, 3);
        assert_eq!(grid.longest_streak, 4);
        assert_eq!(grid.cells.first().unwrap().date_iso, "2026-06-01");
        assert!(grid.cells.first().unwrap().stamped);
        assert!(!grid.cells[4].stamped); // 2026-06-05
        assert_eq!(grid.cells.last().unwrap().date_iso, "2026-06-10");
        assert!(grid.cells.last().unwrap().stamped);
    }

    #[test]
    fn stamp_grid_preserves_streak_through_yesterday_and_resets_after_gap() {
        let clock = EvalClock::new(1_781_092_800_000, 0); // 2026-06-10
        let rows_yesterday = vec![row_with_date("2026-06-08"), row_with_date("2026-06-09")];
        let g1 = compute_stamp_grid(&rows_yesterday, "logged_at", Some(7), clock);
        assert_eq!(g1.current_streak, 2);
        assert_eq!(g1.longest_streak, 2);

        let rows_stale = vec![row_with_date("2026-06-07"), row_with_date("2026-06-08")];
        let g2 = compute_stamp_grid(&rows_stale, "logged_at", Some(7), clock);
        assert_eq!(g2.current_streak, 0);
        assert_eq!(g2.longest_streak, 2);
    }

    #[test]
    fn picker_candidates_filter_blanks_cap_at_64_and_pick_in_bounds() {
        let opts: Vec<String> = (0..80)
            .map(|i| {
                if i == 0 {
                    "   ".to_string()
                } else {
                    format!("Choice {i}")
                }
            })
            .collect();
        let cands = resolve_picker_candidates(Some(&opts), None, None);
        assert_eq!(cands.len(), MAX_PICKER_CANDIDATES);
        assert_eq!(cands[0].label, "Choice 1");

        assert_eq!(pick_unbiased_index(0, 42), None);
        assert_eq!(pick_unbiased_index(1, 42), Some(0));
        for seed in 0..128 {
            let idx = pick_unbiased_index(cands.len(), seed).unwrap();
            assert!(idx < cands.len());
        }
    }

    #[test]
    fn media_gallery_rejects_non_hex_and_sets_has_thumb_honestly() {
        let valid_id = "a".repeat(64);
        let mut r1 = BTreeMap::new();
        r1.insert("record_id".to_string(), HolmValue::Text("r1".to_string()));
        r1.insert("photo".to_string(), HolmValue::Text(valid_id.clone()));
        r1.insert(
            "caption".to_string(),
            HolmValue::Text("Tea house".to_string()),
        );
        r1.insert(
            "taken_at".to_string(),
            HolmValue::Text("2026-06-09".to_string()),
        );

        let mut r2 = BTreeMap::new();
        r2.insert("record_id".to_string(), HolmValue::Text("r2".to_string()));
        r2.insert(
            "photo".to_string(),
            HolmValue::Text("holm-media://not-allowed".to_string()),
        );

        let mut thumbs = BTreeSet::new();
        thumbs.insert(valid_id.clone());

        let items = build_media_gallery_items(
            &[r1, r2],
            "photo",
            Some("caption"),
            Some("taken_at"),
            0,
            &thumbs,
            |_, _| None,
        );
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].attachment_id.as_deref(), Some(valid_id.as_str()));
        assert!(items[0].has_thumb);
        assert_eq!(items[0].caption.as_deref(), Some("Tea house"));
        assert_eq!(items[0].date_label.as_deref(), Some("2026-06-09"));
        assert_eq!(items[1].attachment_id, None);
        assert!(!items[1].has_thumb);
    }
}
