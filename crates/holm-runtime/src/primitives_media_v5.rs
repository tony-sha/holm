//! Pure deterministic runtime helpers for v0.5.0 WS-E Rich Media Interaction v1 primitives:
//! - [`ImagePinboard`]: normalized `[0, 1]` coordinates, edge-flip classification, strict
//!   primary-key lookup (`_id` -> `record_id` -> `id`), bare-field & static-title fallback
//! - [`Filmstrip`]: date-sorted multi-photo timeline strip with honest `has_thumb` & `on_tap`
//! - [`CompareSlider`]: single-record dual-image mode & dual-record self-pick mode
//!
//! Designed to be wired directly into `crates/holm-runtime/src/arena.rs` by the Integrator.
//! Strictly flat output structs (zero `Vec<Vec<T>>`, zero `Map<K, Vec<T>>`) and zero network I/O.

use std::collections::{BTreeMap, BTreeSet};

use holm_expr::{EvalClock, RowEvalContext};
use holm_ir::{HolmValue, Tone};

use crate::arena::{
    eval_row_display_tmpl, ComparePairItem, FilmstripItem, PinboardPin, ResolvedActionBinding,
};
use crate::primitives_gamify::{
    extract_valid_attachment_id, holm_value_to_local_date, is_valid_hex_attachment_id,
};
use crate::value::holm_map_to_expr;

/// Formats a [`HolmValue`] as a human-readable string (empty for `Null` / non-finite floats).
fn value_to_display(val: &HolmValue) -> String {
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

/// Edge proximity threshold for flipping `ImagePinboard` callout bubbles inward (INV-11).
pub const PIN_EDGE_LEFT_THRESHOLD: f64 = 0.15;
pub const PIN_EDGE_RIGHT_THRESHOLD: f64 = 0.85;

/// Side classification for a pin's normalized X position to prevent callout clipping.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinEdgeSide {
    Left,
    Center,
    Right,
}

/// Classifies normalized `x ∈ [0.0, 1.0]` for inward bubble flipping.
#[must_use]
pub fn classify_pin_edge(x_norm: f64) -> PinEdgeSide {
    if !x_norm.is_finite() {
        return PinEdgeSide::Center;
    }
    let clamped = x_norm.clamp(0.0, 1.0);
    if clamped < PIN_EDGE_LEFT_THRESHOLD {
        PinEdgeSide::Left
    } else if clamped > PIN_EDGE_RIGHT_THRESHOLD {
        PinEdgeSide::Right
    } else {
        PinEdgeSide::Center
    }
}

/// Strict INV-11 record primary key resolver: `_id` -> `record_id` -> `id` -> fallback.
#[must_use]
pub fn resolve_record_id(row: &BTreeMap<String, HolmValue>, fallback_idx: usize) -> String {
    row.get("_id")
        .or_else(|| row.get("record_id"))
        .or_else(|| row.get("id"))
        .map(value_to_display)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("row_{fallback_idx}"))
}

