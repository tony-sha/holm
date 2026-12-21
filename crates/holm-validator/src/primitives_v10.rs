//! Deterministic Gate 1 & Gate 2 validation rules for IR v1.0 (Holm v0.6.0):
//! - `PageArchetype`, `NodeStyle`, `tone_expr`, `CrossFilterSpec`, `MicroAtomNode`
//! - 5 sealed top-level primitives: `LayoutFrame`, `VisualPlot`, `PebbleJar`, `LivingScene`, `CreativeCanvas`
//! - `IslandMeta.cover_attachment_id` format check.

use std::collections::{BTreeMap, BTreeSet};

use holm_expr::{analyze_expr, parse_expr, EvalLevel};
use holm_ir::{
    CrossFilterSpec, IslandIr, LayoutFrameKind, LivingSceneKind, MicroAtomNode, PlotMark, ViewNode,
    ViewNodeKind, MAX_MICRO_ATOM_CHILDREN, MAX_MICRO_ATOM_DEPTH, MAX_MICRO_ATOM_NODES, MAX_PEBBLES,
    MAX_TONE_EXPR_LEN, STICKER_WHITELIST,
};

use crate::diagnostic::DiagnosticError;

fn is_valid_hex_64(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Validates `IslandMeta.cover_attachment_id` in Gate 1 when present.
pub fn validate_cover_attachment_id_gate1(
    cover_attachment_id: Option<&str>,
    errors: &mut Vec<DiagnosticError>,
) {
    if let Some(id) = cover_attachment_id {
        let trimmed = id.trim();
        if !trimmed.is_empty() && !is_valid_hex_64(trimmed) {
            errors.push(DiagnosticError::sanitized(
                1,
                "meta.cover_attachment_id",
                "invalid_attachment_id",
                "64 lowercase hex characters",
                "invalid format",
                "Use a valid 64-character lowercase hex SHA-256 attachment ID",
            ));
        }
    }
}

/// Validates `tone_expr` byte length limit (`<= 256 B`) in Gate 1.
pub fn validate_tone_expr_gate1(
    path: &str,
    tone_expr: Option<&str>,
    errors: &mut Vec<DiagnosticError>,
) {
    let Some(expr) = tone_expr else {
        return;
    };
    if expr.len() > MAX_TONE_EXPR_LEN {
        errors.push(DiagnosticError::sanitized(
            1,
            path,
            "tone_expr_too_long",
            format!("<= {MAX_TONE_EXPR_LEN} bytes"),
            format!("{} bytes", expr.len()),
            "Shorten `tone_expr` to 256 bytes or fewer",
        ));
    }
}

/// Validates `tone_expr` syntax and `EvalLevel` (row-level forbids aggregate calls).
pub fn validate_tone_expr_gate2(
    path: &str,
    tone_expr: &str,
    level: EvalLevel,
    errors: &mut Vec<DiagnosticError>,
) {
    let trimmed = tone_expr.trim();
    if trimmed.is_empty() {
        return;
    }
    let inner = trimmed
        .strip_prefix("expr:")
        .map(str::trim)
        .unwrap_or(trimmed);
    match parse_expr(inner).and_then(|expr| analyze_expr(&expr, level)) {
        Ok(_) => {}
        Err(err) => {
            errors.push(DiagnosticError::sanitized(
                2,
                path,
                "invalid_tone_expr",
                match level {
                    EvalLevel::Row => "valid row-level expression (no aggregates)",
                    EvalLevel::Group => "valid group-level expression",
                },
                err.to_string(),
                "Fix `tone_expr` syntax and avoid aggregate functions in row-level contexts",
            ));
        }
    }
}

/// Validates a bounded `MicroAtomNode` tree in Gate 1 (`depth <= 3`, `children <= 6`, `nodes <= 16`).
pub fn validate_micro_atom_tree_gate1(
    path: &str,
    root: &MicroAtomNode,
    errors: &mut Vec<DiagnosticError>,
) {
    fn walk(
        path: &str,
        node: &MicroAtomNode,
        depth: usize,
        total_nodes: &mut usize,
        errors: &mut Vec<DiagnosticError>,
    ) {
        *total_nodes += 1;
        if depth > MAX_MICRO_ATOM_DEPTH {
            errors.push(DiagnosticError::sanitized(
                1,
                path,
                "MICRO_ATOM_DEPTH_EXCEEDED",
                format!("depth <= {MAX_MICRO_ATOM_DEPTH}"),
                format!("depth {depth}"),
                "Flatten micro-atom card layout to at most 3 nested levels",
            ));
            return;
        }
        match node {
            MicroAtomNode::Row { children, .. } | MicroAtomNode::Col { children, .. } => {
                if children.len() > MAX_MICRO_ATOM_CHILDREN {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        path,
                        "MICRO_ATOM_CHILDREN_EXCEEDED",
                        format!("<= {MAX_MICRO_ATOM_CHILDREN} children"),
                        format!("{} children", children.len()),
                        "Reduce direct children inside micro-atom row/col to 6 or fewer",
                    ));
                }
                for (i, child) in children.iter().enumerate() {
                    walk(
                        &format!("{path}.children[{i}]"),
                        child,
                        depth + 1,
                        total_nodes,
                        errors,
                    );
                }
            }
            MicroAtomNode::MicroText {
                tone_expr,
                max_lines,
                ..
            } => {
                validate_tone_expr_gate1(
                    &format!("{path}.tone_expr"),
                    tone_expr.as_deref(),
                    errors,
                );
                if let Some(lines) = max_lines {
                    if !(1..=3).contains(lines) {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{path}.max_lines"),
                            "invalid_micro_text_lines",
                            "1..=3",
                            lines.to_string(),
                            "Set `max_lines` between 1 and 3",
                        ));
                    }
                }
            }
            MicroAtomNode::MicroBadge { tone_expr, .. }
            | MicroAtomNode::MicroMeter { tone_expr, .. }
            | MicroAtomNode::MicroSpark { tone_expr, .. } => {
                validate_tone_expr_gate1(
                    &format!("{path}.tone_expr"),
                    tone_expr.as_deref(),
                    errors,
                );
            }
            MicroAtomNode::MicroSpacer { weight } => {
                if let Some(w) = weight {
                    if !(1..=4).contains(w) {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{path}.weight"),
                            "invalid_micro_spacer_weight",
                            "1..=4",
                            w.to_string(),
                            "Set spacer `weight` between 1 and 4",
                        ));
                    }
                }
            }
            MicroAtomNode::MicroThumb { .. } => {}
        }
    }

    let mut total_nodes = 0usize;
    walk(path, root, 1, &mut total_nodes, errors);
    if total_nodes > MAX_MICRO_ATOM_NODES {
        errors.push(DiagnosticError::sanitized(
            1,
            path,
            "MICRO_ATOM_NODES_EXCEEDED",
            format!("<= {MAX_MICRO_ATOM_NODES} nodes"),
            format!("{total_nodes} nodes"),
            "Simplify micro-atom card layout to 16 nodes or fewer",
        ));
    }
}

