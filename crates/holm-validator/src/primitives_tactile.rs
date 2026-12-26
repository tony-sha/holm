//! Deterministic Gate 1 & Gate 2 validation rules for v0.5.0 WS-F `TactileDial`.
//!
//! Designed to be invoked from `crates/holm-validator/src/gate1.rs` and `gate2.rs`
//! by the Stage 2 Integrator.

use holm_ir::{FieldType, IslandIr, ViewNodeKind};

use crate::diagnostic::DiagnosticError;
use crate::gate1::is_valid_identifier;

/// Maximum allowed length for a `TactileDial` unit suffix.
pub const MAX_TACTILE_DIAL_UNIT_CHARS: usize = 16;

/// Maximum allowed length for a `TactileDial` display label.
pub const MAX_TACTILE_DIAL_LABEL_CHARS: usize = 64;

/// Validates `TactileDial` static schema constraints in Gate 1.
#[allow(clippy::too_many_arguments)]
pub fn validate_tactile_dial_gate1(
    path: &str,
    field: Option<&str>,
    state_key: Option<&str>,
    label: &str,
    min: f64,
    max: f64,
    step: f64,
    unit: Option<&str>,
    errors: &mut Vec<DiagnosticError>,
) {
    if !min.is_finite() || !max.is_finite() || min >= max {
        errors.push(DiagnosticError::sanitized(
            1,
            path.to_string(),
            "invalid_tactile_dial_range",
            "finite min < max",
            format!("min={min}, max={max}"),
            "Set finite min < max for tactile_dial",
        ));
    }

    if !step.is_finite() || step <= 0.0 {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.step"),
            "invalid_tactile_dial_step",
            "finite step > 0",
            format!("{step}"),
            "Set a positive finite step value for tactile_dial",
        ));
    } else if min.is_finite() && max.is_finite() && max > min && step > (max - min) + 1e-12 {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.step"),
            "invalid_tactile_dial_step",
            format!("step <= {}", max - min),
            format!("{step}"),
            "Make tactile_dial.step smaller than or equal to (max - min)",
        ));
    }

    let trimmed_label = label.trim();
    if trimmed_label.is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.label"),
            "missing_tactile_dial_label",
            "non-empty display label",
            "empty",
            "Provide a human-readable label for tactile_dial",
        ));
    } else if trimmed_label.chars().count() > MAX_TACTILE_DIAL_LABEL_CHARS {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.label"),
            "tactile_dial_label_too_long",
            format!("<= {MAX_TACTILE_DIAL_LABEL_CHARS} characters"),
            trimmed_label.chars().count().to_string(),
            "Keep tactile_dial.label concise (<= 64 characters)",
        ));
    }

    if let Some(f) = field {
        let trimmed = f.trim();
        if trimmed.is_empty() || !is_valid_identifier(trimmed) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.field"),
                "invalid_tactile_dial_field",
                "valid snake_case field identifier",
                trimmed.to_string(),
                "Use a valid entity field identifier for tactile_dial.field",
            ));
        }
    }

    if let Some(k) = state_key {
        let trimmed = k.trim();
        if trimmed.is_empty() || !is_valid_identifier(trimmed) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.state_key"),
                "invalid_tactile_dial_state_key",
                "valid state identifier",
                trimmed.to_string(),
                "Use a valid identifier for tactile_dial.state_key",
            ));
        }
    }

    if let Some(u) = unit {
        let trimmed = u.trim();
        if trimmed.chars().count() > MAX_TACTILE_DIAL_UNIT_CHARS {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.unit"),
                "tactile_dial_unit_too_long",
                format!("<= {MAX_TACTILE_DIAL_UNIT_CHARS} characters"),
                trimmed.chars().count().to_string(),
                "Keep tactile_dial.unit short (e.g. 'mg', 'km', '杯')",
            ));
        }
    }
}

/// Validates `TactileDial` binding references in Gate 2:
/// - If inside a `Form` targeting `form_entity`, verifies `field` exists and is numeric.
/// - If `state_key` is set, verifies it is declared in `ir.state` when state keys are present
///   or passes identifier rules cleanly.
pub fn validate_tactile_dial_binding_gate2(
    path: &str,
    ir: &IslandIr,
    form_entity: Option<&str>,
    field: Option<&str>,
    state_key: Option<&str>,
    errors: &mut Vec<DiagnosticError>,
) {
    if let Some(f) = field.map(str::trim).filter(|s| !s.is_empty()) {
        let Some(entity_id) = form_entity else {
            return;
        };
        let Some(entity) = ir.schema.entities.get(entity_id) else {
            return;
        };
        match entity.fields.get(f) {
            None => {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.field"),
                    "unknown_tactile_dial_field",
                    format!("numeric field on entity '{entity_id}'"),
                    f.to_string(),
                    "Declare this numeric field on the form's entity or bind `state_key` instead",
                ));
            }
            Some(spec) if spec.field_type != FieldType::Number => {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.field"),
                    "invalid_tactile_dial_field_type",
                    "field_type: \"number\"",
                    format!("{:?}", spec.field_type),
                    "TactileDial can only bind to a `number` entity field",
                ));
            }
            Some(_) => {}
        }
    }

    if let Some(k) = state_key.map(str::trim).filter(|s| !s.is_empty()) {
        if !ir.state.is_empty() && !ir.state.contains_key(k) {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{path}.state_key"),
                "unknown_tactile_dial_state_key",
                "declared key in island `state`",
                k.to_string(),
                "Declare the key in `state` so TactileDial changes propagate reactively",
            ));
        }
    }
}

