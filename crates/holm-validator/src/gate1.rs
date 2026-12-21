use std::collections::{BTreeMap, BTreeSet};

use holm_ir::ir::SegmentedOption;
use holm_ir::{FieldSpec, FieldType, HolmValue, IndexSlot, IslandIr, ViewNode, ViewNodeKind};

use crate::diagnostic::{field_type_label, DiagnosticError};

const ACCENT_WHITELIST: &[&str] = &[
    "amber", "emerald", "indigo", "blue", "teal", "cyan", "mint", "green", "yellow", "orange",
    "red", "pink", "purple", "brown", "gray", "neutral",
];

const ICON_WHITELIST: &[&str] = &[
    "plus",
    "plus.circle",
    "plus.circle.fill",
    "minus",
    "minus.circle",
    "trash",
    "trash.fill",
    "pencil",
    "square.and.pencil",
    "checkmark",
    "checkmark.circle",
    "checkmark.circle.fill",
    "xmark",
    "xmark.circle",
    "chevron.left",
    "chevron.right",
    "chevron.up",
    "chevron.down",
    "magnifyingglass",
    "star",
    "star.fill",
    "heart",
    "heart.fill",
    "flame",
    "flame.fill",
    "bolt",
    "bolt.fill",
    "calendar",
    "clock",
    "clock.fill",
    "tray",
    "tray.fill",
    "folder",
    "folder.fill",
    "doc",
    "doc.text",
    "list.bullet",
    "chart.bar",
    "chart.bar.fill",
    "chart.pie",
    "chart.pie.fill",
    "chart.line.uptrend.xyaxis",
    "cup.and.saucer",
    "cup.and.saucer.fill",
    "mug",
    "mug.fill",
    "takeoutbag.and.cup.and.straw",
    "takeoutbag.and.cup.and.straw.fill",
    "yensign.circle",
    "yensign.circle.fill",
    "dollarsign.circle",
    "dollarsign.circle.fill",
    "creditcard",
    "creditcard.fill",
    "cart",
    "cart.fill",
    "bag",
    "bag.fill",
    "figure.run",
    "figure.walk",
    "figure.mind.and.body",
    "dumbbell",
    "dumbbell.fill",
    "bed.double",
    "bed.double.fill",
    "moon",
    "moon.fill",
    "sun.max",
    "sun.max.fill",
    "drop",
    "drop.fill",
    "leaf",
    "leaf.fill",
    "pills",
    "pills.fill",
    "book",
    "book.fill",
    "bookmark",
    "bookmark.fill",
    "tag",
    "tag.fill",
    "bell",
    "bell.fill",
    "gear",
    "gearshape",
    "gearshape.fill",
    "person",
    "person.fill",
    "house",
    "house.fill",
    "sparkles",
    "wand.and.stars",
    "arrow.uturn.backward",
    "arrow.clockwise",
    "slider.horizontal.3",
    "note.text",
];