/// Clamps a candidate coordinate value into `[0.0, 1.0]`. Returns `None` for non-numeric or non-finite values.
#[must_use]
pub fn extract_normalized_coord(val: &HolmValue) -> Option<f64> {
    let raw = match val {
        HolmValue::Float(f) => *f,
        HolmValue::Int(i) => *i as f64,
        HolmValue::Text(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    if !raw.is_finite() {
        return None;
    }
    Some(raw.clamp(0.0, 1.0))
}

/// Parses an optional semantic tone string stored in a record field.
#[must_use]
pub fn parse_pin_tone(val: &HolmValue) -> Option<Tone> {
    let raw = value_to_display(val);
    match raw.trim().to_ascii_lowercase().as_str() {
        "neutral" => Some(Tone::Neutral),
        "positive" | "green" | "success" => Some(Tone::Positive),
        "warning" | "amber" | "orange" => Some(Tone::Warning),
        "danger" | "negative" | "red" | "error" => Some(Tone::Danger),
        "accent" | "primary" | "info" | "blue" => Some(Tone::Accent),
        _ => None,
    }
}

/// Evaluates a bare field name, `{{...}}` template, or static label with dangling separator cleanup.
fn eval_field_or_template(
    tmpl: &str,
    row: &BTreeMap<String, HolmValue>,
    clock: EvalClock,
) -> Option<String> {
    let trimmed = tmpl.trim();
    if trimmed.is_empty() {
        return None;
    }
    let fields = holm_map_to_expr(row).unwrap_or_default();
    let ctx = RowEvalContext::new(clock).with_fields(fields);
    let rendered = eval_row_display_tmpl(trimmed, &ctx).unwrap_or_else(|_| {
        row.get(trimmed)
            .map(value_to_display)
            .unwrap_or_else(|| trimmed.to_string())
    });
    let cleaned = rendered.trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

/// Input parameters for [`evaluate_image_pinboard`].
pub struct ImagePinboardEvalInput<'a> {
    pub rows: &'a [BTreeMap<String, HolmValue>],
    pub base_media_field: Option<&'a str>,
    pub base_attachment_id: Option<&'a str>,
    pub x_field: &'a str,
    pub y_field: &'a str,
    pub label: &'a str,
    pub note_field: Option<&'a str>,
    pub tone_field: Option<&'a str>,
    pub title: Option<&'a str>,
    pub on_pin_add: Option<ResolvedActionBinding>,
    pub clock: EvalClock,
}

/// Resolved output bundle for `FlatNodeKind::ImagePinboard`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedImagePinboard {
    pub title: Option<String>,
    pub base_attachment_id: Option<String>,
    pub pins: Vec<PinboardPin>,
    pub on_pin_add: Option<ResolvedActionBinding>,
}

/// Evaluates an `ImagePinboard` node into flat normalized pins with strict `_id` precedence.
#[must_use]
pub fn evaluate_image_pinboard(
    input: &ImagePinboardEvalInput<'_>,
    mut on_pin_tap_builder: impl FnMut(
        usize,
        &BTreeMap<String, HolmValue>,
        &str,
    ) -> Option<ResolvedActionBinding>,
) -> ResolvedImagePinboard {
    let resolved_base_id = input
        .base_attachment_id
        .map(str::trim)
        .filter(|id| is_valid_hex_attachment_id(id))
        .map(ToOwned::to_owned)
        .or_else(|| {
            let field = input.base_media_field?;
            input
                .rows
                .iter()
                .find_map(|row| row.get(field).and_then(extract_valid_attachment_id))
        });

    let mut pins = Vec::new();
    for (idx, row) in input.rows.iter().enumerate() {
        let Some(x_norm) = row.get(input.x_field).and_then(extract_normalized_coord) else {
            continue;
        };
        let Some(y_norm) = row.get(input.y_field).and_then(extract_normalized_coord) else {
            continue;
        };

        let record_id = resolve_record_id(row, idx);
        let label = eval_field_or_template(input.label, row, input.clock)
            .unwrap_or_else(|| format!("标记 {}", idx + 1));
        let note = input
            .note_field
            .and_then(|field| eval_field_or_template(field, row, input.clock));
        let tone = input
            .tone_field
            .and_then(|field| row.get(field))
            .and_then(parse_pin_tone);
        let on_tap = on_pin_tap_builder(idx, row, &record_id);

        pins.push(PinboardPin {
            record_id,
            label,
            note,
            x_norm,
            y_norm,
            tone,
            on_tap,
        });
    }

    ResolvedImagePinboard {
        title: input
            .title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        base_attachment_id: resolved_base_id,
        pins,
        on_pin_add: input.on_pin_add.clone(),
    }
}

/// Input parameters for [`evaluate_filmstrip`].
pub struct FilmstripEvalInput<'a> {
    pub rows: &'a [BTreeMap<String, HolmValue>],
    pub media_field: &'a str,
    pub date_field: &'a str,
    pub caption: Option<&'a str>,
    pub title: Option<&'a str>,
    pub tone: Option<Tone>,
    pub available_thumb_ids: &'a BTreeSet<String>,
    pub clock: EvalClock,
}