/// Validates all `tone_expr` inside a `MicroAtomNode` tree using `EvalLevel::Row`.
pub fn validate_micro_atom_tone_exprs_gate2(
    path: &str,
    root: &MicroAtomNode,
    errors: &mut Vec<DiagnosticError>,
) {
    match root {
        MicroAtomNode::Row { children, .. } | MicroAtomNode::Col { children, .. } => {
            for (i, child) in children.iter().enumerate() {
                validate_micro_atom_tone_exprs_gate2(
                    &format!("{path}.children[{i}]"),
                    child,
                    errors,
                );
            }
        }
        MicroAtomNode::MicroText { tone_expr, .. }
        | MicroAtomNode::MicroBadge { tone_expr, .. }
        | MicroAtomNode::MicroMeter { tone_expr, .. }
        | MicroAtomNode::MicroSpark { tone_expr, .. } => {
            if let Some(expr) = tone_expr.as_deref() {
                validate_tone_expr_gate2(
                    &format!("{path}.tone_expr"),
                    expr,
                    EvalLevel::Row,
                    errors,
                );
            }
        }
        MicroAtomNode::MicroThumb { .. } | MicroAtomNode::MicroSpacer { .. } => {}
    }
}

/// Validates `NodeStyle`, `tone_expr`, `card_layout`, and the 5 IR v1.0 primitives in Gate 1.
pub fn validate_v10_node_gate1(path: &str, node: &ViewNode, errors: &mut Vec<DiagnosticError>) {
    if let Some(style) = &node.node_style {
        if let Some(rs) = style.row_span {
            if !(1..=2).contains(&rs) {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.node_style.row_span"),
                    "invalid_row_span",
                    "1 or 2",
                    rs.to_string(),
                    "Set `node_style.row_span` to 1 or 2",
                ));
            }
        }
    }
    validate_tone_expr_gate1(
        &format!("{path}.tone_expr"),
        node.tone_expr.as_deref(),
        errors,
    );

    match &node.kind {
        ViewNodeKind::List {
            card_layout: Some(layout),
            ..
        }
        | ViewNodeKind::RecordRow {
            card_layout: Some(layout),
            ..
        }
        | ViewNodeKind::Timeline {
            card_layout: Some(layout),
            ..
        }
        | ViewNodeKind::CoverShelf {
            card_layout: Some(layout),
            ..
        }
        | ViewNodeKind::KanbanBoard {
            card_layout: Some(layout),
            ..
        } => {
            validate_micro_atom_tree_gate1(&format!("{path}.card_layout"), layout, errors);
        }
        ViewNodeKind::LayoutFrame {
            frame_kind,
            columns,
            card_layout,
            ..
        } => {
            if let Some(cols) = columns {
                if !(2..=4).contains(cols) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.columns"),
                        "invalid_bento_columns",
                        "2..=4",
                        cols.to_string(),
                        "Set `layout_frame.columns` between 2 and 4",
                    ));
                }
            }
            if *frame_kind == LayoutFrameKind::BentoGrid && columns.is_none() {
                // Allowed: defaults to 2 columns on compact/medium and 3 on wide.
            }
            if let Some(layout) = card_layout {
                validate_micro_atom_tree_gate1(&format!("{path}.card_layout"), layout, errors);
            }
        }
        ViewNodeKind::VisualPlot {
            mark,
            data,
            x,
            y,
            band_low,
            band_high,
            ..
        } => {
            if data.trim().is_empty() || x.trim().is_empty() || y.trim().is_empty() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    path,
                    "invalid_visual_plot_binding",
                    "non-empty data, x, y",
                    "empty field",
                    "Specify non-empty `data`, `x`, and `y` on `visual_plot`",
                ));
            }
            if *mark == PlotMark::Band && (band_low.is_none() || band_high.is_none()) {
                errors.push(DiagnosticError::sanitized(
                    1,
                    path,
                    "missing_band_bounds",
                    "band_low and band_high",
                    "missing",
                    "Provide both `band_low` and `band_high` when `mark` is `band`",
                ));
            }
        }
        ViewNodeKind::PebbleJar {
            data,
            label_field,
            capacity,
            ..
        } => {
            if data.trim().is_empty() || label_field.trim().is_empty() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    path,
                    "invalid_pebble_jar_binding",
                    "non-empty data and label_field",
                    "empty field",
                    "Specify non-empty `data` and `label_field` on `pebble_jar`",
                ));
            }
            if let Some(cap) = capacity {
                if usize::from(*cap) > MAX_PEBBLES || *cap == 0 {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.capacity"),
                        "invalid_pebble_capacity",
                        format!("1..={MAX_PEBBLES}"),
                        cap.to_string(),
                        "Set `pebble_jar.capacity` between 1 and 60",
                    ));
                }
            }
        }
        ViewNodeKind::LivingScene {
            scene_kind,
            vector_preset,
            ..
        } => {
            if *scene_kind == LivingSceneKind::LiveVector && vector_preset.is_none() {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.vector_preset"),
                    "missing_vector_preset",
                    "liquid_cup | sprout_pot | budget_orb",
                    "none",
                    "Specify a whitelisted `vector_preset` for `living_scene(live_vector)`",
                ));
            }
        }
        ViewNodeKind::CreativeCanvas {
            base_attachment_id,
            sticker_field,
            ..
        } => {
            if let Some(id) = base_attachment_id {
                let trimmed = id.trim();
                if !trimmed.is_empty() && !is_valid_hex_64(trimmed) {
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
            if let Some(sticker) = sticker_field {
                let trimmed = sticker.trim();
                if trimmed.starts_with("sticker_") && !STICKER_WHITELIST.contains(&trimmed) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.sticker_field"),
                        "unknown_sticker",
                        "entry in STICKER_WHITELIST",
                        trimmed,
                        "Use a curated sticker ID from `STICKER_WHITELIST`",
                    ));
                }
            }
        }
        _ => {}
    }
}