/// Validates identifier pattern `^[a-z][a-z0-9_]{1,47}$`.
#[must_use]
pub fn is_valid_identifier(id: &str) -> bool {
    let len = id.len();
    if !(2..=48).contains(&len) {
        return false;
    }
    let mut bytes = id.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Checks whether `icon` is in the Gate 1 SF Symbol whitelist.
#[must_use]
pub fn is_whitelisted_icon(icon: &str) -> bool {
    ICON_WHITELIST.contains(&icon)
}

/// Checks whether `accent` is in the Gate 1 semantic accent whitelist.
#[must_use]
pub fn is_whitelisted_accent(accent: &str) -> bool {
    ACCENT_WHITELIST.contains(&accent)
}

/// Runs Gate 1: syntax, version, whitelists, unique IDs, numeric bounds, enum values, and index slot uniqueness.
pub fn run_gate1(ir: &IslandIr, errors: &mut Vec<DiagnosticError>) {
    // 1. IR Version
    if ir.ir_version != "0.5" && ir.ir_version != "1.0" {
        errors.push(DiagnosticError::sanitized(
            1,
            "ir_version",
            "unsupported_ir_version",
            "\"0.5\" or \"1.0\"",
            ir.ir_version.clone(),
            "Set `ir_version` to \"0.5\"",
        ));
    }

    // 2. Meta
    if !is_valid_identifier(&ir.meta.island_id) {
        errors.push(DiagnosticError::sanitized(
            1,
            "meta.island_id",
            "invalid_identifier",
            "^[a-z][a-z0-9_]{1,47}$",
            ir.meta.island_id.clone(),
            "Use lowercase snake_case identifier of length 2..=48",
        ));
    }
    if ir.meta.name.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            1,
            "meta.name",
            "empty_island_name",
            "non-empty island name",
            "empty",
            "Provide a human-readable `meta.name`",
        ));
    }
    if !is_whitelisted_icon(&ir.meta.icon) {
        errors.push(DiagnosticError::sanitized(
            1,
            "meta.icon",
            "unknown_icon",
            "whitelisted SF Symbol name",
            ir.meta.icon.clone(),
            "Choose a supported SF Symbol icon name",
        ));
    }
    if !is_whitelisted_accent(&ir.meta.accent) {
        errors.push(DiagnosticError::sanitized(
            1,
            "meta.accent",
            "unknown_accent",
            "whitelisted accent token",
            ir.meta.accent.clone(),
            "Use one of the standard Holm accent color tokens",
        ));
    }

    // 3. Home view presence
    if !ir.views.contains_key("home") {
        errors.push(DiagnosticError::sanitized(
            1,
            "views.home",
            "missing_home_view",
            "views[\"home\"]",
            "missing",
            "Every island must define a root \"home\" view",
        ));
    }

    // 4. Schema entities, field bounds, enum values, default types, and unique index_slot
    for (entity_id, entity_spec) in &ir.schema.entities {
        if !is_valid_identifier(entity_id) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("schema.entities.{entity_id}"),
                "invalid_identifier",
                "^[a-z][a-z0-9_]{1,47}$",
                entity_id.clone(),
                "Use lowercase snake_case identifier of length 2..=48",
            ));
        }
        if entity_spec.fields.is_empty() {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("schema.entities.{entity_id}.fields"),
                "empty_entity_fields",
                "at least 1 field",
                "0 fields",
                "Define at least one field in each entity",
            ));
        }

        let mut used_slots: BTreeMap<IndexSlot, String> = BTreeMap::new();
        for (field_name, field_spec) in &entity_spec.fields {
            let path = format!("schema.entities.{entity_id}.fields.{field_name}");
            if !is_valid_identifier(field_name) {
                errors.push(DiagnosticError::sanitized(
                    1,
                    &path,
                    "invalid_identifier",
                    "^[a-z][a-z0-9_]{1,47}$",
                    field_name.clone(),
                    "Use lowercase snake_case identifier of length 2..=48",
                ));
            }
            validate_field_spec(&path, field_name, field_spec, &mut used_slots, errors);
        }
    }

    // 5. State fields
    for (key, spec) in &ir.state {
        let path = format!("state.{key}");
        if !is_valid_identifier(key) {
            errors.push(DiagnosticError::sanitized(
                1,
                &path,
                "invalid_identifier",
                "^[a-z][a-z0-9_]{1,47}$",
                key.clone(),
                "Use lowercase snake_case identifier of length 2..=48",
            ));
        }
        if !value_compatible_with_type(&spec.default, spec.field_type) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.default"),
                "state_default_type_mismatch",
                field_type_label(spec.field_type),
                spec.default.type_name(),
                "Ensure state field `default` matches its declared `field_type`",
            ));
        }
    }

    // 6. Query and Action IDs
    for qid in ir.queries.keys() {
        if !is_valid_identifier(qid) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("queries.{qid}"),
                "invalid_identifier",
                "^[a-z][a-z0-9_]{1,47}$",
                qid.clone(),
                "Use lowercase snake_case identifier of length 2..=48",
            ));
        }
    }
    for aid in ir.actions.keys() {
        if !is_valid_identifier(aid) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("actions.{aid}"),
                "invalid_identifier",
                "^[a-z][a-z0-9_]{1,47}$",
                aid.clone(),
                "Use lowercase snake_case identifier of length 2..=48",
            ));
        }
    }

    // 7. View node_id uniqueness, regex, and icon whitelist
    let mut seen_node_ids: BTreeSet<String> = BTreeSet::new();
    for (view_id, root) in &ir.views {
        if !is_valid_identifier(view_id) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("views.{view_id}"),
                "invalid_identifier",
                "^[a-z][a-z0-9_]{1,47}$",
                view_id.clone(),
                "Use lowercase snake_case identifier of length 2..=48",
            ));
        }
        validate_view_node_gate1(view_id, root, &mut seen_node_ids, errors);
    }
}

