use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{IslandIr, ViewNodeKind, CODE_DIFF_LANGUAGES};

use crate::diagnostic::DiagnosticError;

pub const MAX_CODE_DIFF_LINES: u32 = 400;
pub const MAX_LOG_STREAM_LINES: u32 = 500;
pub const MAX_LOG_STREAM_STATIC_ENTRIES: usize = 200;
pub const MAX_JSON_TREE_NODES: u32 = 500;
pub const MAX_JSON_TREE_EXPAND_DEPTH: u32 = 6;
pub const MAX_DEV_STATIC_PAYLOAD_BYTES: usize = 65_536;

/// Gate 1 static validation for the 3 IR v1.1 developer primitives
/// (`code_diff`, `log_stream`, `json_tree`).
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
