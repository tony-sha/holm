//! Deterministic Gate 1 & Gate 2 validation rules for v0.5.0 WS-E Rich Media Interaction v1
//! primitives (`ImagePinboard`, `Filmstrip`, `CompareSlider`).
//!
//! Designed to be wired into `crates/holm-validator/src/gate1.rs` and `gate2.rs` by the Integrator.

use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{IslandIr, ViewNodeKind};

use crate::diagnostic::DiagnosticError;
use crate::primitives_gamify::validate_media_field_gate2;

fn is_valid_hex_64(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Validates `ImagePinboard` static constraints in Gate 1.
pub fn validate_image_pinboard_gate1(
    path: &str,
    data: &str,
    base_attachment_id: Option<&str>,
    x_field: &str,
    y_field: &str,
    label: &str,
    errors: &mut Vec<DiagnosticError>,
) {
    if data.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.data"),
            "missing_pinboard_data",
            "non-empty query reference",
            "empty",
            "Set image_pinboard.data to a valid `queries.*` reference",
        ));
    }
    if x_field.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.x_field"),
            "missing_pinboard_x_field",
            "non-empty numeric field identifier",
            "empty",
            "Set image_pinboard.x_field to a field holding normalized X in [0, 1]",
        ));
    }
    if y_field.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.y_field"),
            "missing_pinboard_y_field",
            "non-empty numeric field identifier",
            "empty",
            "Set image_pinboard.y_field to a field holding normalized Y in [0, 1]",
        ));
    }
    if label.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.label"),
            "missing_pinboard_label",
            "non-empty label field or template",
            "empty",
            "Set image_pinboard.label to a field name or display template",
        ));
    }
    if let Some(id) = base_attachment_id {
        if !id.trim().is_empty() && !is_valid_hex_64(id.trim()) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.base_attachment_id"),
                "invalid_attachment_id",
                "64 lowercase hex characters",
                "invalid format",
                "Use a valid 64-character lowercase hex SHA-256 attachment ID",
            ));
        }
    }
}

/// Validates `Filmstrip` static constraints in Gate 1.
pub fn validate_filmstrip_gate1(
    path: &str,
    data: &str,
    media_field: &str,
    date_field: &str,
    errors: &mut Vec<DiagnosticError>,
) {
    if data.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.data"),
            "missing_filmstrip_data",
            "non-empty query reference",
            "empty",
            "Set filmstrip.data to a valid `queries.*` reference",
        ));
    }
    if media_field.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.media_field"),
            "missing_media_field",
            "non-empty text field identifier",
            "empty",
            "Set filmstrip.media_field to a text field holding a 64-hex attachment ID",
        ));
    }
    if date_field.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.date_field"),
            "missing_filmstrip_date_field",
            "non-empty date/timestamp field identifier",
            "empty",
            "Set filmstrip.date_field to a date or timestamp field for sorting",
        ));
    }
}

/// Validates `CompareSlider` static constraints in Gate 1.
#[allow(clippy::too_many_arguments)]
pub fn validate_compare_slider_gate1(
    path: &str,
    data: Option<&str>,
    media_field: Option<&str>,
    before_media_field: Option<&str>,
    after_media_field: Option<&str>,
    before_text_field: Option<&str>,
    after_text_field: Option<&str>,
    errors: &mut Vec<DiagnosticError>,
) {
    let has_dual = media_field.is_some_and(|f| !f.trim().is_empty());
    let has_before_media = before_media_field.is_some_and(|f| !f.trim().is_empty());
    let has_after_media = after_media_field.is_some_and(|f| !f.trim().is_empty());
    let has_before_text = before_text_field.is_some_and(|f| !f.trim().is_empty());
    let has_after_text = after_text_field.is_some_and(|f| !f.trim().is_empty());
    let has_text_pair = has_before_text || has_after_text;

    if !has_dual && !has_before_media && !has_after_media && !has_text_pair {
        errors.push(DiagnosticError::sanitized(
            1,
            path.to_string(),
            "missing_compare_media_source",
            "media_field, before_media_field/after_media_field, or before_text_field/after_text_field",
            "none provided",
            "Provide `media_field`, `before_media_field`/`after_media_field`, or `before_text_field`/`after_text_field`",
        ));
    }
    if (has_dual || has_text_pair) && !data.is_some_and(|d| !d.trim().is_empty()) {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.data"),
            "missing_compare_data",
            "non-empty query reference when using media_field or text compare fields",
            "empty",
            "Bind `compare_slider.data` to a query when using dual-record or text compare mode",
        ));
    }
}

/// Convenience dispatcher for Gate 1 over WS-E node kinds.
pub fn validate_media_v5_node_gate1(
    path: &str,
    kind: &ViewNodeKind,
    errors: &mut Vec<DiagnosticError>,
) {
    match kind {
        ViewNodeKind::ImagePinboard {
            data,
            base_attachment_id,
            x_field,
            y_field,
            label,
            ..
        } => validate_image_pinboard_gate1(
            path,
            data,
            base_attachment_id.as_deref(),
            x_field,
            y_field,
            label,
            errors,
        ),
        ViewNodeKind::Filmstrip {
            data,
            media_field,
            date_field,
            ..
        } => validate_filmstrip_gate1(path, data, media_field, date_field, errors),
        ViewNodeKind::CompareSlider {
            data,
            media_field,
            before_media_field,
            after_media_field,
            before_text_field,
            after_text_field,
            ..
        } => validate_compare_slider_gate1(
            path,
            data.as_deref(),
            media_field.as_deref(),
            before_media_field.as_deref(),
            after_media_field.as_deref(),
            before_text_field.as_deref(),
            after_text_field.as_deref(),
            errors,
        ),
        _ => {}
    }
}