fn validate_field_spec(
    path: &str,
    field_name: &str,
    spec: &FieldSpec,
    used_slots: &mut BTreeMap<IndexSlot, String>,
    errors: &mut Vec<DiagnosticError>,
) {
    // Numeric min/max validation
    if let Some(min) = spec.min {
        if !min.is_finite() {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.min"),
                "non_finite_bound",
                "finite number",
                "non-finite",
                "Set `min` to a finite float",
            ));
        }
    }
    if let Some(max) = spec.max {
        if !max.is_finite() {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.max"),
                "non_finite_bound",
                "finite number",
                "non-finite",
                "Set `max` to a finite float",
            ));
        }
    }
    if let (Some(min), Some(max)) = (spec.min, spec.max) {
        if min.is_finite() && max.is_finite() && min > max {
            errors.push(DiagnosticError::sanitized(
                1,
                path,
                "invalid_numeric_range",
                "min <= max",
                format!("min={min}, max={max}"),
                "Ensure `min` is less than or equal to `max`",
            ));
        }
    }

    // Enum values validation
    if spec.field_type == FieldType::Enum {
        match &spec.enum_values {
            None => errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.enum_values"),
                "empty_enum_values",
                "non-empty array of enum strings",
                "missing",
                "Enum fields must specify at least one option in `enum_values`",
            )),
            Some(vals) if vals.is_empty() => errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.enum_values"),
                "empty_enum_values",
                "non-empty array of enum strings",
                "[]",
                "Enum fields must specify at least one option in `enum_values`",
            )),
            Some(vals) => {
                if vals.iter().any(|v| v.trim().is_empty()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.enum_values"),
                        "blank_enum_value",
                        "non-empty enum strings",
                        "blank entry",
                        "Remove blank entries from `enum_values`",
                    ));
                }
            }
        }
    }

    // Default compatibility
    if let Some(default) = &spec.default {
        if !value_compatible_with_type(default, spec.field_type) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.default"),
                "field_default_type_mismatch",
                field_type_label(spec.field_type),
                default.type_name(),
                "Ensure field `default` matches `field_type`",
            ));
        } else if spec.field_type == FieldType::Enum {
            if let (Some(vals), Some(s)) = (&spec.enum_values, default.as_str()) {
                if !vals.iter().any(|v| v == s) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.default"),
                        "enum_default_not_in_values",
                        "value listed in enum_values",
                        "unlisted default",
                        "Set `default` to one of the values in `enum_values`",
                    ));
                }
            }
        } else if spec.field_type == FieldType::Number {
            if let Some(n) = default.as_number_f64() {
                if let Some(min) = spec.min {
                    if n < min {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{path}.default"),
                            "default_below_min",
                            format!(">= {min}"),
                            format!("{n}"),
                            "Set numeric `default` within `[min, max]`",
                        ));
                    }
                }
                if let Some(max) = spec.max {
                    if n > max {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{path}.default"),
                            "default_above_max",
                            format!("<= {max}"),
                            format!("{n}"),
                            "Set numeric `default` within `[min, max]`",
                        ));
                    }
                }
            }
        }
    }

    // IndexSlot uniqueness and type compatibility within the entity
    if let Some(slot) = spec.index_slot {
        if let Some(existing_field) = used_slots.get(&slot) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.index_slot"),
                "duplicate_index_slot",
                "unique index_slot per entity",
                format!("slot already bound to `{existing_field}`"),
                "Each entity may bind each index slot (`ts_1`, `num_1`, `text_1`) at most once",
            ));
        } else {
            used_slots.insert(slot, field_name.to_string());
        }

        let slot_compatible = match slot {
            IndexSlot::Ts1 => spec.field_type == FieldType::Timestamp,
            IndexSlot::Num1 => spec.field_type == FieldType::Number,
            IndexSlot::Text1 => matches!(spec.field_type, FieldType::Text | FieldType::Enum),
        };
        if !slot_compatible {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.index_slot"),
                "incompatible_index_slot_type",
                expected_type_for_slot(slot),
                field_type_label(spec.field_type),
                "Bind `ts_1` to timestamp, `num_1` to number, and `text_1` to text/enum",
            ));
        }
    }
}

