//! Pure deterministic runtime helpers for v0.5.0 WS-F physical micro-interaction primitive
//! (`TactileDial`).
//!
//! Designed to be wired into `crates/holm-runtime/src/lib.rs` (`pub mod primitives_tactile;`)
//! and called from `crates/holm-runtime/src/arena.rs` by the Stage 2 Integrator.
//!
//! Guarantees:
//! - Exact step alignment with zero floating-point tail noise (e.g. `4.300000000000001` → `4.3`).
//! - Strict `[min, max]` clamping and `-0.0` normalization.
//! - Supports both `Form` entity field binding (`field`) and transient `Page` state binding
//!   (`state_key`), plus standalone display fallback.
//! - Humanizes bare `snake_case` field identifiers if a label is blank (INV-11).

use std::collections::BTreeMap;

use holm_ir::{HolmValue, Tone};

use crate::arena::{FlatNodeKind, ResolvedActionBinding};

/// Maximum decimal digits preserved when snapping/formatting dial values.
pub const MAX_DIAL_DECIMALS: usize = 10;

/// Fallback step size when an invalid/non-positive step is encountered defensively.
pub const DEFAULT_DIAL_FALLBACK_STEP: f64 = 1.0;

/// Binding mode resolved for a `TactileDial` node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialBindingMode {
    /// Bound to a numeric entity field inside a `Form`.
    Field(String),
    /// Bound to a transient `Page` state slot (`state.<key>`).
    StateKey(String),
    /// Unbound standalone dial (uses local value / `on_change` only).
    Standalone,
}

/// Complete resolved metadata bundle for a `TactileDial` node.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTactileDial {
    pub field: Option<String>,
    pub state_key: Option<String>,
    pub binding_mode: DialBindingMode,
    pub label: String,
    pub value: f64,
    pub value_display: String,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub fraction: f64,
    pub unit: Option<String>,
    pub tone: Option<Tone>,
    pub on_change: Option<ResolvedActionBinding>,
}

impl ResolvedTactileDial {
    /// Converts into the frozen Phase-0 [`FlatNodeKind::TactileDial`] variant.
    #[must_use]
    pub fn into_flat_node_kind(self) -> FlatNodeKind {
        FlatNodeKind::TactileDial {
            field: self.field,
            state_key: self.state_key,
            label: self.label,
            value: self.value,
            min: self.min,
            max: self.max,
            step: self.step,
            unit: self.unit,
            tone: self.tone,
            on_change: self.on_change,
        }
    }
}

/// Determines the significant decimal places of a finite floating-point literal (up to [`MAX_DIAL_DECIMALS`]).
///
/// Handles both standard decimals (`0.05` → `2`) and scientific notation (`1e-4` → `4`, `2.5e-3` → `4`).
#[must_use]
pub fn decimal_places_for_number(value: f64) -> usize {
    if !value.is_finite() || value == 0.0 {
        return 0;
    }
    let abs = value.abs();
    // Use Rust's shortest exact decimal representation (Ryu/Dragonbox).
    let s = format!("{abs}");
    let (mantissa, exp) = if let Some((m, e)) = s.split_once(['e', 'E']) {
        (m, e.parse::<isize>().unwrap_or(0))
    } else {
        (s.as_str(), 0)
    };
    let frac_len = mantissa
        .split_once('.')
        .map(|(_, frac)| frac.trim_end_matches('0').len())
        .unwrap_or(0);
    let places = (frac_len as isize) - exp;
    places.clamp(0, MAX_DIAL_DECIMALS as isize) as usize
}

/// Computes the canonical decimal precision for displaying/rounding values along `(min, max, step)`.
#[must_use]
pub fn dial_precision(min: f64, max: f64, step: f64) -> usize {
    decimal_places_for_number(step)
        .max(decimal_places_for_number(min))
        .max(decimal_places_for_number(max))
        .min(MAX_DIAL_DECIMALS)
}

