use std::collections::{BTreeMap, BTreeSet, VecDeque};

use holm_ir::{
    ArtifactCanvasItem, ArtifactCheckItem, IntervalTrackEntry, LogStreamStaticEntry, NodeGraphEdge,
    NodeGraphNode,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_CODE_DIFF_MAX_LINES: u32 = 120;
pub const DEFAULT_LOG_STREAM_MAX_LINES: u32 = 200;
pub const DEFAULT_JSON_TREE_MAX_NODES: u32 = 200;
pub const DEFAULT_JSON_TREE_EXPAND_DEPTH: u32 = 2;
pub const MAX_DEV_RAW_BYTES: usize = 65_536;
pub const MAX_LCS_DIMENSION: usize = 400;
pub const MAX_JSON_TREE_DEPTH: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
    HunkHeader,
    FileHeader,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedDiffLine {
    pub kind: DiffLineKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_line: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedCodeDiff {
    pub lines: Vec<ResolvedDiffLine>,
    pub additions: u32,
    pub deletions: u32,
    pub total_lines: u32,
    pub truncated: bool,
    pub raw_diff: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
    Success,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedLogStreamEntry {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    pub level: LogLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedLogStream {
    pub entries: Vec<ResolvedLogStreamEntry>,
    pub info_count: u32,
    pub warn_count: u32,
    pub error_count: u32,
    pub success_count: u32,
    pub truncated: bool,
    pub raw_log: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JsonValueKind {
    Object,
    Array,
    String,
    Number,
    Bool,
    Null,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedJsonTreeNode {
    pub id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u32>,
    pub depth: u32,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub value_kind: JsonValueKind,
    pub value_text: String,
    pub child_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedJsonTree {
    pub nodes: Vec<ResolvedJsonTreeNode>,
    pub root_summary: String,
    pub raw_json: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parse_error: Option<String>,
    pub truncated: bool,
}

fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    input[..end].to_string()
}

/// Parses a unified diff (`---`/`+++`, `@@ -a,b +c,d @@`, `+`, `-`, context) into structured lines.
#[must_use]
pub fn parse_unified_diff(raw: &str, max_lines: u32) -> ResolvedCodeDiff {
    let raw_capped = truncate_utf8_bytes(raw, MAX_DEV_RAW_BYTES);
    let max_cap = max_lines.clamp(1, 400) as usize;

    let mut all_lines = Vec::new();
    let mut old_ln: u32 = 1;
    let mut new_ln: u32 = 1;
    let mut additions: u32 = 0;
    let mut deletions: u32 = 0;

    for line in raw_capped.lines() {
        if line.starts_with("diff --git ")
            || line.starts_with("index ")
            || line.starts_with("--- ")
            || line.starts_with("+++ ")
        {
            all_lines.push(ResolvedDiffLine {
                kind: DiffLineKind::FileHeader,
                old_line: None,
                new_line: None,
                text: line.to_string(),
            });
        } else if line.starts_with("@@ ") {
            if let Some((o, n)) = parse_hunk_starts(line) {
                old_ln = o;
                new_ln = n;
            }
            all_lines.push(ResolvedDiffLine {
                kind: DiffLineKind::HunkHeader,
                old_line: None,
                new_line: None,
                text: line.to_string(),
            });
        } else if let Some(rest) = line.strip_prefix('+') {
            additions = additions.saturating_add(1);
            all_lines.push(ResolvedDiffLine {
                kind: DiffLineKind::Added,
                old_line: None,
                new_line: Some(new_ln),
                text: rest.to_string(),
            });
            new_ln = new_ln.saturating_add(1);
        } else if let Some(rest) = line.strip_prefix('-') {
            deletions = deletions.saturating_add(1);
            all_lines.push(ResolvedDiffLine {
                kind: DiffLineKind::Removed,
                old_line: Some(old_ln),
                new_line: None,
                text: rest.to_string(),
            });
            old_ln = old_ln.saturating_add(1);
        } else {
            let text = line.strip_prefix(' ').unwrap_or(line);
            all_lines.push(ResolvedDiffLine {
                kind: DiffLineKind::Context,
                old_line: Some(old_ln),
                new_line: Some(new_ln),
                text: text.to_string(),
            });
            old_ln = old_ln.saturating_add(1);
            new_ln = new_ln.saturating_add(1);
        }
    }

    let total_lines = u32::try_from(all_lines.len()).unwrap_or(u32::MAX);
    let truncated = all_lines.len() > max_cap;
    if truncated {
        all_lines.truncate(max_cap);
    }

    ResolvedCodeDiff {
        lines: all_lines,
        additions,
        deletions,
        total_lines,
        truncated,
        raw_diff: raw_capped,
    }
}

fn parse_hunk_starts(line: &str) -> Option<(u32, u32)> {
    // Parse `@@ -old_start[,old_count] +new_start[,new_count] @@`
    let after_open = line.strip_prefix("@@ ")?;
    let header_body = after_open.split(" @@").next()?;
    let mut old_start = None;
    let mut new_start = None;
    for part in header_body.split_whitespace() {
        if let Some(rest) = part.strip_prefix('-') {
            let num = rest.split(',').next()?.parse::<u32>().ok()?;
            old_start = Some(num.max(1));
        } else if let Some(rest) = part.strip_prefix('+') {
            let num = rest.split(',').next()?.parse::<u32>().ok()?;
            new_start = Some(num.max(1));
        }
    }
    Some((old_start.unwrap_or(1), new_start.unwrap_or(1)))
}

/// Computes a deterministic unified diff from `before` and `after` texts.
/// Uses bounded O(N*M) LCS when both inputs are `<= 400` lines; falls back to
/// deterministic block diff above the bound.
#[must_use]
pub fn compute_text_diff(before: &str, after: &str, max_lines: u32) -> ResolvedCodeDiff {
    let before_lines: Vec<&str> = before.lines().collect();
    let after_lines: Vec<&str> = after.lines().collect();
    let max_cap = max_lines.clamp(1, 400) as usize;

    let mut all_lines = Vec::new();
    let mut raw_buf = String::new();
    let mut additions: u32 = 0;
    let mut deletions: u32 = 0;

    let header = format!("@@ -1,{} +1,{} @@", before_lines.len(), after_lines.len());
    if !before_lines.is_empty() || !after_lines.is_empty() {
        raw_buf.push_str(&header);
        raw_buf.push('\n');
        all_lines.push(ResolvedDiffLine {
            kind: DiffLineKind::HunkHeader,
            old_line: None,
            new_line: None,
            text: header,
        });
    }

    if before_lines.len() <= MAX_LCS_DIMENSION && after_lines.len() <= MAX_LCS_DIMENSION {
        let n = before_lines.len();
        let m = after_lines.len();
        let mut dp = vec![vec![0u32; m + 1]; n + 1];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                if before_lines[i] == after_lines[j] {
                    dp[i][j] = dp[i + 1][j + 1] + 1;
                } else {
                    dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
                }
            }
        }
        let mut i = 0;
        let mut j = 0;
        while i < n || j < m {
            if i < n && j < m && before_lines[i] == after_lines[j] {
                let text = before_lines[i];
                raw_buf.push(' ');
                raw_buf.push_str(text);
                raw_buf.push('\n');
                all_lines.push(ResolvedDiffLine {
                    kind: DiffLineKind::Context,
                    old_line: Some((i + 1) as u32),
                    new_line: Some((j + 1) as u32),
                    text: text.to_string(),
                });
                i += 1;
                j += 1;
            } else if i < n && (j == m || dp[i + 1][j] >= dp[i][j + 1]) {
                let text = before_lines[i];
                deletions = deletions.saturating_add(1);
                raw_buf.push('-');
                raw_buf.push_str(text);
                raw_buf.push('\n');
                all_lines.push(ResolvedDiffLine {
                    kind: DiffLineKind::Removed,
                    old_line: Some((i + 1) as u32),
                    new_line: None,
                    text: text.to_string(),
                });
                i += 1;
            } else {
                let text = after_lines[j];
                additions = additions.saturating_add(1);
                raw_buf.push('+');
                raw_buf.push_str(text);
                raw_buf.push('\n');
                all_lines.push(ResolvedDiffLine {
                    kind: DiffLineKind::Added,
                    old_line: None,
                    new_line: Some((j + 1) as u32),
                    text: text.to_string(),
                });
                j += 1;
            }
        }
    } else {
        // Deterministic block diff fallback when inputs exceed 400 lines.
        let mut prefix = 0;
        while prefix < before_lines.len()
            && prefix < after_lines.len()
            && before_lines[prefix] == after_lines[prefix]
        {
            prefix += 1;
        }
        let mut suffix = 0;
        while suffix + prefix < before_lines.len()
            && suffix + prefix < after_lines.len()
            && before_lines[before_lines.len() - 1 - suffix]
                == after_lines[after_lines.len() - 1 - suffix]
        {
            suffix += 1;
        }
        for (idx, line) in before_lines[..prefix].iter().enumerate() {
            raw_buf.push(' ');
            raw_buf.push_str(line);
            raw_buf.push('\n');
            all_lines.push(ResolvedDiffLine {
                kind: DiffLineKind::Context,
                old_line: Some((idx + 1) as u32),
                new_line: Some((idx + 1) as u32),
                text: (*line).to_string(),
            });
        }
        for (offset, line) in before_lines[prefix..before_lines.len() - suffix]
            .iter()
            .enumerate()
        {
            deletions = deletions.saturating_add(1);
            raw_buf.push('-');
            raw_buf.push_str(line);
            raw_buf.push('\n');
            all_lines.push(ResolvedDiffLine {
                kind: DiffLineKind::Removed,
                old_line: Some((prefix + offset + 1) as u32),
                new_line: None,
                text: (*line).to_string(),
            });
        }
        for (offset, line) in after_lines[prefix..after_lines.len() - suffix]
            .iter()
            .enumerate()
        {
            additions = additions.saturating_add(1);
            raw_buf.push('+');
            raw_buf.push_str(line);
            raw_buf.push('\n');
            all_lines.push(ResolvedDiffLine {
                kind: DiffLineKind::Added,
                old_line: None,
                new_line: Some((prefix + offset + 1) as u32),
                text: (*line).to_string(),
            });
        }
        let b_tail = before_lines.len() - suffix;
        let a_tail = after_lines.len() - suffix;
        for offset in 0..suffix {
            let line = before_lines[b_tail + offset];
            raw_buf.push(' ');
            raw_buf.push_str(line);
            raw_buf.push('\n');
            all_lines.push(ResolvedDiffLine {
                kind: DiffLineKind::Context,
                old_line: Some((b_tail + offset + 1) as u32),
                new_line: Some((a_tail + offset + 1) as u32),
                text: line.to_string(),
            });
        }
    }

    let total_lines = u32::try_from(all_lines.len()).unwrap_or(u32::MAX);
    let truncated = all_lines.len() > max_cap;
    if truncated {
        all_lines.truncate(max_cap);
    }

    ResolvedCodeDiff {
        lines: all_lines,
        additions,
        deletions,
        total_lines,
        truncated,
        raw_diff: truncate_utf8_bytes(&raw_buf, MAX_DEV_RAW_BYTES),
    }
}

#[must_use]
pub fn parse_log_level(raw: Option<&str>) -> LogLevel {
    let Some(s) = raw else {
        return LogLevel::Info;
    };
    match s.trim().to_ascii_lowercase().as_str() {
        "debug" | "dbg" | "trace" => LogLevel::Debug,
        "warn" | "warning" => LogLevel::Warn,
        "error" | "err" | "fatal" | "critical" | "fail" | "failed" => LogLevel::Error,
        "ok" | "pass" | "passed" | "success" | "done" => LogLevel::Success,
        _ => LogLevel::Info,
    }
}

/// Parses structured static log entries into a bounded [`ResolvedLogStream`].
#[must_use]
pub fn resolve_static_log_entries(
    entries: &[LogStreamStaticEntry],
    max_lines: u32,
) -> ResolvedLogStream {
    let cap = max_lines.clamp(1, 500) as usize;
    let truncated = entries.len() > cap;
    let mut resolved = Vec::with_capacity(entries.len().min(cap));
    let mut raw_buf = String::new();
    let mut info_count = 0u32;
    let mut warn_count = 0u32;
    let mut error_count = 0u32;
    let mut success_count = 0u32;

    for (idx, e) in entries.iter().take(cap).enumerate() {
        let level = parse_log_level(e.level.as_deref());
        match level {
            LogLevel::Info | LogLevel::Debug => info_count = info_count.saturating_add(1),
            LogLevel::Warn => warn_count = warn_count.saturating_add(1),
            LogLevel::Error => error_count = error_count.saturating_add(1),
            LogLevel::Success => success_count = success_count.saturating_add(1),
        }
        if let Some(ts) = e.timestamp.as_deref() {
            raw_buf.push_str(ts);
            raw_buf.push(' ');
        }
        raw_buf.push('[');
        raw_buf.push_str(level_tag(level));
        raw_buf.push_str("] ");
        raw_buf.push_str(&e.message);
        raw_buf.push('\n');

        resolved.push(ResolvedLogStreamEntry {
            id: format!("log_{}", idx + 1),
            timestamp: e.timestamp.clone(),
            level,
            group: e.group.clone(),
            message: e.message.clone(),
            detail: e.detail.clone(),
        });
    }

    ResolvedLogStream {
        entries: resolved,
        info_count,
        warn_count,
        error_count,
        success_count,
        truncated,
        raw_log: truncate_utf8_bytes(&raw_buf, MAX_DEV_RAW_BYTES),
    }
}

fn level_tag(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Debug => "DEBUG",
        LogLevel::Info => "INFO",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERROR",
        LogLevel::Success => "OK",
    }
}

/// Parses raw multi-line log output, detecting timestamps, `[DEBUG]`/`[INFO]`/`[WARN]`/`[ERROR]`/
/// `[OK]`/`PASS`, and GitHub-style `::group::<name>` / `::endgroup::` directives.
#[must_use]
pub fn parse_raw_log_stream(raw: &str, max_lines: u32) -> ResolvedLogStream {
    let raw_capped = truncate_utf8_bytes(raw, MAX_DEV_RAW_BYTES);
    let cap = max_lines.clamp(1, 500) as usize;
    let mut entries = Vec::new();
    let mut current_group: Option<String> = None;
    let mut truncated = false;
    let mut info_count = 0u32;
    let mut warn_count = 0u32;
    let mut error_count = 0u32;
    let mut success_count = 0u32;

    for raw_line in raw_capped.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(group_name) = trimmed.strip_prefix("::group::") {
            let g = group_name.trim();
            current_group = if g.is_empty() {
                None
            } else {
                Some(g.to_string())
            };
            continue;
        }
        if trimmed == "::endgroup::" {
            current_group = None;
            continue;
        }
        if entries.len() >= cap {
            truncated = true;
            break;
        }

        let (ts, rest_after_ts) = split_leading_timestamp(trimmed);
        let (level, msg) = split_level_and_message(rest_after_ts);
        match level {
            LogLevel::Info | LogLevel::Debug => info_count = info_count.saturating_add(1),
            LogLevel::Warn => warn_count = warn_count.saturating_add(1),
            LogLevel::Error => error_count = error_count.saturating_add(1),
            LogLevel::Success => success_count = success_count.saturating_add(1),
        }

        let idx = entries.len() + 1;
        entries.push(ResolvedLogStreamEntry {
            id: format!("log_{idx}"),
            timestamp: ts,
            level,
            group: current_group.clone(),
            message: msg.to_string(),
            detail: None,
        });
    }

    ResolvedLogStream {
        entries,
        info_count,
        warn_count,
        error_count,
        success_count,
        truncated,
        raw_log: raw_capped,
    }
}

fn split_leading_timestamp(line: &str) -> (Option<String>, &str) {
    let mut parts = line.splitn(2, char::is_whitespace);
    let Some(first) = parts.next() else {
        return (None, line);
    };
    let rest = parts.next().map(str::trim_start).unwrap_or("");
    let looks_like_time = (first.len() >= 5 && first.len() <= 32)
        && first.as_bytes()[0].is_ascii_digit()
        && first.contains(':')
        && first
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b':' | b'-' | b'T' | b'Z' | b'.' | b'+'));
    if looks_like_time && !rest.is_empty() {
        (Some(first.to_string()), rest)
    } else {
        (None, line)
    }
}