fn validate_view_node_gate1(
    view_id: &str,
    node: &ViewNode,
    seen_node_ids: &mut BTreeSet<String>,
    errors: &mut Vec<DiagnosticError>,
) {
    let path = format!("views.{view_id}.{}", node.id);

    if !is_valid_identifier(&node.id) {
        errors.push(DiagnosticError::sanitized(
            1,
            &path,
            "invalid_node_id",
            "^[a-z][a-z0-9_]{1,47}$",
            node.id.clone(),
            "Use lowercase snake_case node_id matching ^[a-z][a-z0-9_]{1,47}$",
        ));
    }

    if !seen_node_ids.insert(node.id.clone()) {
        errors.push(DiagnosticError::sanitized(
            1,
            &path,
            "duplicate_node_id",
            "globally unique node_id",
            node.id.clone(),
            "Give every ViewNode across all views a distinct `id`",
        ));
    }

    // Check icons on primitives that carry SF Symbol names
    match &node.kind {
        ViewNodeKind::EmptyState {
            icon: Some(icon), ..
        }
        | ViewNodeKind::ChipItem {
            icon: Some(icon), ..
        }
        | ViewNodeKind::Button {
            icon: Some(icon), ..
        } => {
            if !is_whitelisted_icon(icon) {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.icon"),
                    "unknown_icon",
                    "whitelisted SF Symbol name",
                    icon.clone(),
                    "Use a whitelisted SF Symbol icon name",
                ));
            }
        }
        ViewNodeKind::IconButton { icon, .. } => {
            if !is_whitelisted_icon(icon) {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.icon"),
                    "unknown_icon",
                    "whitelisted SF Symbol name",
                    icon.clone(),
                    "Use a whitelisted SF Symbol icon name",
                ));
            }
        }
        ViewNodeKind::Chart {
            threshold_line: Some(line),
            ..
        } if !line.value.is_finite() => {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.threshold_line.value"),
                "non_finite_threshold",
                "finite float",
                "non-finite",
                "Set threshold_line.value to a finite number",
            ));
        }
        ViewNodeKind::SegmentedControl { options, .. } => {
            validate_segmented_options_gate1(&path, options, errors);
        }
        ViewNodeKind::HeatmapGrid {
            days, scale_max, ..
        } => {
            if let Some(d) = days {
                if !(1..=366).contains(d) {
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
                if !s.is_finite() || *s <= 0.0 {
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
        ViewNodeKind::LiveTimer {
            default_seconds,
            preset_seconds,
            ..
        } => {
            if !(1..=14_400).contains(default_seconds) {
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
        ViewNodeKind::CoverShelf {
            columns: Some(cols),
            ..
        } if !(2..=5).contains(cols) => {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.columns"),
                "invalid_cover_shelf_columns",
                "2..=5",
                cols.to_string(),
                "Set cover_shelf.columns between 2 and 5",
            ));
        }
        ViewNodeKind::QuadrantBoard {
            quadrant_labels: Some(labels),
            ..
        } if labels.len() != 4 => {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.quadrant_labels"),
                "invalid_quadrant_labels_count",
                "exactly 4 labels",
                labels.len().to_string(),
                "Provide exactly 4 strings in quadrant_board.quadrant_labels",
            ));
        }
        ViewNodeKind::StampGrid {
            target_count,
            stamp_icon,
            ..
        } => {
            if let Some(tc) = target_count {
                if !(1..=366).contains(tc) {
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
                        icon.clone(),
                        "Use a whitelisted SF Symbol for stamp_grid.stamp_icon",
                    ));
                }
            }
        }
        ViewNodeKind::RandomPicker { data, options, .. } => {
            if data.is_none() && options.as_ref().is_none_or(Vec::is_empty) {
                errors.push(DiagnosticError::sanitized(
                    1,
                    path.clone(),
                    "missing_picker_source",
                    "data query or non-empty options",
                    "neither provided",
                    "Provide either `data` or non-empty `options` for random_picker",
                ));
            }
            if let Some(opts) = options {
                if opts.len() > 64 {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.options"),
                        "too_many_picker_options",
                        "<= 64 options",
                        opts.len().to_string(),
                        "Keep random_picker.options to at most 64 items",
                    ));
                }
            }
        }
        ViewNodeKind::MediaGallery {
            columns: Some(cols),
            ..
        } if !(2..=4).contains(cols) => {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.columns"),
                "invalid_media_gallery_columns",
                "2..=4",
                cols.to_string(),
                "Set media_gallery.columns between 2 and 4",
            ));
        }
        _ => {}
    }

    for (_, child) in node.all_child_nodes() {
        validate_view_node_gate1(view_id, child, seen_node_ids, errors);
    }
}

