//! Deterministic Gate 1 & Gate 2 validation rules for v0.4.0 WS-D gamification & local media
//! primitives (`StampGrid`, `RandomPicker`, `MediaGallery`).
//!
//! Designed to be invoked from `crates/holm-validator/src/gate1.rs` and `gate2.rs` by the Integrator.

use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{FieldType, IslandIr, ViewNodeKind};

use crate::diagnostic::DiagnosticError;
use crate::gate1::is_whitelisted_icon;

/// Allowed target day range for `StampGrid`.
pub const MIN_STAMP_TARGET_COUNT: u32 = 1;
pub const MAX_STAMP_TARGET_COUNT: u32 = 366;

/// Allowed static option limit for `RandomPicker`.
pub const MAX_RANDOM_PICKER_OPTIONS: usize = 64;

/// Allowed grid column range for `MediaGallery`.
pub const MIN_MEDIA_GALLERY_COLUMNS: u8 = 2;
pub const MAX_MEDIA_GALLERY_COLUMNS: u8 = 4;

/// Validates `StampGrid` static schema constraints in Gate 1.
pub fn validate_stamp_grid_gate1(
    path: &str,
    date_field: &str,
    target_count: Option<u32>,
    stamp_icon: Option<&str>,
    errors: &mut Vec<DiagnosticError>,
) {
    if date_field.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.date_field"),
            "missing_stamp_date_field",
            "non-empty field identifier",
            "empty",
            "Provide a valid timestamp/date field name for stamp_grid.date_field",
        ));
    }
    if let Some(tc) = target_count {
        if !(MIN_STAMP_TARGET_COUNT..=MAX_STAMP_TARGET_COUNT).contains(&tc) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.target_count"),
                "invalid_stamp_target_count",
                "1..=366",
                tc.to_string(),
                "Set stamp_grid.target_count between 1 and 366",
            ));
        }
    }
    if let Some(icon) = stamp_icon {
        if !is_whitelisted_icon(icon) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.stamp_icon"),
                "invalid_icon",
                "whitelisted SF Symbol",
                icon.to_string(),
                "Use a whitelisted SF Symbol for stamp_grid.stamp_icon",
            ));
        }
    }
}

/// Validates `RandomPicker` static constraints in Gate 1.
pub fn validate_random_picker_gate1(
    path: &str,
    data: Option<&str>,
    options: Option<&[String]>,
    errors: &mut Vec<DiagnosticError>,
) {
    let has_data = data.is_some_and(|d| !d.trim().is_empty());
    let has_non_empty_opts = options.is_some_and(|opts| opts.iter().any(|o| !o.trim().is_empty()));

    if !has_data && !has_non_empty_opts {
        errors.push(DiagnosticError::sanitized(
            1,
            path.to_string(),
            "missing_picker_source",
            "data query or non-empty options",
            "neither provided",
            "Provide either `data` or non-empty `options` for random_picker",
        ));
    }
    if let Some(opts) = options {
        if opts.len() > MAX_RANDOM_PICKER_OPTIONS {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.options"),
                "too_many_picker_options",
                "<= 64 options",
                opts.len().to_string(),
                "Keep random_picker.options to at most 64 items",
            ));
        }
        if opts.iter().any(|o| o.trim().is_empty()) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.options"),
                "blank_picker_option",
                "non-empty candidate labels",
                "contains blank option",
                "Remove empty strings from random_picker.options",
            ));
        }
    }
}

/// Validates `MediaGallery` static constraints in Gate 1.
pub fn validate_media_gallery_gate1(
    path: &str,
    media_field: &str,
    columns: Option<u8>,
    errors: &mut Vec<DiagnosticError>,
) {
    if media_field.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.media_field"),
            "missing_media_field",
            "non-empty text field identifier",
            "empty",
            "Set media_gallery.media_field to a text field holding a 64-hex attachment ID",
        ));
    }
    if let Some(cols) = columns {
        if !(MIN_MEDIA_GALLERY_COLUMNS..=MAX_MEDIA_GALLERY_COLUMNS).contains(&cols) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.columns"),
                "invalid_media_gallery_columns",
                "2..=4",
                cols.to_string(),
                "Set media_gallery.columns between 2 and 4",
            ));
        }
    }
}

/// Validates a `media_field` reference in Gate 2 against the backing entity schema.
/// v0.4.0 enforces that media fields remain `FieldType::Text` storing pure 64-hex SHA-256 digests.
pub fn validate_media_field_gate2(
    path: &str,
    ir: &IslandIr,
    data_ref: &str,
    media_field: &str,
    errors: &mut Vec<DiagnosticError>,
) {
    let Some(qid) = data_ref.strip_prefix("queries.") else {
        return;
    };
    let Some(query) = ir.queries.get(qid) else {
        return;
    };
    let Some(entity) = ir.schema.entities.get(&query.entity) else {
        return;
    };
    match entity.fields.get(media_field) {
        None => {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{path}.media_field"),
                "unknown_media_field",
                format!("field on entity '{}'", query.entity),
                media_field.to_string(),
                "Declare a `text` field on the entity for storing the local attachment ID",
            ));
        }
        Some(spec) if spec.field_type != FieldType::Text => {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{path}.media_field"),
                "invalid_media_field_type",
                "field_type: \"text\"",
                format!("{:?}", spec.field_type),
                "Media attachment IDs must use a `text` field (64 lowercase hex characters)",
            ));
        }
        Some(_) => {}
    }
}