/// Rounds `value` cleanly to `decimals` decimal places and normalizes `-0.0` to `0.0`.
#[must_use]
pub fn round_to_decimals(value: f64, decimals: usize) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    let clamped_dec = decimals.min(MAX_DIAL_DECIMALS);
    let factor = 10_f64.powi(clamped_dec as i32);
    let rounded = (value * factor).round() / factor;
    if rounded == 0.0 || !rounded.is_finite() {
        0.0
    } else {
        rounded
    }
}

/// Sanitizes `(min, max, step)` into safe finite bounds with `safe_min <= safe_max` and `safe_step > 0`.
#[must_use]
pub fn sanitize_dial_bounds(min: f64, max: f64, step: f64) -> (f64, f64, f64) {
    let safe_min = if min.is_finite() { min } else { 0.0 };
    let safe_max = if max.is_finite() && max >= safe_min {
        max
    } else {
        safe_min
    };
    let safe_step = if step.is_finite() && step > 0.0 {
        step
    } else {
        DEFAULT_DIAL_FALLBACK_STEP
    };
    (safe_min, safe_max, safe_step)
}

/// Snaps `raw` onto the exact `min + k * step` grid, clamps strictly into `[min, max]`,
/// and eliminates floating-point representation tails (e.g. `0.1 + 0.2 = 0.30000000000000004` → `0.3`).
#[must_use]
pub fn quantize_dial_value(raw: f64, min: f64, max: f64, step: f64) -> f64 {
    let (safe_min, safe_max, safe_step) = sanitize_dial_bounds(min, max, step);
    if !raw.is_finite() {
        return round_to_decimals(safe_min, dial_precision(safe_min, safe_max, safe_step));
    }
    let decimals = dial_precision(safe_min, safe_max, safe_step);
    let clamped = raw.clamp(safe_min, safe_max);
    let step_index = ((clamped - safe_min) / safe_step).round();
    let snapped = safe_min + step_index * safe_step;
    let bounded = snapped.clamp(safe_min, safe_max);
    let clean = round_to_decimals(bounded, decimals);
    // Final guard against rounding pushing 1 ULP outside [safe_min, safe_max].
    let final_val = clean.clamp(safe_min, safe_max);
    if final_val == 0.0 {
        0.0
    } else {
        final_val
    }
}

/// Advances `current` by `delta_steps` discrete ticks (positive or negative),
/// quantized cleanly and clamped to `[min, max]`.
#[must_use]
pub fn step_dial_value(current: f64, delta_steps: i64, min: f64, max: f64, step: f64) -> f64 {
    let (safe_min, safe_max, safe_step) = sanitize_dial_bounds(min, max, step);
    let base = quantize_dial_value(current, safe_min, safe_max, safe_step);
    let base_index = ((base - safe_min) / safe_step).round() as i64;
    let next_index = base_index.saturating_add(delta_steps);
    let candidate = safe_min + (next_index as f64) * safe_step;
    quantize_dial_value(candidate, safe_min, safe_max, safe_step)
}

/// Normalizes a dial value into `[0.0, 1.0]` for visual tick indicators and progress arcs.
#[must_use]
pub fn dial_fraction(value: f64, min: f64, max: f64) -> f64 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() || max <= min {
        return 0.0;
    }
    ((value - min) / (max - min)).clamp(0.0, 1.0)
}

/// Formats a dial value cleanly for monospace display without floating-point tails or `-0`.
#[must_use]
pub fn format_dial_value(value: f64, min: f64, max: f64, step: f64) -> String {
    let (safe_min, safe_max, safe_step) = sanitize_dial_bounds(min, max, step);
    let decimals = dial_precision(safe_min, safe_max, safe_step);
    let quantized = quantize_dial_value(value, safe_min, safe_max, safe_step);
    if decimals == 0 {
        format!("{quantized:.0}")
    } else {
        format!("{quantized:.decimals$}")
    }
}