/// Minimum number of options a `segmented_control` must offer.
pub const MIN_SEGMENTED_OPTIONS: usize = 2;
/// Maximum number of options a `segmented_control` may offer.
pub const MAX_SEGMENTED_OPTIONS: usize = 6;

fn validate_segmented_options_gate1(
    path: &str,
    options: &[SegmentedOption],
    errors: &mut Vec<DiagnosticError>,
) {
    if !(MIN_SEGMENTED_OPTIONS..=MAX_SEGMENTED_OPTIONS).contains(&options.len()) {
        errors.push(DiagnosticError::sanitized(
            1,
            format!("{path}.options"),
            "invalid_segmented_options_count",
            format!("{MIN_SEGMENTED_OPTIONS}..={MAX_SEGMENTED_OPTIONS} options"),
            format!("{} options", options.len()),
            "Provide between 2 and 6 options for `segmented_control`",
        ));
    }

    let mut seen_values: BTreeSet<&str> = BTreeSet::new();
    for (idx, opt) in options.iter().enumerate() {
        let opt_path = format!("{path}.options[{idx}]");
        if opt.value.trim().is_empty() {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{opt_path}.value"),
                "blank_segmented_option_value",
                "non-empty option value",
                "blank",
                "Give every segmented option a non-empty `value`",
            ));
        } else if !seen_values.insert(opt.value.as_str()) {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{opt_path}.value"),
                "duplicate_segmented_option_value",
                "unique option value within the control",
                opt.value.clone(),
                "Give every segmented option a distinct `value`",
            ));
        }
        if opt.label.trim().is_empty() {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{opt_path}.label"),
                "blank_segmented_option_label",
                "non-empty option label",
                "blank",
                "Give every segmented option a non-empty `label`",
            ));
        }
        if let Some(icon) = &opt.icon {
            if !is_whitelisted_icon(icon) {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{opt_path}.icon"),
                    "unknown_icon",
                    "whitelisted SF Symbol name",
                    icon.clone(),
                    "Use a whitelisted SF Symbol icon name",
                ));
            }
        }
    }
}

fn value_compatible_with_type(val: &HolmValue, field_type: FieldType) -> bool {
    match (field_type, val) {
        (FieldType::Text | FieldType::Enum, HolmValue::Text(_)) => true,
        (FieldType::Number, HolmValue::Int(_)) => true,
        (FieldType::Number, HolmValue::Float(f)) => f.is_finite(),
        (FieldType::Bool, HolmValue::Bool(_)) => true,
        (FieldType::Timestamp, HolmValue::TimestampMs(_) | HolmValue::Int(_)) => true,
        _ => false,
    }
}

const fn expected_type_for_slot(slot: IndexSlot) -> &'static str {
    match slot {
        IndexSlot::Ts1 => "timestamp",
        IndexSlot::Num1 => "number",
        IndexSlot::Text1 => "text or enum",
    }
}