/// Validates `cross_filter` consistency across an entire view (no self-loop, no dangling target).
pub fn validate_cross_filter_view_gate2(
    view_id: &str,
    root: &ViewNode,
    errors: &mut Vec<DiagnosticError>,
) {
    let mut sources: BTreeSet<String> = BTreeSet::new();
    let mut targets: Vec<(String, String)> = Vec::new();
    let mut node_channels: BTreeMap<String, (&'static str, String)> = BTreeMap::new();

    fn walk(
        view_id: &str,
        node: &ViewNode,
        sources: &mut BTreeSet<String>,
        targets: &mut Vec<(String, String)>,
        node_channels: &mut BTreeMap<String, (&'static str, String)>,
        errors: &mut Vec<DiagnosticError>,
    ) {
        if let Some(cf) = &node.cross_filter {
            match cf {
                CrossFilterSpec::Source { channel, .. } => {
                    if let Some((prev_role, prev_ch)) = node_channels.get(&node.id) {
                        if *prev_role == "target" && prev_ch == channel {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("views.{view_id}.{}.cross_filter", node.id),
                                "cross_filter_self_cycle",
                                "distinct source/target channel",
                                channel.clone(),
                                "A node cannot be both source and target on the same cross-filter channel",
                            ));
                        }
                    }
                    node_channels.insert(node.id.clone(), ("source", channel.clone()));
                    sources.insert(channel.clone());
                }
                CrossFilterSpec::Target { channel, .. } => {
                    if let Some((prev_role, prev_ch)) = node_channels.get(&node.id) {
                        if *prev_role == "source" && prev_ch == channel {
                            errors.push(DiagnosticError::sanitized(
                                2,
                                format!("views.{view_id}.{}.cross_filter", node.id),
                                "cross_filter_self_cycle",
                                "distinct source/target channel",
                                channel.clone(),
                                "A node cannot be both source and target on the same cross-filter channel",
                            ));
                        }
                    }
                    node_channels.insert(node.id.clone(), ("target", channel.clone()));
                    targets.push((node.id.clone(), channel.clone()));
                }
            }
        }
        // Check self-contradiction on VisualPlot cross_filter_key vs cross_filter Target on same node.
        if let (
            ViewNodeKind::VisualPlot {
                cross_filter_key: Some(_),
                ..
            },
            Some(CrossFilterSpec::Target { channel, .. }),
        ) = (&node.kind, &node.cross_filter)
        {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("views.{view_id}.{}.cross_filter", node.id),
                "cross_filter_self_cycle",
                "separate source and target nodes",
                channel.clone(),
                "Remove conflicting `cross_filter` target from a `visual_plot` that acts as source",
            ));
        }
        for (_, child) in node.all_child_nodes() {
            walk(view_id, child, sources, targets, node_channels, errors);
        }
    }

    walk(
        view_id,
        root,
        &mut sources,
        &mut targets,
        &mut node_channels,
        errors,
    );

    for (node_id, channel) in targets {
        if !sources.contains(&channel) {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("views.{view_id}.{node_id}.cross_filter"),
                "dangling_cross_filter_channel",
                "matching source channel in same view",
                channel,
                "Add a `cross_filter` source node on the same page with this channel",
            ));
        }
    }
}

