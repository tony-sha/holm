use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{
    IslandIr, ViewNodeKind, ARTIFACT_CANVAS_MODES, ARTIFACT_CHECK_STATUSES, CODE_DIFF_LANGUAGES,
    INTERVAL_TRACK_MODES, INTERVAL_TRACK_STATUSES, NODE_GRAPH_DIRECTIONS, NODE_GRAPH_EDGE_STYLES,
    NODE_GRAPH_LAYOUTS, NODE_GRAPH_STATUSES,
};

use crate::diagnostic::DiagnosticError;

pub const MAX_CODE_DIFF_LINES: u32 = 400;
pub const MAX_LOG_STREAM_LINES: u32 = 500;
pub const MAX_LOG_STREAM_STATIC_ENTRIES: usize = 200;
pub const MAX_JSON_TREE_NODES: u32 = 500;
pub const MAX_JSON_TREE_EXPAND_DEPTH: u32 = 6;
pub const MAX_DEV_STATIC_PAYLOAD_BYTES: usize = 65_536;
pub const MAX_ARTIFACT_CANVAS_ITEMS: usize = 8;
pub const MAX_ARTIFACT_CANVAS_CHECKS: usize = 12;
pub const MAX_LOCAL_IMAGE_PATH_LEN: usize = 512;
pub const MAX_NODE_GRAPH_NODES: usize = 24;
pub const MAX_NODE_GRAPH_EDGES: usize = 48;
pub const MAX_NODE_GRAPH_BADGES: usize = 4;
pub const MAX_INTERVAL_TRACK_ENTRIES: usize = 60;