fn split_level_and_message(s: &str) -> (LogLevel, &str) {
    let tokens: &[(&str, LogLevel)] = &[
        ("[DEBUG]", LogLevel::Debug),
        ("[INFO]", LogLevel::Info),
        ("[WARN]", LogLevel::Warn),
        ("[WARNING]", LogLevel::Warn),
        ("[ERROR]", LogLevel::Error),
        ("[ERR]", LogLevel::Error),
        ("[OK]", LogLevel::Success),
        ("[PASS]", LogLevel::Success),
        ("DEBUG:", LogLevel::Debug),
        ("INFO:", LogLevel::Info),
        ("WARN:", LogLevel::Warn),
        ("WARNING:", LogLevel::Warn),
        ("ERROR:", LogLevel::Error),
        ("PASS ", LogLevel::Success),
        ("FAIL ", LogLevel::Error),
    ];
    let upper = s.to_ascii_uppercase();
    for (prefix, lvl) in tokens {
        if upper.starts_with(prefix) {
            let rest = s[prefix.len()..].trim_start();
            return (*lvl, if rest.is_empty() { s } else { rest });
        }
    }
    if upper.contains("ERROR") || upper.contains("FAILED") || upper.contains("PANIC") {
        (LogLevel::Error, s)
    } else if upper.contains("WARN") {
        (LogLevel::Warn, s)
    } else if upper.contains("PASS") || upper.starts_with("✓") || upper.starts_with("OK ") {
        (LogLevel::Success, s)
    } else {
        (LogLevel::Info, s)
    }
}