/// Convenience dispatcher for Gate 1 over WS-F node kinds.
pub fn validate_tactile_node_gate1(
    path: &str,
    kind: &ViewNodeKind,
    errors: &mut Vec<DiagnosticError>,
) {
    if let ViewNodeKind::TactileDial {
        field,
        state_key,
        label,
        min,
        max,
        step,
        unit,
        ..
    } = kind
    {
        validate_tactile_dial_gate1(
            path,
            field.as_deref(),
            state_key.as_deref(),
            label,
            *min,
            *max,
            *step,
            unit.as_deref(),
            errors,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_ir::{EntitySpec, FieldSpec, HolmValue, StateFieldSpec};

    fn load_caffeine_ir() -> IslandIr {
        let raw = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../seeds/caffeine_tracker.json"
        ))
        .expect("read seed");
        serde_json::from_str(&raw).expect("parse seed")
    }

    #[test]
    fn gate1_accepts_valid_tactile_dial_and_rejects_bad_ranges() {
        let mut ok_errors = Vec::new();
        validate_tactile_dial_gate1(
            "views.home.children[0]",
            Some("amount_mg"),
            Some("goal_mg"),
            "每日目标",
            0.0,
            600.0,
            25.0,
            Some("mg"),
            &mut ok_errors,
        );
        assert!(ok_errors.is_empty(), "unexpected errors: {ok_errors:?}");

        let mut bad_errors = Vec::new();
        validate_tactile_dial_gate1(
            "views.home.children[0]",
            Some("bad field!"),
            Some("bad-key"),
            "  ",
            10.0,
            5.0,
            0.0,
            Some("this_unit_string_is_way_too_long"),
            &mut bad_errors,
        );
        let codes: Vec<&str> = bad_errors.iter().map(|e| e.code.as_str()).collect();
        assert!(codes.contains(&"invalid_tactile_dial_range"));
        assert!(codes.contains(&"invalid_tactile_dial_step"));
        assert!(codes.contains(&"missing_tactile_dial_label"));
        assert!(codes.contains(&"invalid_tactile_dial_field"));
        assert!(codes.contains(&"invalid_tactile_dial_state_key"));
        assert!(codes.contains(&"tactile_dial_unit_too_long"));

        let mut step_too_big = Vec::new();
        validate_tactile_dial_gate1(
            "views.home.children[1]",
            None,
            None,
            "Step",
            0.0,
            5.0,
            10.0,
            None,
            &mut step_too_big,
        );
        assert!(step_too_big
            .iter()
            .any(|e| e.code == "invalid_tactile_dial_step"));
    }

    #[test]
    fn gate2_checks_form_field_type_and_state_key() {
        let mut ir = load_caffeine_ir();
        let mut fields = std::collections::BTreeMap::new();
        fields.insert(
            "cups".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: false,
                default: None,
                min: Some(0.0),
                max: Some(20.0),
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "note".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: false,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: None,
                deprecated_at: None,
                system: false,
            },
        );
        ir.schema.entities.insert(
            "dial_entity".to_string(),
            EntitySpec {
                label: Some("Dial Entity".to_string()),
                fields,
            },
        );
        ir.state.insert(
            "target".to_string(),
            StateFieldSpec {
                field_type: FieldType::Number,
                default: HolmValue::Int(4),
            },
        );

        // Valid numeric field + declared state key
        let mut ok_errors = Vec::new();
        validate_tactile_dial_binding_gate2(
            "views.home.children[0]",
            &ir,
            Some("dial_entity"),
            Some("cups"),
            Some("target"),
            &mut ok_errors,
        );
        assert!(ok_errors.is_empty(), "unexpected errors: {ok_errors:?}");

        // Text field and missing state key fail Gate 2
        let mut bad_errors = Vec::new();
        validate_tactile_dial_binding_gate2(
            "views.home.children[1]",
            &ir,
            Some("dial_entity"),
            Some("note"),
            Some("missing_key"),
            &mut bad_errors,
        );
        let codes: Vec<&str> = bad_errors.iter().map(|e| e.code.as_str()).collect();
        assert!(codes.contains(&"invalid_tactile_dial_field_type"));
        assert!(codes.contains(&"unknown_tactile_dial_state_key"));

        // Unknown field fails Gate 2
        let mut missing_field = Vec::new();
        validate_tactile_dial_binding_gate2(
            "views.home.children[2]",
            &ir,
            Some("dial_entity"),
            Some("nonexistent"),
            None,
            &mut missing_field,
        );
        assert!(missing_field
            .iter()
            .any(|e| e.code == "unknown_tactile_dial_field"));
    }
}