/// Convenience dispatcher for Gate 1 over WS-D node kinds.
pub fn validate_gamify_node_gate1(
    path: &str,
    kind: &ViewNodeKind,
    errors: &mut Vec<DiagnosticError>,
) {
    match kind {
        ViewNodeKind::StampGrid {
            date_field,
            target_count,
            stamp_icon,
            ..
        } => validate_stamp_grid_gate1(
            path,
            date_field,
            *target_count,
            stamp_icon.as_deref(),
            errors,
        ),
        ViewNodeKind::RandomPicker { data, options, .. } => {
            validate_random_picker_gate1(path, data.as_deref(), options.as_deref(), errors);
        }
        ViewNodeKind::MediaGallery {
            media_field,
            columns,
            ..
        } => validate_media_gallery_gate1(path, media_field, *columns, errors),
        _ => {}
    }
}

/// Validates WS-D `date_field` / `label_field` / `media_field` cross-references in Gate 2.
pub fn validate_gamify_node_fields_gate2(
    path: &str,
    ir: &IslandIr,
    kind: &ViewNodeKind,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    match kind {
        ViewNodeKind::StampGrid {
            data, date_field, ..
        } => {
            if let Some(qid) = data.strip_prefix("queries.") {
                if let Some(cols) = query_cols.get(qid) {
                    if !cols.contains(date_field) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.date_field"),
                            "unknown_stamp_date_field",
                            format!("column in query '{qid}'"),
                            date_field.clone(),
                            "Choose a timestamp/date field exposed by the bound query",
                        ));
                    }
                }
            }
        }
        ViewNodeKind::RandomPicker {
            data: Some(data),
            label_field: Some(label_field),
            ..
        } => {
            if let Some(qid) = data.strip_prefix("queries.") {
                if let Some(cols) = query_cols.get(qid) {
                    if !cols.contains(label_field) {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            format!("{path}.label_field"),
                            "unknown_picker_label_field",
                            format!("column in query '{qid}'"),
                            label_field.clone(),
                            "Set random_picker.label_field to an existing column on the query",
                        ));
                    }
                }
            }
        }
        ViewNodeKind::MediaGallery {
            data, media_field, ..
        } => {
            validate_media_field_gate2(path, ir, data, media_field, errors);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_grid_gate1_checks_bounds_and_date_field() {
        let mut errs = Vec::new();
        validate_stamp_grid_gate1("v.home", "", Some(0), Some("not.a.real.icon"), &mut errs);
        assert_eq!(errs.len(), 3);

        errs.clear();
        validate_stamp_grid_gate1(
            "v.home",
            "checked_at",
            Some(30),
            Some("leaf.fill"),
            &mut errs,
        );
        assert!(errs.is_empty(), "{errs:?}");
    }

    #[test]
    fn random_picker_gate1_enforces_source_limit_and_non_blank() {
        let mut errs = Vec::new();
        validate_random_picker_gate1("v.home", None, None, &mut errs);
        assert_eq!(errs.len(), 1);

        errs.clear();
        let too_many: Vec<String> = (0..65).map(|i| format!("o{i}")).collect();
        validate_random_picker_gate1("v.home", None, Some(&too_many), &mut errs);
        assert_eq!(errs.len(), 1);

        errs.clear();
        let with_blank = vec!["Ramen".to_string(), "   ".to_string()];
        validate_random_picker_gate1("v.home", None, Some(&with_blank), &mut errs);
        assert_eq!(errs.len(), 1);

        errs.clear();
        let ok = vec!["Ramen".to_string(), "Sushi".to_string()];
        validate_random_picker_gate1("v.home", None, Some(&ok), &mut errs);
        assert!(errs.is_empty(), "{errs:?}");
    }

    #[test]
    fn media_gallery_gate1_checks_columns_and_media_field() {
        let mut errs = Vec::new();
        validate_media_gallery_gate1("v.home", "", Some(5), &mut errs);
        assert_eq!(errs.len(), 2);

        errs.clear();
        validate_media_gallery_gate1("v.home", "photo_id", Some(3), &mut errs);
        assert!(errs.is_empty(), "{errs:?}");
    }

    #[test]
    fn media_gallery_gate2_requires_text_field_type() {
        let raw = serde_json::json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "journal",
                "name": "Journal",
                "description": "Photo journal",
                "icon": "photo",
                "accent": "teal",
                "capabilities": ["local_storage"]
            },
            "schema": {
                "entities": {
                    "entries": {
                        "label": "Entries",
                        "fields": {
                            "photo": { "field_type": "text", "required": false },
                            "score": { "field_type": "number", "required": false }
                        }
                    }
                }
            },
            "state": {},
            "queries": {
                "all_entries": { "entity": "entries", "limit": 20 }
            },
            "views": {
                "home": { "id": "home", "type": "page", "title": "Journal", "children": [] }
            },
            "actions": {}
        });
        let ir: IslandIr = serde_json::from_value(raw).unwrap();

        let mut errs = Vec::new();
        validate_media_field_gate2("v.home", &ir, "queries.all_entries", "photo", &mut errs);
        assert!(errs.is_empty());

        validate_media_field_gate2("v.home", &ir, "queries.all_entries", "score", &mut errs);
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].code, "invalid_media_field_type");

        errs.clear();
        validate_media_field_gate2("v.home", &ir, "queries.all_entries", "missing", &mut errs);
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].code, "unknown_media_field");
    }
}