/// Parses and deterministically flattens JSON text into a sorted [`ResolvedJsonTree`].
/// Never panics on invalid JSON; sets `parse_error` instead.
#[must_use]
pub fn parse_json_tree(raw: &str, max_nodes: u32) -> ResolvedJsonTree {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ResolvedJsonTree {
            nodes: Vec::new(),
            root_summary: String::new(),
            raw_json: String::new(),
            parse_error: None,
            truncated: false,
        };
    }

    let parsed: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(err) => {
            return ResolvedJsonTree {
                nodes: Vec::new(),
                root_summary: "Invalid JSON".to_string(),
                raw_json: truncate_utf8_bytes(trimmed, MAX_DEV_RAW_BYTES),
                parse_error: Some(err.to_string()),
                truncated: false,
            };
        }
    };

    flatten_json_value(&parsed, max_nodes)
}

/// Flattens an already-parsed [`serde_json::Value`] in deterministic sorted-key order.
#[must_use]
pub fn flatten_json_value(value: &Value, max_nodes: u32) -> ResolvedJsonTree {
    let cap = max_nodes.clamp(1, 500) as usize;
    let mut nodes = Vec::new();
    let mut truncated = false;

    flatten_recursive(
        value,
        None,
        0,
        "$".to_string(),
        None,
        cap,
        &mut nodes,
        &mut truncated,
    );

    let root_summary = match value {
        Value::Object(map) => format!("Object ({} keys)", map.len()),
        Value::Array(arr) => format!("Array ({} items)", arr.len()),
        Value::String(s) => format!("String ({} chars)", s.chars().count()),
        Value::Number(n) => format!("Number ({n})"),
        Value::Bool(b) => format!("Bool ({b})"),
        Value::Null => "Null".to_string(),
    };

    let pretty = serde_json::to_string_pretty(value).unwrap_or_default();
    let raw_json = truncate_utf8_bytes(&pretty, MAX_DEV_RAW_BYTES);

    ResolvedJsonTree {
        nodes,
        root_summary,
        raw_json,
        parse_error: None,
        truncated,
    }
}