/// Resolved output bundle for `FlatNodeKind::Filmstrip`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedFilmstrip {
    pub title: Option<String>,
    pub tone: Option<Tone>,
    pub items: Vec<FilmstripItem>,
}

/// Evaluates a `Filmstrip` node sorted chronologically ascending by `date_field`.
#[must_use]
pub fn evaluate_filmstrip(
    input: &FilmstripEvalInput<'_>,
    mut on_tap_builder: impl FnMut(
        usize,
        &BTreeMap<String, HolmValue>,
        &str,
    ) -> Option<ResolvedActionBinding>,
) -> ResolvedFilmstrip {
    let mut keyed: Vec<(i64, String, FilmstripItem)> = Vec::with_capacity(input.rows.len());

    for (idx, row) in input.rows.iter().enumerate() {
        let record_id = resolve_record_id(row, idx);
        let attachment_id = row
            .get(input.media_field)
            .and_then(extract_valid_attachment_id);
        let has_thumb = attachment_id
            .as_deref()
            .is_some_and(|id| input.available_thumb_ids.contains(id));

        let (sort_key, date_label) = match row.get(input.date_field) {
            Some(HolmValue::TimestampMs(ms)) | Some(HolmValue::Int(ms)) => {
                let label = holm_value_to_local_date(
                    &HolmValue::TimestampMs(*ms),
                    input.clock.tz_offset_secs,
                )
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_default();
                (*ms, label)
            }
            Some(val) => {
                if let Some(d) = holm_value_to_local_date(val, input.clock.tz_offset_secs) {
                    let ts = d
                        .and_hms_opt(0, 0, 0)
                        .map_or(0, |dt| dt.and_utc().timestamp_millis());
                    (ts, d.format("%Y-%m-%d").to_string())
                } else {
                    (i64::MAX, value_to_display(val).trim().to_string())
                }
            }
            None => (i64::MAX, String::new()),
        };

        let caption = input
            .caption
            .and_then(|tmpl| eval_field_or_template(tmpl, row, input.clock));
        let on_tap = on_tap_builder(idx, row, &record_id);

        keyed.push((
            sort_key,
            record_id.clone(),
            FilmstripItem {
                record_id,
                attachment_id,
                date_label,
                caption,
                has_thumb,
                on_tap,
            },
        ));
    }

    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    ResolvedFilmstrip {
        title: input
            .title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        tone: input.tone,
        items: keyed.into_iter().map(|(_, _, item)| item).collect(),
    }
}

/// Input parameters for [`evaluate_compare_slider`].
pub struct CompareSliderEvalInput<'a> {
    pub rows: &'a [BTreeMap<String, HolmValue>],
    /// When `Some`, activates dual-record self-pick mode where each `ComparePairItem`
    /// represents one selectable record photo (stored in `after_attachment_id`, or `before` empty).
    pub media_field: Option<&'a str>,
    pub before_media_field: Option<&'a str>,
    pub after_media_field: Option<&'a str>,
    pub before_text_field: Option<&'a str>,
    pub after_text_field: Option<&'a str>,
    pub before_label: Option<&'a str>,
    pub after_label: Option<&'a str>,
    pub date_field: Option<&'a str>,
    pub title: Option<&'a str>,
    pub allow_export_card: Option<bool>,
    pub clock: EvalClock,
}

/// Resolved output bundle for `FlatNodeKind::CompareSlider`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedCompareSlider {
    pub title: Option<String>,
    pub before_label: Option<String>,
    pub after_label: Option<String>,
    pub allow_export_card: bool,
    pub dual_record_mode: bool,
    pub pairs: Vec<ComparePairItem>,
}