/// Validates WS-E field cross-references in Gate 2.
pub fn validate_media_v5_node_fields_gate2(
    path: &str,
    ir: &IslandIr,
    kind: &ViewNodeKind,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    match kind {
        ViewNodeKind::ImagePinboard {
            data,
            base_media_field,
            x_field,
            y_field,
            ..
        } => {
            if let Some(mf) = base_media_field.as_deref() {
                validate_media_field_gate2(path, ir, data, mf, errors);
            }
            if let Some(qid) = data.strip_prefix("queries.") {
                if let Some(cols) = query_cols.get(qid) {
                    if !cols.contains(x_field) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.x_field"),
                            "unknown_pinboard_x_field",
                            format!("column in query '{qid}'"),
                            x_field.clone(),
                            "Choose an existing numeric field on the query for x_field",
                        ));
                    }
                    if !cols.contains(y_field) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.y_field"),
                            "unknown_pinboard_y_field",
                            format!("column in query '{qid}'"),
                            y_field.clone(),
                            "Choose an existing numeric field on the query for y_field",
                        ));
                    }
                }
            }
        }
        ViewNodeKind::Filmstrip {
            data,
            media_field,
            date_field,
            ..
        } => {
            validate_media_field_gate2(path, ir, data, media_field, errors);
            if let Some(qid) = data.strip_prefix("queries.") {
                if let Some(cols) = query_cols.get(qid) {
                    if !cols.contains(date_field) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.date_field"),
                            "unknown_filmstrip_date_field",
                            format!("column in query '{qid}'"),
                            date_field.clone(),
                            "Choose a date/timestamp field exposed by the bound query",
                        ));
                    }
                }
            }
        }
        ViewNodeKind::CompareSlider {
            data: Some(data),
            media_field,
            before_media_field,
            after_media_field,
            before_text_field,
            after_text_field,
            ..
        } => {
            if let Some(mf) = media_field.as_deref() {
                validate_media_field_gate2(path, ir, data, mf, errors);
            }
            if let Some(bf) = before_media_field.as_deref() {
                validate_media_field_gate2(path, ir, data, bf, errors);
            }
            if let Some(af) = after_media_field.as_deref() {
                validate_media_field_gate2(path, ir, data, af, errors);
            }
            if let Some(qid) = data.strip_prefix("queries.") {
                if let Some(cols) = query_cols.get(qid) {
                    for (prop, maybe_field) in [
                        ("before_text_field", before_text_field.as_deref()),
                        ("after_text_field", after_text_field.as_deref()),
                    ] {
                        if let Some(f) = maybe_field.map(str::trim).filter(|s| !s.is_empty()) {
                            if !cols.contains(f) {
                                errors.push(DiagnosticError::sanitized(
                                    2,
                                    format!("{path}.{prop}"),
                                    "unknown_compare_text_field",
                                    format!("column in query '{qid}'"),
                                    f.to_string(),
                                    "Choose an existing text field exposed by the bound query",
                                ));
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_pinboard_gate1_checks_required_fields_and_hex_id() {
        let mut errs = Vec::new();
        validate_image_pinboard_gate1("v.home", "", Some("not-hex"), "", "", "", &mut errs);
        assert_eq!(errs.len(), 5);

        errs.clear();
        let valid_hex = "a".repeat(64);
        validate_image_pinboard_gate1(
            "v.home",
            "queries.pins",
            Some(&valid_hex),
            "x",
            "y",
            "title",
            &mut errs,
        );
        assert!(errs.is_empty(), "{errs:?}");
    }

    #[test]
    fn filmstrip_and_compare_slider_gate1_validate_sources() {
        let mut errs = Vec::new();
        validate_filmstrip_gate1("v.home", "", "", "", &mut errs);
        assert_eq!(errs.len(), 3);

        errs.clear();
        validate_compare_slider_gate1("v.home", None, None, None, None, None, None, &mut errs);
        assert_eq!(errs.len(), 1);

        errs.clear();
        validate_compare_slider_gate1(
            "v.home",
            None,
            Some("photo"),
            None,
            None,
            None,
            None,
            &mut errs,
        );
        assert_eq!(errs.len(), 1);

        errs.clear();
        validate_compare_slider_gate1(
            "v.home",
            Some("queries.photos"),
            Some("photo"),
            None,
            None,
            None,
            None,
            &mut errs,
        );
        assert!(errs.is_empty(), "{errs:?}");

        errs.clear();
        validate_compare_slider_gate1(
            "v.home",
            Some("queries.pairs"),
            None,
            Some("before_photo"),
            Some("after_photo"),
            None,
            None,
            &mut errs,
        );
        assert!(errs.is_empty(), "{errs:?}");

        errs.clear();
        validate_compare_slider_gate1(
            "v.home",
            Some("queries.reviewed"),
            None,
            None,
            None,
            Some("thesis"),
            Some("actual_outcome"),
            &mut errs,
        );
        assert!(errs.is_empty(), "{errs:?}");
    }
}