/// Returns true if `s` matches `^[a-zA-Z0-9_-]{1,48}$`.
#[must_use]
pub fn is_valid_command_slug(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 48
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

/// Returns true if `s` is a 64-character lowercase hex SHA-256 attachment ID.
#[must_use]
pub fn is_valid_hex_64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Strict Gate 1 security check for `local_image_path` on `ArtifactCanvas`.
/// Requires:
/// - starts with `/`
/// - length `<= 512`
/// - no `..` traversal or control chars / NUL
/// - no `http://`, `https://`, `file://`, or `data:`
/// - extension `.png`, `.jpg`, `.jpeg`, or `.webp` (case-insensitive)
#[must_use]
pub fn is_valid_local_image_path(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > MAX_LOCAL_IMAGE_PATH_LEN {
        return false;
    }
    if !raw.starts_with('/') {
        return false;
    }
    if raw.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return false;
    }
    if raw.contains("..") {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    for forbidden in ["http://", "https://", "file://", "data:"] {
        if lower.contains(forbidden) {
            return false;
        }
    }
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
}

/// Gate 1 static validation for IR v1.1 developer primitives and IR v1.2 universal primitives.
pub fn validate_dev_primitive_gate1(
    path: &str,
    kind: &ViewNodeKind,
    errors: &mut Vec<DiagnosticError>,
) {
    match kind {
        ViewNodeKind::CodeDiff {
            language,
            view_mode,
            diff_text,
            before_text,
            after_text,
            max_lines,
            ..
        } => {
            if let Some(lang) = language {
                let norm = lang.trim().to_ascii_lowercase();
                if !CODE_DIFF_LANGUAGES.contains(&norm.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.language"),
                        "invalid_code_diff_language",
                        CODE_DIFF_LANGUAGES.join(" | "),
                        lang.clone(),
                        "Use a supported language identifier or \"plain\"",
                    ));
                }
            }
            if let Some(mode) = view_mode {
                let norm = mode.trim().to_ascii_lowercase();
                if norm != "unified" && norm != "split" {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.view_mode"),
                        "invalid_code_diff_view_mode",
                        "\"unified\" or \"split\"",
                        mode.clone(),
                        "Set `view_mode` to \"unified\" or \"split\"",
                    ));
                }
            }
            if let Some(max) = max_lines {
                if *max == 0 || *max > MAX_CODE_DIFF_LINES {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.max_lines"),
                        "invalid_code_diff_max_lines",
                        format!("1..={MAX_CODE_DIFF_LINES}"),
                        max.to_string(),
                        format!("Set `max_lines` within 1..={MAX_CODE_DIFF_LINES}"),
                    ));
                }
            }
            check_payload_bytes(path, "diff_text", diff_text.as_deref(), errors);
            check_payload_bytes(path, "before_text", before_text.as_deref(), errors);
            check_payload_bytes(path, "after_text", after_text.as_deref(), errors);
        }
        ViewNodeKind::LogStream {
            entries,
            raw_log,
            max_lines,
            ..
        } => {
            if entries.len() > MAX_LOG_STREAM_STATIC_ENTRIES {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.entries"),
                    "too_many_log_stream_entries",
                    format!("<= {MAX_LOG_STREAM_STATIC_ENTRIES} static entries"),
                    entries.len().to_string(),
                    format!("Limit static `entries` to at most {MAX_LOG_STREAM_STATIC_ENTRIES}"),
                ));
            }
            if let Some(max) = max_lines {
                if *max == 0 || *max > MAX_LOG_STREAM_LINES {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.max_lines"),
                        "invalid_log_stream_max_lines",
                        format!("1..={MAX_LOG_STREAM_LINES}"),
                        max.to_string(),
                        format!("Set `max_lines` within 1..={MAX_LOG_STREAM_LINES}"),
                    ));
                }
            }
            check_payload_bytes(path, "raw_log", raw_log.as_deref(), errors);
            let entries_bytes: usize = entries
                .iter()
                .map(|e| {
                    e.message.len()
                        + e.timestamp.as_deref().map_or(0, str::len)
                        + e.level.as_deref().map_or(0, str::len)
                        + e.group.as_deref().map_or(0, str::len)
                        + e.detail.as_deref().map_or(0, str::len)
                })
                .sum();
            if entries_bytes > MAX_DEV_STATIC_PAYLOAD_BYTES {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.entries"),
                    "dev_payload_too_large",
                    format!("<= {MAX_DEV_STATIC_PAYLOAD_BYTES} bytes"),
                    format!("{entries_bytes} bytes"),
                    format!("Keep inline log entries under {MAX_DEV_STATIC_PAYLOAD_BYTES} bytes"),
                ));
            }
        }
        ViewNodeKind::JsonTree {
            json_text,
            initial_expand_depth,
            max_nodes,
            ..
        } => {
            if let Some(depth) = initial_expand_depth {
                if *depth > MAX_JSON_TREE_EXPAND_DEPTH {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.initial_expand_depth"),
                        "invalid_json_tree_expand_depth",
                        format!("0..={MAX_JSON_TREE_EXPAND_DEPTH}"),
                        depth.to_string(),
                        format!(
                            "Set `initial_expand_depth` within 0..={MAX_JSON_TREE_EXPAND_DEPTH}"
                        ),
                    ));
                }
            }
            if let Some(max) = max_nodes {
                if *max == 0 || *max > MAX_JSON_TREE_NODES {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.max_nodes"),
                        "invalid_json_tree_max_nodes",
                        format!("1..={MAX_JSON_TREE_NODES}"),
                        max.to_string(),
                        format!("Set `max_nodes` within 1..={MAX_JSON_TREE_NODES}"),
                    ));
                }
            }
            check_payload_bytes(path, "json_text", json_text.as_deref(), errors);
        }
        ViewNodeKind::ArtifactCanvas {
            mode,
            items,
            checks,
            ..
        } => {
            if let Some(m) = mode {
                let norm = m.trim().to_ascii_lowercase();
                if !ARTIFACT_CANVAS_MODES.contains(&norm.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.mode"),
                        "invalid_artifact_canvas_mode",
                        ARTIFACT_CANVAS_MODES.join(" | "),
                        m.clone(),
                        "Set `mode` to \"single\", \"compare\", or \"gallery\"",
                    ));
                }
            }
            if items.is_empty() || items.len() > MAX_ARTIFACT_CANVAS_ITEMS {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.items"),
                    "invalid_artifact_canvas_item_count",
                    format!("1..={MAX_ARTIFACT_CANVAS_ITEMS}"),
                    items.len().to_string(),
                    format!("Provide 1..={MAX_ARTIFACT_CANVAS_ITEMS} artifact items"),
                ));
            }
            let mut seen_items = BTreeSet::new();
            for (idx, item) in items.iter().enumerate() {
                let ipath = format!("{path}.items[{idx}]");
                if !is_valid_command_slug(&item.id) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{ipath}.id"),
                        "invalid_slug",
                        "^[a-zA-Z0-9_-]{1,48}$",
                        item.id.clone(),
                        "Use alphanumeric, `_`, or `-` (1..=48 chars)",
                    ));
                } else if !seen_items.insert(item.id.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{ipath}.id"),
                        "duplicate_artifact_item_id",
                        "unique item id",
                        item.id.clone(),
                        "Give each artifact item a unique `id`",
                    ));
                }
                if item.label.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{ipath}.label"),
                        "empty_artifact_label",
                        "non-empty label",
                        "empty",
                        "Provide a short label for each artifact",
                    ));
                }
                if item.attachment_id.is_none() && item.local_image_path.is_none() {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        ipath.clone(),
                        "missing_artifact_image_source",
                        "attachment_id or local_image_path",
                        "none",
                        "Specify `attachment_id` or a validated `local_image_path`",
                    ));
                }
                for (fname, aid) in [
                    ("attachment_id", &item.attachment_id),
                    ("before_attachment_id", &item.before_attachment_id),
                ] {
                    if let Some(val) = aid.as_deref() {
                        if !is_valid_hex_64(val) {
                            errors.push(DiagnosticError::sanitized(
                                1,
                                format!("{ipath}.{fname}"),
                                "invalid_attachment_id",
                                "64-char lowercase hex SHA-256",
                                val.chars().take(24).collect::<String>(),
                                "Use a valid 64-character lowercase hex attachment ID",
                            ));
                        }
                    }
                }
                for (fname, lp) in [
                    ("local_image_path", &item.local_image_path),
                    ("before_local_image_path", &item.before_local_image_path),
                ] {
                    if let Some(val) = lp.as_deref() {
                        if !is_valid_local_image_path(val) {
                            errors.push(DiagnosticError::sanitized(
                                1,
                                format!("{ipath}.{fname}"),
                                "invalid_local_image_path",
                                "absolute .png|.jpg|.jpeg|.webp path <= 512 chars without .. or URL scheme",
                                "rejected_path",
                                "Use a clean absolute local image path (.png, .jpg, .jpeg, .webp)",
                            ));
                        }
                    }
                }
            }
            if checks.len() > MAX_ARTIFACT_CANVAS_CHECKS {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.checks"),
                    "too_many_artifact_checks",
                    format!("<= {MAX_ARTIFACT_CANVAS_CHECKS}"),
                    checks.len().to_string(),
                    format!("Limit `checks` to at most {MAX_ARTIFACT_CANVAS_CHECKS}"),
                ));
            }
            let mut seen_checks = BTreeSet::new();
            for (idx, chk) in checks.iter().enumerate() {
                let cpath = format!("{path}.checks[{idx}]");
                if !is_valid_command_slug(&chk.id) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{cpath}.id"),
                        "invalid_slug",
                        "^[a-zA-Z0-9_-]{1,48}$",
                        chk.id.clone(),
                        "Use alphanumeric, `_`, or `-` (1..=48 chars)",
                    ));
                } else if !seen_checks.insert(chk.id.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{cpath}.id"),
                        "duplicate_artifact_check_id",
                        "unique check id",
                        chk.id.clone(),
                        "Give each check a unique `id`",
                    ));
                }
                if chk.label.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{cpath}.label"),
                        "empty_check_label",
                        "non-empty label",
                        "empty",
                        "Provide a label for each check pill",
                    ));
                }
                let st = chk.status.trim().to_ascii_lowercase();
                if !ARTIFACT_CHECK_STATUSES.contains(&st.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{cpath}.status"),
                        "invalid_artifact_check_status",
                        ARTIFACT_CHECK_STATUSES.join(" | "),
                        chk.status.clone(),
                        "Set check `status` to pass, fail, warn, or pending",
                    ));
                }
            }
        }
        ViewNodeKind::NodeGraph {
            layout,
            direction,
            nodes,
            edges,
            ..
        } => {
            if let Some(l) = layout {
                let norm = l.trim().to_ascii_lowercase();
                if !NODE_GRAPH_LAYOUTS.contains(&norm.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.layout"),
                        "invalid_node_graph_layout",
                        NODE_GRAPH_LAYOUTS.join(" | "),
                        l.clone(),
                        "Set `layout` to dag, state, or layers",
                    ));
                }
            }
            if let Some(d) = direction {
                let norm = d.trim().to_ascii_lowercase();
                if !NODE_GRAPH_DIRECTIONS.contains(&norm.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.direction"),
                        "invalid_node_graph_direction",
                        NODE_GRAPH_DIRECTIONS.join(" | "),
                        d.clone(),
                        "Set `direction` to lr or tb",
                    ));
                }
            }
            if nodes.is_empty() || nodes.len() > MAX_NODE_GRAPH_NODES {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.nodes"),
                    "invalid_node_graph_node_count",
                    format!("1..={MAX_NODE_GRAPH_NODES}"),
                    nodes.len().to_string(),
                    format!("Provide 1..={MAX_NODE_GRAPH_NODES} graph nodes"),
                ));
            }
            let mut node_ids = BTreeSet::new();
            for (idx, n) in nodes.iter().enumerate() {
                let npath = format!("{path}.nodes[{idx}]");
                if !is_valid_command_slug(&n.id) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{npath}.id"),
                        "invalid_slug",
                        "^[a-zA-Z0-9_-]{1,48}$",
                        n.id.clone(),
                        "Use alphanumeric, `_`, or `-` (1..=48 chars)",
                    ));
                } else if !node_ids.insert(n.id.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{npath}.id"),
                        "duplicate_node_graph_id",
                        "unique node id",
                        n.id.clone(),
                        "Give each graph node a unique `id`",
                    ));
                }
                if n.label.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{npath}.label"),
                        "empty_node_graph_label",
                        "non-empty label",
                        "empty",
                        "Provide a label for each graph node",
                    ));
                }
                if let Some(st) = n.status.as_deref() {
                    let norm = st.trim().to_ascii_lowercase();
                    if !NODE_GRAPH_STATUSES.contains(&norm.as_str()) {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{npath}.status"),
                            "invalid_node_graph_status",
                            NODE_GRAPH_STATUSES.join(" | "),
                            st.to_string(),
                            "Set node `status` to healthy, active, warn, error, or idle",
                        ));
                    }
                }
                if n.badges.len() > MAX_NODE_GRAPH_BADGES {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{npath}.badges"),
                        "too_many_node_badges",
                        format!("<= {MAX_NODE_GRAPH_BADGES}"),
                        n.badges.len().to_string(),
                        format!("Limit `badges` to at most {MAX_NODE_GRAPH_BADGES} per node"),
                    ));
                }
            }
            if edges.len() > MAX_NODE_GRAPH_EDGES {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.edges"),
                    "too_many_node_graph_edges",
                    format!("<= {MAX_NODE_GRAPH_EDGES}"),
                    edges.len().to_string(),
                    format!("Limit `edges` to at most {MAX_NODE_GRAPH_EDGES}"),
                ));
            }
            for (idx, e) in edges.iter().enumerate() {
                let epath = format!("{path}.edges[{idx}]");
                if !node_ids.contains(e.from.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{epath}.from"),
                        "unknown_graph_edge_endpoint",
                        "existing node id",
                        e.from.clone(),
                        "Reference a defined node id in `edges[].from`",
                    ));
                }
                if !node_ids.contains(e.to.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{epath}.to"),
                        "unknown_graph_edge_endpoint",
                        "existing node id",
                        e.to.clone(),
                        "Reference a defined node id in `edges[].to`",
                    ));
                }
                if let Some(st) = e.style.as_deref() {
                    let norm = st.trim().to_ascii_lowercase();
                    if !NODE_GRAPH_EDGE_STYLES.contains(&norm.as_str()) {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{epath}.style"),
                            "invalid_graph_edge_style",
                            NODE_GRAPH_EDGE_STYLES.join(" | "),
                            st.to_string(),
                            "Set edge `style` to solid or dashed",
                        ));
                    }
                }
            }
        }
        ViewNodeKind::IntervalTrack {
            mode, intervals, ..
        } => {
            if let Some(m) = mode {
                let norm = m.trim().to_ascii_lowercase();
                if !INTERVAL_TRACK_MODES.contains(&norm.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{path}.mode"),
                        "invalid_interval_track_mode",
                        INTERVAL_TRACK_MODES.join(" | "),
                        m.clone(),
                        "Set `mode` to waterfall, swimlane, or gantt",
                    ));
                }
            }
            if intervals.is_empty() || intervals.len() > MAX_INTERVAL_TRACK_ENTRIES {
                errors.push(DiagnosticError::sanitized(
                    1,
                    format!("{path}.intervals"),
                    "invalid_interval_count",
                    format!("1..={MAX_INTERVAL_TRACK_ENTRIES}"),
                    intervals.len().to_string(),
                    format!("Provide 1..={MAX_INTERVAL_TRACK_ENTRIES} intervals"),
                ));
            }
            let mut ids = BTreeSet::new();
            for (idx, item) in intervals.iter().enumerate() {
                let ipath = format!("{path}.intervals[{idx}]");
                if !is_valid_command_slug(&item.id) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{ipath}.id"),
                        "invalid_slug",
                        "^[a-zA-Z0-9_-]{1,48}$",
                        item.id.clone(),
                        "Use alphanumeric, `_`, or `-` (1..=48 chars)",
                    ));
                } else if !ids.insert(item.id.as_str()) {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{ipath}.id"),
                        "duplicate_interval_id",
                        "unique interval id",
                        item.id.clone(),
                        "Give each interval a unique `id`",
                    ));
                }
                if item.label.trim().is_empty() {
                    errors.push(DiagnosticError::sanitized(
                        1,
                        format!("{ipath}.label"),
                        "empty_interval_label",
                        "non-empty label",
                        "empty",
                        "Provide a label for each interval",
                    ));
                }
                if let Some(st) = item.status.as_deref() {
                    let norm = st.trim().to_ascii_lowercase();
                    if !INTERVAL_TRACK_STATUSES.contains(&norm.as_str()) {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            format!("{ipath}.status"),
                            "invalid_interval_status",
                            INTERVAL_TRACK_STATUSES.join(" | "),
                            st.to_string(),
                            "Set interval `status` to ok, warn, error, or running",
                        ));
                    }
                }
            }
            for (idx, item) in intervals.iter().enumerate() {
                if let Some(pid) = item.parent_id.as_deref() {
                    let ipath = format!("{path}.intervals[{idx}].parent_id");
                    if pid == item.id {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            ipath,
                            "interval_self_parent",
                            "distinct parent interval id",
                            pid.to_string(),
                            "An interval cannot be its own parent",
                        ));
                    } else if !ids.contains(pid) {
                        errors.push(DiagnosticError::sanitized(
                            1,
                            ipath,
                            "unknown_interval_parent",
                            "existing interval id",
                            pid.to_string(),
                            "Reference a defined interval id in `parent_id`",
                        ));
                    }
                }
            }
        }
        _ => {}
    }
}