/// Gate 2 field/query validation helper for `VisualPlot`, `LayoutFrame`, `PebbleJar`, `LivingScene`, `CreativeCanvas`.
pub fn validate_v10_node_fields_gate2(
    path: &str,
    _ir: &IslandIr,
    node: &ViewNode,
    inside_list: bool,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    let tone_level = if inside_list || matches!(node.kind, ViewNodeKind::RecordRow { .. }) {
        EvalLevel::Row
    } else {
        EvalLevel::Group
    };
    if let Some(expr) = node.tone_expr.as_deref() {
        validate_tone_expr_gate2(&format!("{path}.tone_expr"), expr, tone_level, errors);
    }

    match &node.kind {
        ViewNodeKind::List {
            card_layout: Some(layout),
            ..
        }
        | ViewNodeKind::RecordRow {
            card_layout: Some(layout),
            ..
        }
        | ViewNodeKind::Timeline {
            card_layout: Some(layout),
            ..
        }
        | ViewNodeKind::CoverShelf {
            card_layout: Some(layout),
            ..
        }
        | ViewNodeKind::KanbanBoard {
            card_layout: Some(layout),
            ..
        }
        | ViewNodeKind::LayoutFrame {
            card_layout: Some(layout),
            ..
        } => {
            validate_micro_atom_tone_exprs_gate2(&format!("{path}.card_layout"), layout, errors);
        }
        _ => {}
    }

    if let ViewNodeKind::VisualPlot {
        mark,
        data,
        band_low,
        band_high,
        ..
    } = &node.kind
    {
        if let Some(qid) = data.trim().strip_prefix("queries.") {
            if !query_cols.contains_key(qid) {
                errors.push(DiagnosticError::sanitized(
                    2,
                    format!("{path}.data"),
                    "unknown_query",
                    "defined query id",
                    qid,
                    "Reference an existing query ID in `visual_plot.data`",
                ));
            }
        }
        if *mark == PlotMark::Band {
            if let (Some(lo), Some(hi)) = (band_low.as_deref(), band_high.as_deref()) {
                if let (Ok(lo_n), Ok(hi_n)) = (lo.trim().parse::<f64>(), hi.trim().parse::<f64>()) {
                    if lo_n > hi_n {
                        errors.push(DiagnosticError::sanitized(
                            2,
                            path,
                            "invalid_band_range",
                            "band_low <= band_high",
                            format!("{lo_n} > {hi_n}"),
                            "Ensure `band_low` is less than or equal to `band_high`",
                        ));
                    }
                }
            }
        }
    }
}