/// Evaluates a `CompareSlider` node in either:
/// - **Dual-record self-pick mode** (`media_field.is_some()`): each record becomes a selectable
///   photo entry with its 64-hex attachment ID placed in `after_attachment_id`, sorted oldest-first.
/// - **Single-record dual-image mode** (`before_media_field` / `after_media_field`): each record
///   produces a `ComparePairItem` holding both `before_attachment_id` and `after_attachment_id`.
#[must_use]
pub fn evaluate_compare_slider(input: &CompareSliderEvalInput<'_>) -> ResolvedCompareSlider {
    let dual_record_mode = input.media_field.is_some_and(|f| !f.trim().is_empty());

    let mut keyed: Vec<(i64, String, ComparePairItem)> = Vec::new();

    for (idx, row) in input.rows.iter().enumerate() {
        let record_id = resolve_record_id(row, idx);
        let (sort_key, date_label) = match input.date_field.and_then(|f| row.get(f)) {
            Some(val) => {
                if let Some(d) = holm_value_to_local_date(val, input.clock.tz_offset_secs) {
                    let ts = d
                        .and_hms_opt(0, 0, 0)
                        .map_or(0, |dt| dt.and_utc().timestamp_millis());
                    (ts, Some(d.format("%Y-%m-%d").to_string()))
                } else {
                    let s = value_to_display(val).trim().to_string();
                    (i64::MAX, if s.is_empty() { None } else { Some(s) })
                }
            }
            None => (i64::MAX, None),
        };

        let item_title = row
            .get("title")
            .or_else(|| row.get("name"))
            .or_else(|| row.get("label"))
            .or_else(|| row.get("caption"))
            .map(value_to_display)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let (before_attachment_id, after_attachment_id) = if dual_record_mode {
            let media_id = input
                .media_field
                .and_then(|f| row.get(f))
                .and_then(extract_valid_attachment_id);
            (None, media_id)
        } else {
            let before_id = input
                .before_media_field
                .and_then(|f| row.get(f))
                .and_then(extract_valid_attachment_id);
            let after_id = input
                .after_media_field
                .and_then(|f| row.get(f))
                .and_then(extract_valid_attachment_id);
            (before_id, after_id)
        };

        let before_text = input
            .before_text_field
            .and_then(|f| row.get(f))
            .map(value_to_display)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let after_text = input
            .after_text_field
            .and_then(|f| row.get(f))
            .map(value_to_display)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        keyed.push((
            sort_key,
            record_id.clone(),
            ComparePairItem {
                record_id,
                before_attachment_id,
                after_attachment_id,
                before_text,
                after_text,
                date_label,
                title: item_title,
            },
        ));
    }

    if dual_record_mode {
        keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    }

    ResolvedCompareSlider {
        title: input
            .title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        before_label: input
            .before_label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        after_label: input
            .after_label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        allow_export_card: input.allow_export_card.unwrap_or(false),
        dual_record_mode,
        pairs: keyed.into_iter().map(|(_, _, p)| p).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(pairs: &[(&str, HolmValue)]) -> BTreeMap<String, HolmValue> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect()
    }

    #[test]
    fn pinboard_prioritizes_underscore_id_clamps_coords_and_cleans_separators() {
        let base_hex = "b".repeat(64);
        let r1 = row(&[
            ("_id", HolmValue::Text("01ULID_REAL_1".into())),
            ("record_id", HolmValue::Text("legacy_1".into())),
            ("id", HolmValue::Text("bad_1".into())),
            ("x", HolmValue::Float(0.35)),
            ("y", HolmValue::Float(0.62)),
            ("title", HolmValue::Text("花盆位置".into())),
            ("note", HolmValue::Text("".into())),
            ("tone", HolmValue::Text("positive".into())),
        ]);
        let r2 = row(&[
            ("record_id", HolmValue::Text("legacy_2".into())),
            ("x", HolmValue::Float(1.4)),
            ("y", HolmValue::Float(-0.2)),
            ("title", HolmValue::Text("右边缘".into())),
        ]);
        let r3 = row(&[
            ("id", HolmValue::Text("fallback_3".into())),
            ("x", HolmValue::Float(f64::NAN)),
            ("y", HolmValue::Float(0.5)),
        ]);

        let out = evaluate_image_pinboard(
            &ImagePinboardEvalInput {
                rows: &[r1, r2, r3],
                base_media_field: None,
                base_attachment_id: Some(&base_hex),
                x_field: "x",
                y_field: "y",
                label: "{{title}} · {{note}}",
                note_field: Some("note"),
                tone_field: Some("tone"),
                title: Some("阳台布局"),
                on_pin_add: None,
                clock: EvalClock::new(1_781_092_800_000, 0),
            },
            |_, _, rec_id| {
                Some(ResolvedActionBinding {
                    action: "edit_pin".into(),
                    params: BTreeMap::from([("record_id".into(), HolmValue::Text(rec_id.into()))]),
                    confirm: None,
                })
            },
        );

        assert_eq!(out.base_attachment_id.as_deref(), Some(base_hex.as_str()));
        assert_eq!(out.pins.len(), 2); // NaN skipped
        assert_eq!(out.pins[0].record_id, "01ULID_REAL_1");
        assert_eq!(out.pins[0].label, "花盆位置"); // dangling " · " stripped
        assert_eq!(out.pins[0].note, None);
        assert_eq!(out.pins[0].tone, Some(Tone::Positive));
        assert_eq!(
            out.pins[0]
                .on_tap
                .as_ref()
                .and_then(|b| b.params.get("record_id")),
            Some(&HolmValue::Text("01ULID_REAL_1".into()))
        );
        assert_eq!(out.pins[1].record_id, "legacy_2");
        assert_eq!(out.pins[1].x_norm, 1.0);
        assert_eq!(out.pins[1].y_norm, 0.0);
        assert_eq!(classify_pin_edge(0.05), PinEdgeSide::Left);
        assert_eq!(classify_pin_edge(0.50), PinEdgeSide::Center);
        assert_eq!(classify_pin_edge(0.95), PinEdgeSide::Right);
    }

    #[test]
    fn filmstrip_sorts_by_date_ascending_and_marks_missing_thumbs_honestly() {
        let hex1 = "1".repeat(64);
        let hex2 = "2".repeat(64);
        let mut thumbs = BTreeSet::new();
        thumbs.insert(hex1.clone());

        let rows = vec![
            row(&[
                ("_id", HolmValue::Text("r_late".into())),
                ("photo", HolmValue::Text(hex2.clone())),
                ("taken_at", HolmValue::Text("2026-06-15".into())),
                ("caption", HolmValue::Text("第十五天".into())),
            ]),
            row(&[
                ("_id", HolmValue::Text("r_early".into())),
                ("photo", HolmValue::Text(hex1.clone())),
                ("taken_at", HolmValue::Text("2026-06-01".into())),
                ("caption", HolmValue::Text("第一天".into())),
            ]),
        ];

        let out = evaluate_filmstrip(
            &FilmstripEvalInput {
                rows: &rows,
                media_field: "photo",
                date_field: "taken_at",
                caption: Some("caption"),
                title: Some("成长记录"),
                tone: Some(Tone::Accent),
                available_thumb_ids: &thumbs,
                clock: EvalClock::new(1_781_092_800_000, 0),
            },
            |_, _, _| None,
        );

        assert_eq!(out.items.len(), 2);
        assert_eq!(out.items[0].record_id, "r_early");
        assert!(out.items[0].has_thumb);
        assert_eq!(out.items[0].caption.as_deref(), Some("第一天"));
        assert_eq!(out.items[1].record_id, "r_late");
        assert!(!out.items[1].has_thumb);
        assert_eq!(out.items[1].attachment_id.as_deref(), Some(hex2.as_str()));
    }

    #[test]
    fn compare_slider_supports_single_record_pair_and_dual_record_modes() {
        let before_hex = "a".repeat(64);
        let after_hex = "c".repeat(64);
        let single_rows = vec![row(&[
            ("_id", HolmValue::Text("p1".into())),
            ("before_img", HolmValue::Text(before_hex.clone())),
            ("after_img", HolmValue::Text(after_hex.clone())),
            ("date", HolmValue::Text("2026-06-10".into())),
            ("title", HolmValue::Text("卧室改造".into())),
        ])];

        let single = evaluate_compare_slider(&CompareSliderEvalInput {
            rows: &single_rows,
            media_field: None,
            before_media_field: Some("before_img"),
            after_media_field: Some("after_img"),
            before_text_field: None,
            after_text_field: None,
            before_label: Some("改造前"),
            after_label: Some("改造后"),
            date_field: Some("date"),
            title: Some("前后对比"),
            allow_export_card: Some(true),
            clock: EvalClock::new(1_781_092_800_000, 0),
        });
        assert!(!single.dual_record_mode);
        assert!(single.allow_export_card);
        assert_eq!(
            single.pairs[0].before_attachment_id.as_deref(),
            Some(before_hex.as_str())
        );
        assert_eq!(
            single.pairs[0].after_attachment_id.as_deref(),
            Some(after_hex.as_str())
        );

        let dual_rows = vec![
            row(&[
                ("_id", HolmValue::Text("d2".into())),
                ("photo", HolmValue::Text(after_hex.clone())),
                ("date", HolmValue::Text("2026-07-01".into())),
            ]),
            row(&[
                ("_id", HolmValue::Text("d1".into())),
                ("photo", HolmValue::Text(before_hex.clone())),
                ("date", HolmValue::Text("2026-05-01".into())),
            ]),
        ];
        let dual = evaluate_compare_slider(&CompareSliderEvalInput {
            rows: &dual_rows,
            media_field: Some("photo"),
            before_media_field: None,
            after_media_field: None,
            before_text_field: None,
            after_text_field: None,
            before_label: None,
            after_label: None,
            date_field: Some("date"),
            title: None,
            allow_export_card: None,
            clock: EvalClock::new(1_781_092_800_000, 0),
        });
        assert!(dual.dual_record_mode);
        assert!(!dual.allow_export_card);
        assert_eq!(dual.pairs[0].record_id, "d1");
        assert_eq!(
            dual.pairs[0].after_attachment_id.as_deref(),
            Some(before_hex.as_str())
        );
        assert_eq!(dual.pairs[1].record_id, "d2");
        assert_eq!(
            dual.pairs[1].after_attachment_id.as_deref(),
            Some(after_hex.as_str())
        );

        let text_rows = vec![row(&[
            ("_id", HolmValue::Text("dj1".into())),
            ("title", HolmValue::Text("跨团队重构".into())),
            ("thesis", HolmValue::Text("预计两周理顺核心链路".into())),
            (
                "actual_outcome",
                HolmValue::Text("三周上线，接口稳定".into()),
            ),
            ("decided_at", HolmValue::Text("2026-06-15".into())),
        ])];
        let text_cmp = evaluate_compare_slider(&CompareSliderEvalInput {
            rows: &text_rows,
            media_field: None,
            before_media_field: None,
            after_media_field: None,
            before_text_field: Some("thesis"),
            after_text_field: Some("actual_outcome"),
            before_label: Some("当时判断"),
            after_label: Some("实际结果"),
            date_field: Some("decided_at"),
            title: Some("当时 vs 现在"),
            allow_export_card: None,
            clock: EvalClock::new(1_781_092_800_000, 0),
        });
        assert!(!text_cmp.dual_record_mode);
        assert_eq!(text_cmp.pairs.len(), 1);
        assert_eq!(
            text_cmp.pairs[0].before_text.as_deref(),
            Some("预计两周理顺核心链路")
        );
        assert_eq!(
            text_cmp.pairs[0].after_text.as_deref(),
            Some("三周上线，接口稳定")
        );
        assert!(text_cmp.pairs[0].before_attachment_id.is_none());
        assert!(text_cmp.pairs[0].after_attachment_id.is_none());
    }
}
