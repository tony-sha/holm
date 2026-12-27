use std::collections::{BTreeMap, BTreeSet};

use holm_ir::ir::SegmentedOption;
use holm_ir::{FieldSpec, FieldType, HolmValue, IndexSlot, IslandIr, ViewNode, ViewNodeKind};

use crate::diagnostic::{field_type_label, DiagnosticError};

const ACCENT_WHITELIST: &[&str] = &[
    "pine", "slate", "amber", "emerald", "indigo", "blue", "teal", "cyan", "mint", "green",
    "yellow", "orange", "red", "pink", "purple", "brown", "gray", "neutral",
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
    "seal",
    "seal.fill",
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
    "airplane",
    "airplane.fill",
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
    "map",
    "map.fill",
    "island",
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
    if ir.ir_version != "0.5"
        && ir.ir_version != "1.0"
        && ir.ir_version != "1.1"
        && ir.ir_version != "1.2"
    {
        errors.push(DiagnosticError::sanitized(
            1,
            "ir_version",
            "unsupported_ir_version",
            "\"0.5\", \"1.0\", \"1.1\", or \"1.2\"",
            ir.ir_version.clone(),
            "Set `ir_version` to \"0.5\", \"1.0\", \"1.1\", or \"1.2\"",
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
    crate::primitives_v10::validate_cover_attachment_id_gate1(
        ir.meta.cover_attachment_id.as_deref(),
        errors,
    );

    // 2.5 Optional ThemeSpec accent & pack_palette validation (closed #RRGGBB + WCAG AA >= 4.5:1)
    if let Some(theme) = ir.theme.as_ref() {
        if let Some(accent) = theme.accent.as_deref() {
            if !is_whitelisted_accent(accent) && holm_ir::parse_hex_rgb(accent).is_none() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    "theme.accent",
                    "unknown_theme_accent",
                    "whitelisted accent token or #RRGGBB hex",
                    accent.to_string(),
                    "Use a standard Holm accent token or #RRGGBB hex color",
                ));
            }
        }
        if let Some(palette) = theme.pack_palette.as_ref() {
            if let Err(pack_errors) = holm_ir::validate_theme_pack_palette(palette) {
                for err in pack_errors {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        "theme.pack_palette",
                        "invalid_theme_pack_palette",
                        "12 valid #RRGGBB colors passing WCAG AA >= 4.5:1",
                        err.to_string(),
                        "Ensure every light/dark slot is #RRGGBB and meets WCAG AA >= 4.5:1 contrast",
                    ));
                }
            }
        }
        if let Some(custom) = theme.custom_design.as_ref() {
            validate_custom_theme_design_gate1(custom, errors);
        }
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

    // Enum values & enum_labels validation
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

    if let Some(labels) = &spec.enum_labels {
        if spec.field_type != FieldType::Enum {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.enum_labels"),
                "invalid_enum_labels",
                "enum_labels on enum field only",
                field_type_label(spec.field_type),
                "Only define `enum_labels` on `enum` fields",
            ));
        } else {
            let allowed = spec.enum_values.as_deref().unwrap_or(&[]);
            for (k, v) in labels {
                if !allowed.iter().any(|a| a == k) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.enum_labels.{k}"),
                        "invalid_enum_labels",
                        "key listed in enum_values",
                        k.clone(),
                        "Every `enum_labels` key must exist in `enum_values`",
                    ));
                }
                if v.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.enum_labels.{k}"),
                        "invalid_enum_labels",
                        "non-empty display label",
                        "blank label",
                        "Provide a non-empty display label for every `enum_labels` entry",
                    ));
                }
            }
        }
    }

    // Engine-managed system field invariants (Item 99 A2)
    if spec.system {
        let allowed_system = matches!(spec.field_type, FieldType::Number | FieldType::Timestamp)
            || spec.default.is_some();
        if !allowed_system {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.system"),
                "invalid_system_field",
                "number, timestamp, or field with default",
                field_type_label(spec.field_type),
                "Only number, timestamp, or defaulted fields may be marked `system: true`",
            ));
        }
        if spec.field_type == FieldType::Number {
            if let Some(max) = spec.max {
                if max.is_finite() && max < 1000.0 {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.max"),
                        "invalid_system_field_max",
                        "max >= 1000 or omitted for system numeric field",
                        format!("max={max}"),
                        "Remove small `max` cap or set `max >= 1000` on `system: true` numeric fields",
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
            icon,
            starter_prompts,
            ..
        } => {
            if let Some(icon) = icon {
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
            if let Some(prompts) = starter_prompts {
                if prompts.len() > 12 {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.starter_prompts"),
                        "invalid_starter_prompts",
                        "at most 12 starter_prompts",
                        format!("len={}", prompts.len()),
                        "Keep `empty_state.starter_prompts` to at most 12 items",
                    ));
                }
                let mut seen_prompt_ids = BTreeSet::new();
                for (idx, item) in prompts.iter().enumerate() {
                    if item.id.trim().is_empty() || !seen_prompt_ids.insert(item.id.clone()) {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{path}.starter_prompts[{idx}].id"),
                            "invalid_starter_prompts",
                            "unique non-empty starter prompt id",
                            item.id.clone(),
                            "Give every `starter_prompts` item a unique non-empty `id`",
                        ));
                    }
                    if item.title.trim().is_empty() {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{path}.starter_prompts[{idx}].title"),
                            "invalid_starter_prompts",
                            "non-empty starter prompt title",
                            "blank title",
                            "Provide a non-empty `title` for every `starter_prompts` item",
                        ));
                    }
                    if !item.prefill.is_empty()
                        && item
                            .target_form_id
                            .as_deref()
                            .map(str::trim)
                            .is_none_or(str::is_empty)
                    {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{path}.starter_prompts[{idx}].target_form_id"),
                            "invalid_starter_prompts",
                            "target_form_id when prefill is non-empty",
                            "missing target_form_id",
                            "Set `target_form_id` on any `starter_prompts` item that supplies `prefill`",
                        ));
                    }
                }
            }
        }
        ViewNodeKind::Form {
            sample_prompts: Some(prompts),
            ..
        } => {
            if prompts.len() > 6 {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.sample_prompts"),
                    "invalid_sample_prompts",
                    "at most 6 sample_prompts",
                    format!("len={}", prompts.len()),
                    "Keep `form.sample_prompts` to at most 6 items",
                ));
            }
            for (idx, p) in prompts.iter().enumerate() {
                let trimmed = p.trim();
                if trimmed.is_empty() || trimmed.chars().count() > 60 {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.sample_prompts[{idx}]"),
                        "invalid_sample_prompts",
                        "non-empty string <= 60 chars",
                        format!("chars={}", trimmed.chars().count()),
                        "Each `sample_prompts` entry must be non-empty and at most 60 characters",
                    ));
                }
            }
        }
        ViewNodeKind::ChipItem {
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
            date_field,
            days,
            scale_max,
            ..
        } => {
            crate::primitives_time::validate_heatmap_grid_gate1(
                &path, date_field, *days, *scale_max, errors,
            );
        }
        ViewNodeKind::LiveTimer {
            default_seconds,
            preset_seconds,
            ..
        } => {
            crate::primitives_time::validate_live_timer_gate1(
                &path,
                *default_seconds,
                preset_seconds.as_deref(),
                errors,
            );
        }
        ViewNodeKind::Timeline {
            date_field,
            title,
            media_field,
            ..
        } => {
            crate::primitives_time::validate_timeline_gate1(
                &path,
                date_field,
                title,
                media_field.as_deref(),
                errors,
            );
        }
        ViewNodeKind::CoverShelf { .. }
        | ViewNodeKind::KanbanBoard { .. }
        | ViewNodeKind::QuadrantBoard { .. } => {
            crate::primitives_space::validate_space_primitive_gate1(&path, &node.kind, errors);
        }
        ViewNodeKind::StampGrid { .. }
        | ViewNodeKind::RandomPicker { .. }
        | ViewNodeKind::MediaGallery { .. } => {
            crate::primitives_gamify::validate_gamify_node_gate1(&path, &node.kind, errors);
        }
        ViewNodeKind::ImagePinboard { .. }
        | ViewNodeKind::Filmstrip { .. }
        | ViewNodeKind::CompareSlider { .. } => {
            crate::primitives_media_v5::validate_media_v5_node_gate1(&path, &node.kind, errors);
        }
        ViewNodeKind::TactileDial { .. } => {
            crate::primitives_tactile::validate_tactile_node_gate1(&path, &node.kind, errors);
        }
        ViewNodeKind::CodeDiff { .. }
        | ViewNodeKind::LogStream { .. }
        | ViewNodeKind::JsonTree { .. }
        | ViewNodeKind::ArtifactCanvas { .. }
        | ViewNodeKind::NodeGraph { .. }
        | ViewNodeKind::IntervalTrack { .. } => {
            crate::primitives_dev::validate_dev_primitive_gate1(&path, &node.kind, errors);
        }
        _ => {}
    }

    crate::primitives_v10::validate_v10_node_gate1(&path, node, errors);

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