/// Gate 2 semantic reference validation for `source_query` and field bindings on
/// `code_diff`, `log_stream`, and `json_tree`.
pub fn validate_dev_primitive_fields_gate2(
    path: &str,
    _ir: &IslandIr,
    kind: &ViewNodeKind,
    query_cols: &BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) {
    match kind {
        ViewNodeKind::CodeDiff {
            source_query,
            diff_field,
            before_field,
            after_field,
            file_path_field,
            language_field,
            ..
        } => {
            let cols = source_query
                .as_deref()
                .and_then(|q| check_source_query_ref(path, q, query_cols, errors));
            for (fname, fval) in [
                ("diff_field", diff_field),
                ("before_field", before_field),
                ("after_field", after_field),
                ("file_path_field", file_path_field),
                ("language_field", language_field),
            ] {
                if let Some(field) = fval.as_deref() {
                    check_query_field(path, fname, field, cols, source_query.is_some(), errors);
                }
            }
        }
        ViewNodeKind::LogStream {
            source_query,
            log_field,
            timestamp_field,
            level_field,
            group_field,
            message_field,
            detail_field,
            ..
        } => {
            let cols = source_query
                .as_deref()
                .and_then(|q| check_source_query_ref(path, q, query_cols, errors));
            for (fname, fval) in [
                ("log_field", log_field),
                ("timestamp_field", timestamp_field),
                ("level_field", level_field),
                ("group_field", group_field),
                ("message_field", message_field),
                ("detail_field", detail_field),
            ] {
                if let Some(field) = fval.as_deref() {
                    check_query_field(path, fname, field, cols, source_query.is_some(), errors);
                }
            }
        }
        ViewNodeKind::JsonTree {
            source_query,
            json_field,
            ..
        } => {
            let cols = source_query
                .as_deref()
                .and_then(|q| check_source_query_ref(path, q, query_cols, errors));
            if let Some(field) = json_field.as_deref() {
                check_query_field(
                    path,
                    "json_field",
                    field,
                    cols,
                    source_query.is_some(),
                    errors,
                );
            }
        }
        _ => {}
    }
}