#[allow(clippy::too_many_arguments)]
fn flatten_recursive(
    value: &Value,
    parent_id: Option<u32>,
    depth: u32,
    path: String,
    key: Option<String>,
    cap: usize,
    out: &mut Vec<ResolvedJsonTreeNode>,
    truncated: &mut bool,
) {
    if out.len() >= cap {
        *truncated = true;
        return;
    }

    let id = (out.len() + 1) as u32;
    let (value_kind, value_text, child_count) = match value {
        Value::Object(map) => (
            JsonValueKind::Object,
            format!("{{{}}}", map.len()),
            u32::try_from(map.len()).unwrap_or(u32::MAX),
        ),
        Value::Array(arr) => (
            JsonValueKind::Array,
            format!("[{}]", arr.len()),
            u32::try_from(arr.len()).unwrap_or(u32::MAX),
        ),
        Value::String(s) => (JsonValueKind::String, truncate_utf8_bytes(s, 512), 0),
        Value::Number(n) => (JsonValueKind::Number, n.to_string(), 0),
        Value::Bool(b) => (JsonValueKind::Bool, b.to_string(), 0),
        Value::Null => (JsonValueKind::Null, "null".to_string(), 0),
    };

    out.push(ResolvedJsonTreeNode {
        id,
        parent_id,
        depth,
        path: path.clone(),
        key,
        value_kind,
        value_text,
        child_count,
    });

    if depth >= MAX_JSON_TREE_DEPTH {
        if child_count > 0 {
            *truncated = true;
        }
        return;
    }

    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            for (k, v) in sorted {
                let child_path = format!("{path}.{k}");
                flatten_recursive(
                    v,
                    Some(id),
                    depth + 1,
                    child_path,
                    Some(k.clone()),
                    cap,
                    out,
                    truncated,
                );
                if *truncated {
                    break;
                }
            }
        }
        Value::Array(arr) => {
            for (idx, v) in arr.iter().enumerate() {
                let child_path = format!("{path}[{idx}]");
                flatten_recursive(
                    v,
                    Some(id),
                    depth + 1,
                    child_path,
                    Some(format!("[{idx}]")),
                    cap,
                    out,
                    truncated,
                );
                if *truncated {
                    break;
                }
            }
        }
        _ => {}
    }
}