const VALID_CUSTOM_SHADOW_STYLES: &[&str] = &["none", "soft", "hard", "recessed", "frosted"];
const VALID_CUSTOM_SURFACE_PATTERNS: &[&str] = &[
    "none",
    "dots",
    "grid",
    "diagonal",
    "paper_grain",
    "linen_weave",
    "halftone_soft",
    "terrazzo_subtle",
];

fn validate_custom_theme_design_gate1(
    custom: &holm_ir::CustomThemeDesign,
    errors: &mut Vec<DiagnosticError>,
) {
    let color_fields: [(&str, Option<&str>); 8] = [
        ("canvas_bg", custom.canvas_bg.as_deref()),
        ("card_bg", custom.card_bg.as_deref()),
        ("ink_primary", custom.ink_primary.as_deref()),
        ("ink_secondary", custom.ink_secondary.as_deref()),
        ("accent", custom.accent.as_deref()),
        ("accent_fg", custom.accent_fg.as_deref()),
        ("accent_secondary", custom.accent_secondary.as_deref()),
        ("border_color", custom.border_color.as_deref()),
    ];

    for (field, val) in color_fields {
        if let Some(raw) = val {
            if !holm_ir::is_valid_hex_color(raw) {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("theme.custom_design.{field}"),
                    "invalid_custom_theme_color",
                    "#RRGGBB hex color",
                    raw.to_string(),
                    "Use strict 7-character #RRGGBB hex color strings",
                ));
            }
        }
    }

    if let Some(radius) = custom.card_radius {
        if radius > 24 {
            errors.push(DiagnosticError::sanitized(
                1,
                "theme.custom_design.card_radius",
                "invalid_custom_theme_bounds",
                "0..=24",
                radius.to_string(),
                "Clamp `card_radius` to 0..=24",
            ));
        }
    }
    if let Some(width) = custom.border_width {
        if width > 3 {
            errors.push(DiagnosticError::sanitized(
                1,
                "theme.custom_design.border_width",
                "invalid_custom_theme_bounds",
                "0..=3",
                width.to_string(),
                "Clamp `border_width` to 0..=3",
            ));
        }
    }
    if let Some(shadow) = custom.shadow_style.as_deref() {
        if !VALID_CUSTOM_SHADOW_STYLES.contains(&shadow) {
            errors.push(DiagnosticError::sanitized(
                1,
                "theme.custom_design.shadow_style",
                "invalid_custom_theme_token",
                "none|soft|hard|recessed|frosted",
                shadow.to_string(),
                "Use one of the allowed shadow_style enum values",
            ));
        }
    }
    if let Some(pattern) = custom.surface_pattern.as_deref() {
        if !VALID_CUSTOM_SURFACE_PATTERNS.contains(&pattern) {
            errors.push(DiagnosticError::sanitized(
                1,
                "theme.custom_design.surface_pattern",
                "invalid_custom_theme_token",
                "none|dots|grid|diagonal|paper_grain|linen_weave|halftone_soft|terrazzo_subtle",
                pattern.to_string(),
                "Use one of the allowed surface_pattern enum values",
            ));
        }
    }

    let contrast_pairs: [(&str, Option<&str>, &str, Option<&str>); 5] = [
        (
            "ink_primary",
            custom.ink_primary.as_deref(),
            "canvas_bg",
            custom.canvas_bg.as_deref(),
        ),
        (
            "ink_primary",
            custom.ink_primary.as_deref(),
            "card_bg",
            custom.card_bg.as_deref(),
        ),
        (
            "ink_secondary",
            custom.ink_secondary.as_deref(),
            "card_bg",
            custom.card_bg.as_deref(),
        ),
        (
            "ink_secondary",
            custom.ink_secondary.as_deref(),
            "canvas_bg",
            custom.canvas_bg.as_deref(),
        ),
        (
            "accent_fg",
            custom.accent_fg.as_deref(),
            "accent",
            custom.accent.as_deref(),
        ),
    ];

    for (fg_name, fg_opt, bg_name, bg_opt) in contrast_pairs {
        if let (Some(fg), Some(bg)) = (fg_opt, bg_opt) {
            if let Some(ratio) = holm_ir::contrast_ratio_hex(fg, bg) {
                if ratio < holm_ir::WCAG_AA_MIN_CONTRAST {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("theme.custom_design.{fg_name}"),
                        "low_custom_theme_contrast",
                        "WCAG AA contrast >= 4.5:1",
                        format!("{fg} on {bg} ({ratio:.2}:1 against {bg_name})"),
                        "Adjust foreground/background lightness to meet WCAG AA >= 4.5:1 contrast",
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_whitelisted_accent, is_whitelisted_icon};

    #[test]
    fn seal_icons_are_whitelisted() {
        assert!(is_whitelisted_icon("seal"));
        assert!(is_whitelisted_icon("seal.fill"));
        assert!(!is_whitelisted_icon("seal.fill.unknown"));
    }

    #[test]
    fn accent_whitelist_still_matches() {
        assert!(!is_whitelisted_accent("vermilion"));
        assert!(is_whitelisted_accent("red"));
        assert!(!is_whitelisted_accent("not-a-color"));
    }
}