/// Converts a [`HolmValue`] into a finite `f64` suitable for initializing a `TactileDial`.
#[must_use]
pub fn holm_value_to_dial_number(val: &HolmValue) -> Option<f64> {
    match val {
        HolmValue::Float(n) if n.is_finite() => Some(*n),
        HolmValue::Int(i) => Some(*i as f64),
        HolmValue::Text(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            trimmed.parse::<f64>().ok().filter(|n| n.is_finite())
        }
        _ => None,
    }
}

/// Determines whether a `TactileDial` binds to a `Form` field, a transient `state_key`, or neither.
///
/// When both are provided, `field` takes precedence inside forms because entity persistence
/// is explicit; callers may pass `field: None` outside forms to drive `state_key`.
#[must_use]
pub fn resolve_dial_binding(field: Option<&str>, state_key: Option<&str>) -> DialBindingMode {
    if let Some(f) = field.map(str::trim).filter(|s| !s.is_empty()) {
        DialBindingMode::Field(f.to_string())
    } else if let Some(k) = state_key.map(str::trim).filter(|s| !s.is_empty()) {
        DialBindingMode::StateKey(k.to_string())
    } else {
        DialBindingMode::Standalone
    }
}

/// Resolves the initial/current numeric value of a `TactileDial` from form drafts and page state.
#[must_use]
pub fn resolve_dial_value(
    field: Option<&str>,
    state_key: Option<&str>,
    form_values: Option<&BTreeMap<String, HolmValue>>,
    page_state: &BTreeMap<String, HolmValue>,
    min: f64,
    max: f64,
    step: f64,
) -> f64 {
    let from_form = field
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|f| form_values.and_then(|map| map.get(f)))
        .and_then(holm_value_to_dial_number);

    let from_state = state_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|k| page_state.get(k))
        .and_then(holm_value_to_dial_number);

    let raw = from_form.or(from_state).unwrap_or(min);
    quantize_dial_value(raw, min, max, step)
}