// --- IR v1.2 universal command primitives ---

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedArtifactCanvasItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_image_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_attachment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_local_image_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

impl From<&ArtifactCanvasItem> for ResolvedArtifactCanvasItem {
    fn from(v: &ArtifactCanvasItem) -> Self {
        Self {
            id: v.id.clone(),
            label: v.label.clone(),
            attachment_id: v.attachment_id.clone(),
            local_image_path: v.local_image_path.clone(),
            before_attachment_id: v.before_attachment_id.clone(),
            before_local_image_path: v.before_local_image_path.clone(),
            before_label: v.before_label.clone(),
            after_label: v.after_label.clone(),
            caption: v.caption.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedArtifactCheckItem {
    pub id: String,
    pub label: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl From<&ArtifactCheckItem> for ResolvedArtifactCheckItem {
    fn from(v: &ArtifactCheckItem) -> Self {
        Self {
            id: v.id.clone(),
            label: v.label.clone(),
            status: v.status.trim().to_ascii_lowercase(),
            detail: v.detail.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedNodeGraphNode {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub badges: Vec<String>,
    pub layer: u32,
    pub order_in_layer: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedNodeGraphEdge {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub style: String,
}

/// Deterministic Kahn topological layering for [`NodeGraph`] with graceful cycle fallback.
#[must_use]
pub fn resolve_node_graph(
    nodes: &[NodeGraphNode],
    edges: &[NodeGraphEdge],
) -> (Vec<ResolvedNodeGraphNode>, Vec<ResolvedNodeGraphEdge>, u32) {
    let id_to_idx: BTreeMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let n = nodes.len();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut in_deg: Vec<usize> = vec![0; n];
    let mut resolved_edges = Vec::with_capacity(edges.len());

    for e in edges {
        let style = e
            .style
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| s == "solid" || s == "dashed")
            .unwrap_or_else(|| "solid".to_string());
        if let (Some(&u), Some(&v)) = (id_to_idx.get(e.from.as_str()), id_to_idx.get(e.to.as_str()))
        {
            if u != v {
                adj[u].push(v);
                in_deg[v] += 1;
            }
            resolved_edges.push(ResolvedNodeGraphEdge {
                from: e.from.clone(),
                to: e.to.clone(),
                label: e.label.clone(),
                style,
            });
        }
    }

    let mut layer: Vec<Option<u32>> = vec![None; n];
    let mut queue: VecDeque<usize> = VecDeque::new();
    for (idx, deg) in in_deg.iter().enumerate() {
        if *deg == 0 {
            layer[idx] = Some(0);
            queue.push_back(idx);
        }
    }

    while let Some(u) = queue.pop_front() {
        let u_layer = layer[u].unwrap_or(0);
        for &v in &adj[u] {
            let next_layer = u_layer.saturating_add(1);
            layer[v] = Some(layer[v].map_or(next_layer, |cur| cur.max(next_layer)));
            in_deg[v] = in_deg[v].saturating_sub(1);
            if in_deg[v] == 0 {
                queue.push_back(v);
            }
        }
    }

    // Graceful cycle fallback: place any unvisited nodes deterministically in input order.
    let mut max_assigned = layer.iter().flatten().copied().max().unwrap_or(0);
    let any_placed = layer.iter().any(Option::is_some);
    let mut has_unplaced = false;
    for l in &mut layer {
        if l.is_none() {
            let target = if has_unplaced {
                max_assigned
            } else if max_assigned == 0 && nodes.len() > 1 && any_placed {
                max_assigned = 1;
                1
            } else if any_placed {
                max_assigned = max_assigned.saturating_add(1);
                max_assigned
            } else {
                0
            };
            *l = Some(target);
            has_unplaced = true;
        }
    }

    let mut layer_counts: BTreeMap<u32, u32> = BTreeMap::new();
    let mut resolved_nodes = Vec::with_capacity(n);
    let mut layer_count = 0u32;

    for (idx, node) in nodes.iter().enumerate() {
        let l = layer[idx].unwrap_or(0);
        let order = *layer_counts.entry(l).or_insert(0);
        layer_counts.insert(l, order.saturating_add(1));
        layer_count = layer_count.max(l.saturating_add(1));
        let status = node
            .status
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| matches!(s.as_str(), "healthy" | "active" | "warn" | "error" | "idle"))
            .unwrap_or_else(|| "idle".to_string());
        resolved_nodes.push(ResolvedNodeGraphNode {
            id: node.id.clone(),
            label: node.label.clone(),
            subtitle: node.subtitle.clone(),
            group: node.group.clone(),
            status,
            detail: node.detail.clone(),
            badges: node.badges.iter().take(4).cloned().collect(),
            layer: l,
            order_in_layer: order,
        });
    }

    (resolved_nodes, resolved_edges, layer_count.max(1))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedIntervalEntry {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<String>,
    pub label: String,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric_badge: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub depth: u32,
    pub has_children: bool,
}

/// Resolves [`IntervalTrack`] hierarchy depth, child flags, and auto `total_ms`.
#[must_use]
pub fn resolve_interval_track(
    entries: &[IntervalTrackEntry],
    explicit_total_ms: Option<u64>,
) -> (Vec<ResolvedIntervalEntry>, u64) {
    let parent_map: BTreeMap<&str, Option<&str>> = entries
        .iter()
        .map(|e| (e.id.as_str(), e.parent_id.as_deref()))
        .collect();
    let parents_with_children: BTreeSet<&str> = entries
        .iter()
        .filter_map(|e| e.parent_id.as_deref())
        .collect();

    let mut max_end = 0u64;
    let mut resolved = Vec::with_capacity(entries.len());

    for e in entries {
        max_end = max_end.max(e.start_ms.saturating_add(e.duration_ms));
        let mut depth = 0u32;
        let mut cur = e.parent_id.as_deref();
        let mut steps = 0usize;
        while let Some(pid) = cur {
            if steps >= 12 || pid == e.id.as_str() {
                break;
            }
            depth = depth.saturating_add(1);
            cur = parent_map.get(pid).copied().flatten();
            steps += 1;
        }
        let status = e
            .status
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| matches!(s.as_str(), "ok" | "warn" | "error" | "running"))
            .unwrap_or_else(|| "ok".to_string());
        resolved.push(ResolvedIntervalEntry {
            id: e.id.clone(),
            parent_id: e.parent_id.clone(),
            lane: e.lane.clone(),
            label: e.label.clone(),
            start_ms: e.start_ms,
            duration_ms: e.duration_ms,
            status,
            metric_badge: e.metric_badge.clone(),
            detail: e.detail.clone(),
            depth,
            has_children: parents_with_children.contains(e.id.as_str()),
        });
    }

    let total_ms = explicit_total_ms
        .filter(|&v| v > 0)
        .unwrap_or(max_end)
        .max(max_end)
        .max(1);
    (resolved, total_ms)
}
