//! Gate 1 & Gate 2 deterministic validation helpers for Holm v0.4.0 WS-B
//! Time & Rhythm primitives (`HeatmapGrid`, `LiveTimer`, `Timeline`).

use std::collections::BTreeSet;

use crate::diagnostic::DiagnosticError;

/// Maximum number of preset duration chips allowed on `LiveTimer`.
pub const MAX_TIMER_PRESETS: usize = 12;

/// Validates static invariants for `ViewNodeKind::HeatmapGrid` (Gate 1).
pub fn validate_heatmap_grid_gate1(
    path: &str,
    date_field: &str,
    days: Option<u32>,
    scale_max: Option<f64>,
    errors: &mut Vec<DiagnosticError>,
) {
    if date_field.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.date_field"),
            "missing_heatmap_date_field",
            "non-empty field identifier",
            "empty",
            "Set heatmap_grid.date_field to a timestamp or date text field",
        ));
    }
    if let Some(d) = days {
        if !(1..=366).contains(&d) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.days"),
                "invalid_heatmap_days",
                "1..=366",
                d.to_string(),
                "Set heatmap_grid.days between 1 and 366",
            ));
        }
    }
    if let Some(s) = scale_max {
        if !s.is_finite() || s <= 0.0 {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.scale_max"),
                "invalid_heatmap_scale_max",
                "positive finite float",
                s.to_string(),
                "Set heatmap_grid.scale_max to a positive finite number",
            ));
        }
    }
}

/// Validates static invariants for `ViewNodeKind::LiveTimer` (Gate 1).
pub fn validate_live_timer_gate1(
    path: &str,
    default_seconds: u32,
    preset_seconds: Option<&[u32]>,
    errors: &mut Vec<DiagnosticError>,
) {
    if !(1..=14_400).contains(&default_seconds) {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.default_seconds"),
            "invalid_timer_duration",
            "1..=14400",
            default_seconds.to_string(),
            "Set live_timer.default_seconds between 1 and 14400",
        ));
    }
    if let Some(presets) = preset_seconds {
        if presets.len() > MAX_TIMER_PRESETS {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.preset_seconds"),
                "too_many_timer_presets",
                format!("<= {MAX_TIMER_PRESETS}"),
                presets.len().to_string(),
                "Keep live_timer.preset_seconds to at most 12 presets",
            ));
        }
        for (i, sec) in presets.iter().enumerate() {
            if !(1..=14_400).contains(sec) {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.preset_seconds[{i}]"),
                    "invalid_timer_preset",
                    "1..=14400",
                    sec.to_string(),
                    "Set each preset_seconds value between 1 and 14400",
                ));
            }
        }
    }
}

/// Validates static invariants for `ViewNodeKind::Timeline` (Gate 1).
pub fn validate_timeline_gate1(
    path: &str,
    date_field: &str,
    title: &str,
    media_field: Option<&str>,
    errors: &mut Vec<DiagnosticError>,
) {
    if date_field.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.date_field"),
            "missing_timeline_date_field",
            "non-empty field identifier",
            "empty",
            "Set timeline.date_field to a timestamp or date field",
        ));
    }
    if title.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.title"),
            "missing_timeline_title",
            "non-empty template string",
            "empty",
            "Provide a title template for timeline entries",
        ));
    }
    if let Some(mf) = media_field {
        if mf.trim().is_empty() {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.media_field"),
                "invalid_timeline_media_field",
                "non-empty text field name",
                "empty",
                "Omit media_field or set it to a valid text field holding 64-hex attachment IDs",
            ));
        }
    }
}

/// Validates query column references for `HeatmapGrid` when the referenced query exposes known columns (Gate 2).
pub fn validate_heatmap_columns_gate2(
    path: &str,
    date_field: &str,
    value_field: Option<&str>,
    query_cols: Option<&BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    let Some(cols) = query_cols else {
        return;
    };
    if !cols.is_empty() && !cols.contains(date_field) {
        errors.push(DiagnosticError::sanitized(
            2,
            format!("{path}.date_field"),
            "unknown_heatmap_date_field",
            "column in query output",
            date_field,
            "Ensure heatmap_grid.date_field exists in the referenced query output",
        ));
    }
    if let Some(vf) = value_field {
        if !cols.is_empty() && !cols.contains(vf) {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{path}.value_field"),
                "unknown_heatmap_value_field",
                "column in query output",
                vf,
                "Ensure heatmap_grid.value_field exists in the referenced query output",
            ));
        }
    }
}

/// Validates query column references for `Timeline` when the referenced query exposes known columns (Gate 2).
pub fn validate_timeline_columns_gate2(
    path: &str,
    date_field: &str,
    media_field: Option<&str>,
    query_cols: Option<&BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    let Some(cols) = query_cols else {
        return;
    };
    if !cols.is_empty() && !cols.contains(date_field) {
        errors.push(DiagnosticError::sanitized(
            2,
            format!("{path}.date_field"),
            "unknown_timeline_date_field",
            "column in query output",
            date_field,
            "Ensure timeline.date_field exists in the referenced query output",
        ));
    }
    if let Some(mf) = media_field {
        if !cols.is_empty() && !cols.contains(mf) {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{path}.media_field"),
                "unknown_timeline_media_field",
                "column in query output",
                mf,
                "Ensure timeline.media_field exists in the referenced query output",
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heatmap_gate1_catches_bad_days_scale_and_date() {
        let mut errors = Vec::new();
        validate_heatmap_grid_gate1("views.home", "", Some(0), Some(-1.0), &mut errors);
        assert_eq!(errors.len(), 3);

        let mut ok = Vec::new();
        validate_heatmap_grid_gate1("views.home", "logged_at", Some(90), Some(10.0), &mut ok);
        assert!(ok.is_empty());
    }

    #[test]
    fn live_timer_gate1_enforces_duration_and_preset_bounds() {
        let mut errors = Vec::new();
        let too_many = vec![60; 13];
        validate_live_timer_gate1("views.home", 0, Some(&too_many), &mut errors);
        assert_eq!(errors.len(), 2);

        let mut ok = Vec::new();
        validate_live_timer_gate1("views.home", 1_500, Some(&[300, 900, 1_500]), &mut ok);
        assert!(ok.is_empty());
    }

    #[test]
    fn timeline_gate1_and_gate2_validate_fields() {
        let mut errors = Vec::new();
        validate_timeline_gate1("views.home", "", "", Some("   "), &mut errors);
        assert_eq!(errors.len(), 3);

        let cols: BTreeSet<String> = ["created_at", "title"]
            .into_iter()
            .map(String::from)
            .collect();
        let mut col_errors = Vec::new();
        validate_timeline_columns_gate2(
            "views.home",
            "missing_date",
            Some("missing_media"),
            Some(&cols),
            &mut col_errors,
        );
        assert_eq!(col_errors.len(), 2);

        let mut col_ok = Vec::new();
        validate_timeline_columns_gate2("views.home", "created_at", None, Some(&cols), &mut col_ok);
        assert!(col_ok.is_empty());
    }
}