/// Humanizes a bare `snake_case` identifier into a friendly title when no static label is provided.
///
/// Strictly avoids exposing raw `_id` or leading/trailing underscores in user-facing UI (INV-11).
#[must_use]
pub fn humanize_bare_field(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('_');
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed
        .split(['_', '-'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => {
                    let mut word = String::new();
                    word.extend(first.to_uppercase());
                    word.push_str(chars.as_str());
                    word
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns a safe user-facing dial label with bare-field and static-title fallbacks (INV-11).
#[must_use]
pub fn resolve_dial_label(
    label: &str,
    field: Option<&str>,
    state_key: Option<&str>,
    is_en: bool,
) -> String {
    let trimmed = label.trim();
    if !trimmed.is_empty() {
        return trimmed.to_string();
    }
    if let Some(f) = field.map(humanize_bare_field).filter(|s| !s.is_empty()) {
        return f;
    }
    if let Some(k) = state_key.map(humanize_bare_field).filter(|s| !s.is_empty()) {
        return k;
    }
    if is_en {
        "Value".to_string()
    } else {
        "数值调节".to_string()
    }
}

/// Input bundle for [`resolve_tactile_dial`].
pub struct TactileDialEvalInput<'a> {
    pub field: Option<&'a str>,
    pub state_key: Option<&'a str>,
    pub label: &'a str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub unit: Option<&'a str>,
    pub tone: Option<Tone>,
    pub on_change: Option<ResolvedActionBinding>,
    pub form_values: Option<&'a BTreeMap<String, HolmValue>>,
    pub page_state: &'a BTreeMap<String, HolmValue>,
    pub is_en: bool,
}

/// Resolves a `ViewNodeKind::TactileDial` node into a fully quantized, display-ready bundle.
#[must_use]
pub fn resolve_tactile_dial(input: TactileDialEvalInput<'_>) -> ResolvedTactileDial {
    let (safe_min, safe_max, safe_step) = sanitize_dial_bounds(input.min, input.max, input.step);
    let clean_field = input
        .field
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let clean_state_key = input
        .state_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let binding_mode = resolve_dial_binding(clean_field.as_deref(), clean_state_key.as_deref());
    let value = resolve_dial_value(
        clean_field.as_deref(),
        clean_state_key.as_deref(),
        input.form_values,
        input.page_state,
        safe_min,
        safe_max,
        safe_step,
    );
    let value_display = format_dial_value(value, safe_min, safe_max, safe_step);
    let fraction = dial_fraction(value, safe_min, safe_max);
    let label = resolve_dial_label(
        input.label,
        clean_field.as_deref(),
        clean_state_key.as_deref(),
        input.is_en,
    );
    let unit = input
        .unit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    ResolvedTactileDial {
        field: clean_field,
        state_key: clean_state_key,
        binding_mode,
        label,
        value,
        value_display,
        min: safe_min,
        max: safe_max,
        step: safe_step,
        fraction,
        unit,
        tone: input.tone,
        on_change: input.on_change,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantizes_without_floating_point_tails() {
        // Classic IEEE-754 hazard: 0.1 + 0.1 + 0.1 == 0.30000000000000004
        let v = quantize_dial_value(0.1 + 0.2, 0.0, 10.0, 0.1);
        assert_eq!(v, 0.3);
        assert_eq!(format_dial_value(v, 0.0, 10.0, 0.1), "0.3");

        // Design doc example: 4.300000000000001 -> 4.3
        let v2 = quantize_dial_value(4.300000000000001, 0.0, 10.0, 0.1);
        assert_eq!(v2, 4.3);
        assert_eq!(format_dial_value(v2, 0.0, 10.0, 0.1), "4.3");

        // Repeated stepping with 0.05
        let mut cur = 0.0;
        for _ in 0..86 {
            cur = step_dial_value(cur, 1, 0.0, 10.0, 0.05);
        }
        assert_eq!(cur, 4.3);
        assert_eq!(format_dial_value(cur, 0.0, 10.0, 0.05), "4.30");

        // Quarter-step precision
        let q = quantize_dial_value(1.37, 0.0, 5.0, 0.25);
        assert_eq!(q, 1.25);
        assert_eq!(format_dial_value(q, 0.0, 5.0, 0.25), "1.25");

        // Scientific notation step (1e-3)
        assert_eq!(decimal_places_for_number(1e-3), 3);
        let micro = quantize_dial_value(0.0046, 0.0, 1.0, 1e-3);
        assert_eq!(micro, 0.005);
        assert_eq!(format_dial_value(micro, 0.0, 1.0, 1e-3), "0.005");
    }

    #[test]
    fn clamps_out_of_range_and_normalizes_negative_zero_and_non_finite() {
        assert_eq!(quantize_dial_value(-99.0, 0.0, 10.0, 0.5), 0.0);
        assert_eq!(quantize_dial_value(99.0, 0.0, 10.0, 0.5), 10.0);
        assert_eq!(quantize_dial_value(f64::NAN, 2.0, 8.0, 0.5), 2.0);
        assert_eq!(quantize_dial_value(f64::INFINITY, 2.0, 8.0, 0.5), 2.0);

        let neg_zero = quantize_dial_value(-0.0, -5.0, 5.0, 0.5);
        assert_eq!(neg_zero, 0.0);
        assert!(neg_zero.is_sign_positive());
        assert_eq!(format_dial_value(-0.0, -5.0, 5.0, 1.0), "0");

        // Stepping beyond max/min clamps cleanly
        assert_eq!(step_dial_value(9.5, 5, 0.0, 10.0, 0.5), 10.0);
        assert_eq!(step_dial_value(0.5, -5, 0.0, 10.0, 0.5), 0.0);
    }

    #[test]
    fn resolves_form_field_state_key_and_standalone_bindings() {
        let mut form = BTreeMap::new();
        form.insert("caffeine_mg".to_string(), HolmValue::Float(150.2));
        let mut state = BTreeMap::new();
        state.insert("daily_cups".to_string(), HolmValue::Int(4));

        // Form field binding takes precedence inside Form
        let form_dial = resolve_tactile_dial(TactileDialEvalInput {
            field: Some("caffeine_mg"),
            state_key: Some("daily_cups"),
            label: "咖啡因",
            min: 0.0,
            max: 500.0,
            step: 25.0,
            unit: Some("mg"),
            tone: Some(Tone::Accent),
            on_change: None,
            form_values: Some(&form),
            page_state: &state,
            is_en: false,
        });
        assert_eq!(
            form_dial.binding_mode,
            DialBindingMode::Field("caffeine_mg".to_string())
        );
        assert_eq!(form_dial.value, 150.0);
        assert_eq!(form_dial.value_display, "150");
        assert!((form_dial.fraction - 0.3).abs() < 1e-9);

        // State key binding drives transient page state
        let state_dial = resolve_tactile_dial(TactileDialEvalInput {
            field: None,
            state_key: Some("daily_cups"),
            label: "",
            min: 0.0,
            max: 10.0,
            step: 1.0,
            unit: Some("杯"),
            tone: None,
            on_change: Some(ResolvedActionBinding {
                action: "update_goal".to_string(),
                params: BTreeMap::new(),
                confirm: None,
            }),
            form_values: None,
            page_state: &state,
            is_en: true,
        });
        assert_eq!(
            state_dial.binding_mode,
            DialBindingMode::StateKey("daily_cups".to_string())
        );
        assert_eq!(state_dial.value, 4.0);
        assert_eq!(state_dial.label, "Daily Cups");
        assert!(state_dial.on_change.is_some());

        // Standalone with blank label falls back gracefully
        let standalone = resolve_tactile_dial(TactileDialEvalInput {
            field: None,
            state_key: None,
            label: "   ",
            min: 1.0,
            max: 5.0,
            step: 0.5,
            unit: None,
            tone: None,
            on_change: None,
            form_values: None,
            page_state: &BTreeMap::new(),
            is_en: false,
        });
        assert_eq!(standalone.binding_mode, DialBindingMode::Standalone);
        assert_eq!(standalone.label, "数值调节");
        assert_eq!(standalone.value, 1.0);
    }

    #[test]
    fn converts_string_numbers_and_ignores_invalid_text() {
        assert_eq!(
            holm_value_to_dial_number(&HolmValue::Text(" 3.5 ".to_string())),
            Some(3.5)
        );
        assert_eq!(
            holm_value_to_dial_number(&HolmValue::Text("abc".to_string())),
            None
        );
        assert_eq!(
            holm_value_to_dial_number(&HolmValue::Text("NaN".to_string())),
            None
        );
        assert_eq!(humanize_bare_field("sleep_hours"), "Sleep Hours");
        assert_eq!(humanize_bare_field("_raw_score_"), "Raw Score");
    }

    #[test]
    fn converts_into_flat_node_kind() {
        let resolved = resolve_tactile_dial(TactileDialEvalInput {
            field: Some("cups"),
            state_key: None,
            label: "目标杯数",
            min: 1.0,
            max: 12.0,
            step: 1.0,
            unit: Some("杯"),
            tone: Some(Tone::Positive),
            on_change: None,
            form_values: None,
            page_state: &BTreeMap::new(),
            is_en: false,
        });
        let flat = resolved.into_flat_node_kind();
        assert!(matches!(
            flat,
            FlatNodeKind::TactileDial {
                ref label,
                value,
                min,
                max,
                step,
                ..
            } if label == "目标杯数" && value == 1.0 && min == 1.0 && max == 12.0 && step == 1.0
        ));
    }
}