fn check_payload_bytes(
    path: &str,
    field: &str,
    val: Option<&str>,
    errors: &mut Vec<DiagnosticError>,
) {
    if let Some(text) = val {
        if text.len() > MAX_DEV_STATIC_PAYLOAD_BYTES {
            errors.push(DiagnosticError::sanitized(
                1,
                format!("{path}.{field}"),
                "dev_payload_too_large",
                format!("<= {MAX_DEV_STATIC_PAYLOAD_BYTES} bytes"),
                format!("{} bytes", text.len()),
                format!("Keep `{field}` within {MAX_DEV_STATIC_PAYLOAD_BYTES} bytes"),
            ));
        }
    }
}

fn check_source_query_ref<'a>(
    path: &str,
    raw: &str,
    query_cols: &'a BTreeMap<String, BTreeSet<String>>,
    errors: &mut Vec<DiagnosticError>,
) -> Option<&'a BTreeSet<String>> {
    let trimmed = raw.trim();
    let Some(qid) = trimmed.strip_prefix("queries.") else {
        errors.push(DiagnosticError::sanitized(
            2,
            format!("{path}.source_query"),
            "invalid_data_ref",
            "queries.<query_id>",
            trimmed,
            "Bind `source_query` to `queries.<query_id>`",
        ));
        return None;
    };
    if let Some(cols) = query_cols.get(qid) {
        Some(cols)
    } else {
        errors.push(DiagnosticError::sanitized(
            2,
            format!("{path}.source_query"),
            "unknown_query",
            "defined query id",
            qid,
            "Define the referenced query inside `queries`",
        ));
        None
    }
}

fn check_query_field(
    path: &str,
    prop_name: &str,
    field: &str,
    cols: Option<&BTreeSet<String>>,
    has_source_query: bool,
    errors: &mut Vec<DiagnosticError>,
) {
    if field.trim().is_empty() {
        errors.push(DiagnosticError::sanitized(
            2,
            format!("{path}.{prop_name}"),
            "blank_field_ref",
            "non-empty field name",
            field,
            format!("Provide a valid column name for `{prop_name}`"),
        ));
        return;
    }
    if !has_source_query {
        errors.push(DiagnosticError::sanitized(
            2,
            format!("{path}.{prop_name}"),
            "missing_source_query",
            "source_query set to queries.<id>",
            prop_name,
            format!("Set `source_query` when binding `{prop_name}`"),
        ));
        return;
    }
    if let Some(col_set) = cols {
        if !col_set.contains(field) {
            errors.push(DiagnosticError::sanitized(
                2,
                format!("{path}.{prop_name}"),
                "unknown_field",
                "column exposed by source_query",
                field,
                format!("Select a field present on the `source_query` entity for `{prop_name}`"),
            ));
        }
    }
}
