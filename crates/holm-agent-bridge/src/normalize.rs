//! Deterministic normalize / minimal-repair layer for raw LLM output (design §1.4).
//!
//! The layer is pure, synchronous and idempotent. It never reads user `records` (its inputs are the
//! raw model text plus an optional base [`IslandIr`], which by construction carries no records) and
//! its audit trail ([`AppliedRepair`]) only contains rule codes, structural paths and type labels,
//! never any value.
//!
//! Pipeline (all steps are followed by the unchanged Gates 1..=4, which remain the sole judge):
//!
//! 1. **L0 normalize (lossless)**: fence / prose stripping, lenient JSON (comments, trailing commas,
//!    smart / single quotes), envelope unwrapping, `camelCase` key folding, enum canonicalization,
//!    primitive aliasing, scalar type coercion, expression wrapper canonicalization.
//! 2. **L1 minimal safe repair**: only where the intent is unique and the change minimal and
//!    reversible (icon aliases, default node ids, duplicate option removal, segmented default clamp, ...).
//!
//! Red lines (§1.4.3) that are never repaired here: privacy, destructive intents (forbidden patch
//! fields, emptied containers, removed entities), unknown entities / state keys / queries / fields,
//! Gate 3 data failures and business-meaning edits (thresholds, copy, expression logic).

use std::collections::{BTreeMap, BTreeSet};

use holm_ir::ir::SegmentedOption;
use holm_ir::{ActionStep, FieldType, HolmValue, IslandIr, ViewNode, ViewNodeKind};
use holm_validator::{is_whitelisted_icon, DiagnosticError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Hard cap on the number of repairs recorded (and applied) in one normalize round.
pub const MAX_REPAIRS_PER_ROUND: usize = 128;

/// Maximum Unicode scalar values preserved for a 1-line `degradation_note`.
pub const MAX_DEGRADATION_NOTE_CHARS: usize = 160;

/// Maximum Unicode scalar values preserved for `unsupported.reason`.
pub const MAX_UNSUPPORTED_REASON_CHARS: usize = 240;

/// Maximum Unicode scalar values preserved for each `unsupported.alternatives[*].label`.
pub const MAX_UNSUPPORTED_ALT_LABEL_CHARS: usize = 48;

/// Maximum Unicode scalar values preserved for each `unsupported.alternatives[*].prompt`.
pub const MAX_UNSUPPORTED_ALT_PROMPT_CHARS: usize = 240;

/// Maximum number of alternative suggestions preserved in `kind: "unsupported"`.
pub const MAX_UNSUPPORTED_ALTERNATIVES: usize = 3;

const DEFAULT_UNSUPPORTED_REASON: &str =
    "当前版本暂不支持这项需要外部能力或系统权限的操作，可改用本地记录与统计方式实现。";

/// Auditable record of one deterministic repair. Contains **no values**, only codes, structural
/// paths and type labels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedRepair {
    /// Stable rule code such as `strip_code_fence` or `normalize_key_case`.
    pub code: String,
    /// Structural path such as `ops[0].node.chart_type` (indices, never record values).
    pub path: String,
    /// Label of the shape before the repair (e.g. `string`, `camel_case_key`).
    pub from_kind: String,
    /// Label of the shape after the repair (e.g. `number`, `snake_case_key`).
    pub to_kind: String,
}

/// Structural metadata available to the normalizer. Carries the base IR only (never records).
#[derive(Debug, Clone, Copy, Default)]
pub struct NormalizeContext<'a> {
    pub base_ir: Option<&'a IslandIr>,
}

impl<'a> NormalizeContext<'a> {
    #[must_use]
    pub const fn new(base_ir: Option<&'a IslandIr>) -> Self {
        Self { base_ir }
    }
}

/// Result of [`normalize_output`] / [`normalize_value`].
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedOutput {
    pub value: Value,
    pub repairs: Vec<AppliedRepair>,
}

/// Collects [`AppliedRepair`] records and enforces the per-round cap.
#[derive(Debug)]
pub(crate) struct RepairLog {
    repairs: Vec<AppliedRepair>,
    limit: usize,
}

impl Default for RepairLog {
    fn default() -> Self {
        Self::new()
    }
}

impl RepairLog {
    pub(crate) fn new() -> Self {
        Self::with_limit(MAX_REPAIRS_PER_ROUND)
    }

    pub(crate) fn with_limit(limit: usize) -> Self {
        Self {
            repairs: Vec::new(),
            limit,
        }
    }

    /// Records a repair if the cap allows it. Callers must only mutate when this returns `true`.
    pub(crate) fn apply(&mut self, code: &str, path: &str, from: &str, to: &str) -> bool {
        if self.repairs.len() >= self.limit {
            return false;
        }
        self.repairs.push(AppliedRepair {
            code: code.to_string(),
            path: path.to_string(),
            from_kind: from.to_string(),
            to_kind: to.to_string(),
        });
        true
    }

    pub(crate) fn into_repairs(self) -> Vec<AppliedRepair> {
        self.repairs
    }
}

fn join_key(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

fn join_idx(path: &str, idx: usize) -> String {
    format!("{path}[{idx}]")
}

// ---------------------------------------------------------------------------------------------
// Text level (L0): fences, prose, lenient JSON
// ---------------------------------------------------------------------------------------------

/// Parses raw model text into a JSON [`Value`] and applies every L0 / L1 JSON-level rule.
///
/// Returns a sanitized [`DiagnosticError`] (`llm_output_parse_error`) when no JSON value can be
/// recovered even with the lenient parser.
pub fn normalize_output(
    raw: &str,
    ctx: &NormalizeContext<'_>,
) -> Result<NormalizedOutput, Box<DiagnosticError>> {
    let mut log = RepairLog::new();
    let mut value = extract_json_value(raw, &mut log)?;
    normalize_json_inner(&mut value, ctx, &mut log);
    Ok(NormalizedOutput {
        value,
        repairs: log.into_repairs(),
    })
}

/// Applies the JSON-level rules to an already parsed [`Value`]. Idempotent.
#[must_use]
pub fn normalize_value(mut value: Value, ctx: &NormalizeContext<'_>) -> NormalizedOutput {
    let mut log = RepairLog::new();
    normalize_json_inner(&mut value, ctx, &mut log);
    NormalizedOutput {
        value,
        repairs: log.into_repairs(),
    }
}

/// Deterministically repairs harmless structural variants in LLM-produced JSON into the exact
/// `ShapeOutput` serde schema. Backwards compatible wrapper around [`normalize_value`].
#[must_use]
pub fn auto_repair_shape_json(value: Value) -> Value {
    normalize_value(value, &NormalizeContext::default()).value
}

/// Builds the controlled `llm_output_parse_error` diagnostic. Keeps `hint` compact and
/// single-line so it fits inside [`DiagnosticError::sanitized`]'s 240-char limit and UI banners;
/// the self-heal prompt separately renders a fenced monospace caret snippet via
/// [`extract_syntax_error_context`].
pub(crate) fn json_syntax_diagnostic(err_msg: &str) -> Box<DiagnosticError> {
    Box::new(DiagnosticError::sanitized(
        1,
        "shape_output",
        "llm_output_parse_error",
        "valid ShapeOutput JSON (`kind`: \"patch\", \"create_island\", or \"unsupported\")",
        "invalid_json_syntax",
        format!(
            "Return a single valid JSON object (no trailing commas or unescaped quotes); wrap in ```json if needed. Syntax: {err_msg}"
        ),
    ))
}

/// Item109 P1-1 rework: bound a strict-IR/`PatchBundle` `serde_json::Error`
/// before it reaches a model-facing tool message.
///
/// Raw `serde` messages enumerate every internally tagged variant
/// (`unknown variant `screen`, expected one of `page`, `section`, ...`),
/// leaking the full internal schema and flooding the model context. Collapse
/// the enumeration to a stable guide pointer and append a short recovery hint
/// for the fields models omit most often. Output is deterministic and capped;
/// it never includes source text or user data.
pub(crate) fn bounded_ir_parse_error(e: &serde_json::Error) -> String {
    const MAX_CHARS: usize = 600;
    let raw = e.to_string();
    let (message, location) = match raw.rsplit_once(" at line ") {
        Some((msg, loc)) => (msg, format!(" at line {loc}")),
        None => (raw.as_str(), String::new()),
    };

    // Drop the full expected-variant enumeration ("..., expected one of `a`,
    // `b`, ...") in either comma or bare form.
    let head = match message.find(", expected one of ") {
        Some(idx) => &message[..idx],
        None => match message.find(" expected one of ") {
            Some(idx) => &message[..idx],
            None => message,
        },
    };

    let hint = parse_error_recovery_hint(head);
    let mut out = format!("IR shape mismatch{location}: {head}.{hint}");
    if out.chars().count() > MAX_CHARS {
        let truncated: String = out.chars().take(MAX_CHARS).collect();
        out = format!("{truncated}…");
    }
    out
}

fn parse_error_recovery_hint(head: &str) -> String {
    if head.contains("missing field `mode`") {
        return " Add \"mode\": \"create\" (or \"edit\"); a create form also needs \"submit_action\" naming an action whose steps insert the entity.".to_string();
    }
    if head.contains("missing field `submit_action`") {
        return " Set \"submit_action\" to an id in \"actions\" whose steps include an insert_record program using form.<field> refs.".to_string();
    }
    if head.contains("missing field `steps`") {
        return " Action definitions need \"steps\": [{\"op\": \"insert_record\", ...}] or another canonical op.".to_string();
    }
    if head.contains("missing field `op`") {
        return " Every action step needs \"op\", e.g. \"insert_record\", \"update_record\", \"delete_record\", \"navigate\".".to_string();
    }
    if head.contains("missing field `type`") {
        return " Every view node needs its \"type\" tag and every action step its \"op\" tag."
            .to_string();
    }
    if head.contains("unknown variant") {
        return " Use a canonical snake_case tag value from the create_island guide; recognized aliases are auto-repaired.".to_string();
    }
    if head.contains("invalid type") {
        return " Correct the value's JSON type to match the canonical shape (string / object / array).".to_string();
    }
    if head.contains("missing field") {
        return " Add the named required field per the create_island IR guide and retry."
            .to_string();
    }
    String::new()
}

/// Parses `at line L column C` from a `Gate 1` `invalid_json_syntax` diagnostic hint and builds a
/// redacted monospace snippet with a `^` pointer beneath the failing character. Prefers the
/// `lenient_extract` text when present because Stage 1 `serde_json` errors are reported against
/// that transformed text.
pub(crate) fn extract_syntax_error_context(
    raw: &str,
    hint: &str,
) -> Option<(usize, usize, String)> {
    let (line, col) = parse_line_col_from_hint(hint)?;
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    let fenced = strip_markdown_json_fence(trimmed);
    let snippet = lenient_extract(&fenced)
        .and_then(|l| build_syntax_caret_snippet(&l.text, line, col))
        .or_else(|| build_syntax_caret_snippet(&fenced, line, col))?;
    Some((line, col, snippet))
}

fn parse_line_col_from_hint(hint: &str) -> Option<(usize, usize)> {
    let after_line = hint.split("at line ").nth(1)?;
    let mut parts = after_line.split_whitespace();
    let line: usize = parts.next()?.parse().ok()?;
    if parts.next()? != "column" {
        return None;
    }
    let col_str = parts
        .next()?
        .trim_end_matches(|c: char| !c.is_ascii_digit());
    let col: usize = col_str.parse().ok()?;
    (line > 0 && col > 0).then_some((line, col))
}

/// Formats a compact single-line window around `(line, col)` (1-based; `serde_json::Error::column()`
/// reports a 1-based UTF-8 byte offset within the line) with a `^` pointer beneath the failing
/// character. Redacts emails, 6+ digit runs, and common secret/credential prefixes while keeping
/// the caret aligned with the redacted text.
fn build_syntax_caret_snippet(src: &str, line: usize, col: usize) -> Option<String> {
    if line == 0 || col == 0 {
        return None;
    }
    let target_line = src.lines().nth(line - 1)?;
    if target_line.is_empty() {
        return None;
    }
    let mut err_byte = col.saturating_sub(1).min(target_line.len());
    while err_byte > 0 && !target_line.is_char_boundary(err_byte) {
        err_byte -= 1;
    }
    let err_char_idx = target_line[..err_byte].chars().count();
    let chars: Vec<char> = target_line.chars().collect();
    const RADIUS: usize = 60;
    let start = err_char_idx.saturating_sub(RADIUS);
    let end = (err_char_idx + RADIUS).min(chars.len());
    let prefix = if start > 0 { "…" } else { "" };
    let suffix = if end < chars.len() { "…" } else { "" };
    let raw_window: String = chars[start..end].iter().collect();
    let (redacted, mapped_caret) =
        redact_snippet_tokens_with_caret(&raw_window, Some(err_char_idx.saturating_sub(start)));
    let caret_offset = prefix.chars().count() + mapped_caret;
    let caret_pad: String =
        " ".repeat(caret_offset.min(prefix.chars().count() + redacted.chars().count()));
    Some(format!("{prefix}{redacted}{suffix}\n{caret_pad}^"))
}

const SECRET_PREFIXES: &[(&str, usize)] = &[
    ("github_pat_", 15),
    ("sk_live_", 12),
    ("sk_test_", 12),
    ("pk_live_", 12),
    ("rk_live_", 12),
    ("glpat-", 10),
    ("ghp_", 8),
    ("gho_", 8),
    ("ghu_", 8),
    ("ghs_", 8),
    ("ghr_", 8),
    ("AIza", 8),
    ("AKIA", 8),
    ("ASIA", 8),
    ("xox", 8),
    ("sk-", 8),
];

/// Redacts obvious secret/PII-shaped tokens (emails, `Bearer ` credentials, common API/token
/// prefixes such as `sk-`/`ghp_`/`github_pat_`/`AIza`/`AKIA`/`xox`, and 6+ consecutive digits)
/// without disturbing JSON punctuation or structural keys.
pub fn redact_snippet_tokens(window: &str) -> String {
    redact_snippet_tokens_with_caret(window, None).0
}

fn redact_snippet_tokens_with_caret(window: &str, caret_idx: Option<usize>) -> (String, usize) {
    let mut out = String::with_capacity(window.len());
    let chars: Vec<char> = window.chars().collect();
    let mut out_chars = 0usize;
    let mut mapped_caret: Option<usize> = None;
    let mut i = 0;

    let push_literal = |out: &mut String,
                        out_chars: &mut usize,
                        mapped_caret: &mut Option<usize>,
                        start: usize,
                        end: usize| {
        for (offset, ch) in chars[start..end].iter().enumerate() {
            if mapped_caret.is_none() && caret_idx == Some(start + offset) {
                *mapped_caret = Some(*out_chars);
            }
            out.push(*ch);
            *out_chars += 1;
        }
    };

    let push_replacement = |out: &mut String,
                            out_chars: &mut usize,
                            mapped_caret: &mut Option<usize>,
                            start: usize,
                            end: usize,
                            rep: &str| {
        if let Some(target) = caret_idx {
            if mapped_caret.is_none() && target >= start && target < end {
                *mapped_caret = Some(*out_chars);
            }
        }
        out.push_str(rep);
        *out_chars += rep.chars().count();
    };

    while i < chars.len() {
        if let Some((prefix_end, tok_end)) = match_bearer_token(&chars, i) {
            push_literal(&mut out, &mut out_chars, &mut mapped_caret, i, prefix_end);
            push_replacement(
                &mut out,
                &mut out_chars,
                &mut mapped_caret,
                prefix_end,
                tok_end,
                "<redacted>",
            );
            i = tok_end;
            continue;
        }
        if let Some(tok_end) = match_secret_prefix(&chars, i) {
            push_replacement(
                &mut out,
                &mut out_chars,
                &mut mapped_caret,
                i,
                tok_end,
                "<redacted>",
            );
            i = tok_end;
            continue;
        }
        if let Some(email_end) = match_email_token(&chars, i) {
            push_replacement(
                &mut out,
                &mut out_chars,
                &mut mapped_caret,
                i,
                email_end,
                "<email>",
            );
            i = email_end;
            continue;
        }
        if chars[i].is_ascii_digit() {
            let mut j = i;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j - i >= 6 {
                push_replacement(&mut out, &mut out_chars, &mut mapped_caret, i, j, "<num>");
            } else {
                push_literal(&mut out, &mut out_chars, &mut mapped_caret, i, j);
            }
            i = j;
            continue;
        }
        push_literal(&mut out, &mut out_chars, &mut mapped_caret, i, i + 1);
        i += 1;
    }

    (out, mapped_caret.unwrap_or(out_chars))
}

fn is_word_boundary(chars: &[char], idx: usize) -> bool {
    idx == 0 || !(chars[idx - 1].is_ascii_alphanumeric() || chars[idx - 1] == '_')
}

fn match_bearer_token(chars: &[char], start: usize) -> Option<(usize, usize)> {
    if !is_word_boundary(chars, start) {
        return None;
    }
    const WORD: &[u8] = b"bearer";
    if start + WORD.len() >= chars.len() {
        return None;
    }
    for (k, b) in WORD.iter().enumerate() {
        if !chars[start + k].is_ascii() || chars[start + k].to_ascii_lowercase() as u8 != *b {
            return None;
        }
    }
    let mut prefix_end = start + WORD.len();
    while prefix_end < chars.len() && matches!(chars[prefix_end], ' ' | '\t') {
        prefix_end += 1;
    }
    if prefix_end == start + WORD.len() {
        return None;
    }
    let mut tok_end = prefix_end;
    while tok_end < chars.len() && is_bearer_token_char(chars[tok_end]) {
        tok_end += 1;
    }
    (tok_end > prefix_end).then_some((prefix_end, tok_end))
}

fn is_bearer_token_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '~' | '+' | '/' | '=' | '-')
}

fn match_secret_prefix(chars: &[char], start: usize) -> Option<usize> {
    if !is_word_boundary(chars, start) {
        return None;
    }
    for &(prefix, min_total_len) in SECRET_PREFIXES {
        let mut p_idx = 0usize;
        let mut matched = true;
        for pch in prefix.chars() {
            if chars.get(start + p_idx) != Some(&pch) {
                matched = false;
                break;
            }
            p_idx += 1;
        }
        if !matched {
            continue;
        }
        let mut j = start + p_idx;
        while j < chars.len()
            && (chars[j].is_ascii_alphanumeric() || chars[j] == '_' || chars[j] == '-')
        {
            j += 1;
        }
        if j - start >= min_total_len {
            return Some(j);
        }
    }
    None
}

fn is_email_local_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '%' | '+' | '-')
}

fn match_email_token(chars: &[char], start: usize) -> Option<usize> {
    if start > 0 && is_email_local_char(chars[start - 1]) {
        return None;
    }
    if !chars[start].is_ascii_alphanumeric() {
        return None;
    }
    let mut j = start;
    while j < chars.len() && is_email_local_char(chars[j]) {
        j += 1;
    }
    if j == start || chars.get(j) != Some(&'@') || chars[j - 1] == '.' {
        return None;
    }
    let domain_start = j + 1;
    let mut domain_end = domain_start;
    while domain_end < chars.len()
        && (chars[domain_end].is_ascii_alphanumeric()
            || chars[domain_end] == '.'
            || chars[domain_end] == '-')
    {
        domain_end += 1;
    }
    // Avoid swallowing trailing punctuation like "alice@example.com.".
    while domain_end > domain_start && matches!(chars[domain_end - 1], '.' | '-') {
        domain_end -= 1;
    }
    let domain = &chars[domain_start..domain_end];
    if domain.is_empty() || domain[0] == '.' || domain[0] == '-' {
        return None;
    }
    if domain.windows(2).any(|w| w == ['.', '.']) {
        return None;
    }
    let last_dot = domain.iter().rposition(|&c| c == '.')?;
    let tld = &domain[last_dot + 1..];
    if tld.len() < 2 || !tld.iter().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    Some(domain_end)
}

fn extract_json_value(raw: &str, log: &mut RepairLog) -> Result<Value, Box<DiagnosticError>> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    let fenced = strip_markdown_json_fence(trimmed);
    let fence_changed = fenced != trimmed;

    // Fast path: strict JSON parses with zero rewriting (never touches `holm-expr` single quotes
    // or Chinese punctuation inside valid strings).
    let first_err = match serde_json::from_str::<Value>(&fenced) {
        Ok(val) => {
            if fence_changed {
                log.apply("strip_code_fence", "$", "fenced_text", "bare_json");
            }
            return Ok(val);
        }
        Err(err) => err,
    };

    // Stage 1: lenient lexical extraction (comments, trailing commas, smart/single quotes,
    // invalid `\'` escapes, raw control chars inside strings, missing commas).
    let Some(lenient) = lenient_extract(&fenced) else {
        // Even if balanced extraction returned None (e.g. truncated EOF or mismatched closing
        // brackets), attempt stack-guided bracket repair on the fenced text before failing.
        let repaired_source = normalize_strings_and_commas_preserving_structure(&fenced);
        if let Some(recovered) =
            try_bracket_and_string_repair(&repaired_source.text, fence_changed, log)
        {
            if repaired_source.modified {
                log.apply(
                    "fix_trailing_comma_and_quotes",
                    "$",
                    "lenient_json",
                    "strict_json",
                );
            }
            return Ok(recovered);
        }
        return Err(json_syntax_diagnostic(&first_err.to_string()));
    };
    let stage1_err = match serde_json::from_str::<Value>(&lenient.text) {
        Ok(val) => {
            if fence_changed || lenient.trimmed_wrapper {
                log.apply("strip_code_fence", "$", "wrapped_text", "bare_json");
            }
            if lenient.modified {
                log.apply(
                    "fix_trailing_comma_and_quotes",
                    "$",
                    "lenient_json",
                    "strict_json",
                );
            }
            return Ok(val);
        }
        Err(err) => err,
    };

    // Stage 2: deterministic stack-guided closing-bracket reconciliation + fallback unescaped
    // inner-quote repair. Always run against the full `&fenced` text (NOT `lenient.text`) so an
    // early unbalanced `}` inside the model output cannot have caused `lenient_extract` to drop
    // trailing sections such as `"actions"`.
    let repaired_source = normalize_strings_and_commas_preserving_structure(&fenced);
    if let Some(recovered) =
        try_bracket_and_string_repair(&repaired_source.text, fence_changed, log)
    {
        if repaired_source.modified || lenient.modified {
            log.apply(
                "fix_trailing_comma_and_quotes",
                "$",
                "lenient_json",
                "strict_json",
            );
        }
        return Ok(recovered);
    }

    Err(json_syntax_diagnostic(&stage1_err.to_string()))
}

/// Normalizes comments, trailing/duplicate commas, smart/single-quoted JSON tokens, invalid `\'`
/// escapes and raw control characters inside strings WITHOUT stopping early on `depth == 0`, so
/// that subsequent stack-guided bracket repair sees the full payload (including `"actions"`).
fn normalize_strings_and_commas_preserving_structure(text: &str) -> StringQuoteFix {
    let start = text.find(['{', '[']).unwrap_or(0);
    let chars: Vec<char> = text[start..].chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut i = 0;
    let mut modified = false;

    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' | '\u{201c}' | '\u{201d}' | '\'' | '\u{2018}' | '\u{2019}' => {
                let open = c;
                let ascii_double = open == '"';
                if !ascii_double {
                    modified = true;
                }
                out.push('"');
                i += 1;
                while i < chars.len() {
                    let d = chars[i];
                    if d == '\\' && i + 1 < chars.len() {
                        let next = chars[i + 1];
                        if next == '\'' {
                            out.push('\'');
                            modified = true;
                        } else {
                            out.push(d);
                            out.push(next);
                        }
                        i += 2;
                        continue;
                    }
                    let is_close = if ascii_double {
                        d == '"'
                    } else if matches!(open, '\'' | '\u{2018}' | '\u{2019}') {
                        matches!(d, '\'' | '\u{2018}' | '\u{2019}')
                    } else {
                        matches!(d, '"' | '\u{201c}' | '\u{201d}')
                    };
                    if is_close {
                        out.push('"');
                        i += 1;
                        break;
                    }
                    if d == '"' {
                        out.push('\\');
                        out.push('"');
                        modified = true;
                    } else if d == '\n' {
                        out.push_str("\\n");
                        modified = true;
                    } else if d == '\r' {
                        out.push_str("\\r");
                        modified = true;
                    } else if d == '\t' {
                        out.push_str("\\t");
                        modified = true;
                    } else {
                        out.push(d);
                    }
                    i += 1;
                }
            }
            '/' if chars.get(i + 1) == Some(&'/') => {
                modified = true;
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if chars.get(i + 1) == Some(&'*') => {
                modified = true;
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }

    StringQuoteFix {
        text: out,
        modified,
    }
}

fn try_bracket_and_string_repair(
    text: &str,
    wrapper_trimmed: bool,
    log: &mut RepairLog,
) -> Option<Value> {
    // 2a: direct stack-guided bracket repair (and unclosed-EOF closing).
    if let Some(repaired) = repair_json_brackets(text) {
        if let Ok(val) = serde_json::from_str::<Value>(&repaired.text) {
            if wrapper_trimmed || repaired.trimmed_wrapper {
                log.apply("strip_code_fence", "$", "wrapped_text", "bare_json");
            }
            if repaired.modified {
                log.apply(
                    "repair_bracket_nesting",
                    "$",
                    "mismatched_brackets",
                    "balanced_brackets",
                );
            }
            return Some(val);
        }
    }

    // 2b: escape stray unescaped inner `"` inside double-quoted strings, then retry bracket repair.
    let quoted = escape_unescaped_inner_quotes(text);
    if quoted.modified {
        if let Ok(val) = serde_json::from_str::<Value>(&quoted.text) {
            if wrapper_trimmed {
                log.apply("strip_code_fence", "$", "wrapped_text", "bare_json");
            }
            log.apply(
                "fix_trailing_comma_and_quotes",
                "$",
                "unescaped_inner_quotes",
                "strict_json",
            );
            return Some(val);
        }
        if let Some(repaired) = repair_json_brackets(&quoted.text) {
            if let Ok(val) = serde_json::from_str::<Value>(&repaired.text) {
                if wrapper_trimmed || repaired.trimmed_wrapper {
                    log.apply("strip_code_fence", "$", "wrapped_text", "bare_json");
                }
                log.apply(
                    "fix_trailing_comma_and_quotes",
                    "$",
                    "unescaped_inner_quotes",
                    "strict_json",
                );
                if repaired.modified {
                    log.apply(
                        "repair_bracket_nesting",
                        "$",
                        "mismatched_brackets",
                        "balanced_brackets",
                    );
                }
                return Some(val);
            }
        }
    }

    None
}

struct LenientExtract {
    text: String,
    /// Comments / trailing commas / non-ASCII-double quotes / escapes / missing commas were rewritten.
    modified: bool,
    /// Text before the first bracket or after the matching close was dropped.
    trimmed_wrapper: bool,
}

/// Extracts a bracket-balanced JSON object / array out of `text` while tolerating
/// comments, trailing commas, single-quoted strings, smart quotes, invalid `\'` escapes inside
/// double-quoted strings, literal control characters inside strings, and missing commas between
/// adjacent tokens.
///
/// - When `text` begins directly with `{` or `[` (no leading prose), only attempts extraction
///   from that root opening bracket so a broken root object never gets replaced by a nested child
///   (letting Stage 2 bracket/string repair recover the full payload).
/// - When leading prose precedes the JSON and may contain inline `{example}` snippets, prefers
///   the first balanced JSON object parsing with a top-level `"kind"` (`create_island` / `patch`
///   preferred), falling back to the first balanced candidate.
fn lenient_extract(text: &str) -> Option<LenientExtract> {
    let first_rel = text.find(['{', '['])?;
    let has_leading_prose = !text[..first_rel].trim().is_empty();
    let root_candidate = lenient_extract_from(text, first_rel);

    if !has_leading_prose {
        return root_candidate;
    }

    // Check whether the very first balanced object already has a top-level `"kind"`.
    if let Some(ref cand) = root_candidate {
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&cand.text) {
            if matches!(
                obj.get("kind").and_then(Value::as_str),
                Some("create_island" | "patch" | "unsupported")
            ) {
                return root_candidate;
            }
        }
    }

    // Leading prose may contain an earlier `{foo}` example; scan for a real ShapeOutput object
    // with `"kind"`, never downgrading to an arbitrary nested object.
    let mut first_with_kind_key: Option<LenientExtract> = None;
    let first_ch = text[first_rel..].chars().next()?;
    let mut search_from = first_rel + first_ch.len_utf8();

    while let Some(rel) = text[search_from..].find('{') {
        let start = search_from + rel;
        let next_pos = start + 1;

        if let Some(candidate) = lenient_extract_from(text, start) {
            if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&candidate.text) {
                if matches!(
                    obj.get("kind").and_then(Value::as_str),
                    Some("create_island" | "patch" | "unsupported")
                ) {
                    return Some(candidate);
                }
                if obj.contains_key("kind") && first_with_kind_key.is_none() {
                    first_with_kind_key = Some(candidate);
                }
            }
        }
        search_from = next_pos;
    }

    first_with_kind_key.or(root_candidate)
}

fn lenient_extract_from(text: &str, start: usize) -> Option<LenientExtract> {
    let chars: Vec<char> = text[start..].chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut modified = false;
    let mut depth = 0usize;
    let mut i = 0usize;
    let mut end_char_idx: Option<usize> = None;

    while i < chars.len() {
        let c = chars[i];
        match c {
            '"' | '\u{201c}' | '\u{201d}' | '\'' | '\u{2018}' | '\u{2019}' => {
                let open = c;
                let ascii_double = open == '"';
                if !ascii_double {
                    modified = true;
                }
                out.push('"');
                i += 1;
                let mut closed = false;
                while i < chars.len() {
                    let d = chars[i];
                    if d == '\\' && i + 1 < chars.len() {
                        let next = chars[i + 1];
                        // Single-quote escapes (`\'`) are not valid JSON in either quote style.
                        if next == '\'' {
                            out.push('\'');
                            modified = true;
                        } else {
                            out.push(d);
                            out.push(next);
                        }
                        i += 2;
                        continue;
                    }
                    let is_close = if ascii_double {
                        d == '"'
                    } else if matches!(open, '\'' | '\u{2018}' | '\u{2019}') {
                        matches!(d, '\'' | '\u{2018}' | '\u{2019}')
                    } else {
                        matches!(d, '"' | '\u{201c}' | '\u{201d}')
                    };
                    if is_close {
                        out.push('"');
                        i += 1;
                        closed = true;
                        break;
                    }
                    if d == '"' {
                        // Inner ASCII quote inside a re-quoted string must be escaped.
                        out.push('\\');
                        out.push('"');
                    } else if d == '\n' {
                        out.push_str("\\n");
                        modified = true;
                    } else if d == '\r' {
                        out.push_str("\\r");
                        modified = true;
                    } else if d == '\t' {
                        out.push_str("\\t");
                        modified = true;
                    } else {
                        out.push(d);
                    }
                    i += 1;
                }
                if !closed {
                    return None;
                }
                // Insert missing comma if a value string is immediately followed by another token
                // that cannot legally follow a JSON string without `,` or `:`.
                if let Some(next_ch) = peek_non_ws_non_comment(&chars, i) {
                    if matches!(next_ch, '"' | '{' | '[') {
                        out.push(',');
                        modified = true;
                    }
                }
            }
            '/' if chars.get(i + 1) == Some(&'/') => {
                modified = true;
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if chars.get(i + 1) == Some(&'*') => {
                modified = true;
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
            }
            ',' => {
                // Drop trailing commas (`,` followed only by whitespace/comments then `}` / `]`)
                // and duplicate commas (`, ,`).
                let next_sig = peek_non_ws_non_comment(&chars, i + 1);
                if matches!(next_sig, Some('}' | ']' | ',')) {
                    modified = true;
                } else {
                    out.push(',');
                }
                i += 1;
            }
            '{' | '[' => {
                depth += 1;
                out.push(c);
                i += 1;
            }
            '}' | ']' => {
                out.push(c);
                i += 1;
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    end_char_idx = Some(i);
                    break;
                }
                // Insert missing comma between `}`/`]` and an immediately following value/key.
                if let Some(next_ch) = peek_non_ws_non_comment(&chars, i) {
                    if matches!(next_ch, '{' | '[' | '"' | '\'') {
                        out.push(',');
                        modified = true;
                    }
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }

    let end = end_char_idx?;
    let trailing_dropped = chars[end..].iter().any(|ch| !ch.is_whitespace());
    let leading_dropped = !text[..start].trim().is_empty();
    Some(LenientExtract {
        text: out,
        modified,
        trimmed_wrapper: trailing_dropped || leading_dropped,
    })
}

fn peek_non_ws_non_comment(chars: &[char], mut j: usize) -> Option<char> {
    loop {
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'/') {
            while j < chars.len() && chars[j] != '\n' {
                j += 1;
            }
            continue;
        }
        if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'*') {
            j += 2;
            while j + 1 < chars.len() && !(chars[j] == '*' && chars[j + 1] == '/') {
                j += 1;
            }
            j = (j + 2).min(chars.len());
            continue;
        }
        return chars.get(j).copied();
    }
}

struct StringQuoteFix {
    text: String,
    modified: bool,
}

/// Fallback lexer that escapes stray unescaped `"` inside double-quoted JSON strings.
/// A `"` is treated as closing only when followed (after whitespace) by `:`, `,`, `}`, `]`,
/// `/`, EOF, or the start of a `"key":` pair (missing-comma boundary).
fn escape_unescaped_inner_quotes(text: &str) -> StringQuoteFix {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut modified = false;

    while i < chars.len() {
        let c = chars[i];
        if c != '"' {
            out.push(c);
            i += 1;
            continue;
        }
        out.push('"');
        i += 1;
        while i < chars.len() {
            let d = chars[i];
            if d == '\\' && i + 1 < chars.len() {
                let next = chars[i + 1];
                if next == '\'' {
                    out.push('\'');
                    modified = true;
                } else {
                    out.push(d);
                    out.push(next);
                }
                i += 2;
                continue;
            }
            if d == '\n' {
                out.push_str("\\n");
                modified = true;
                i += 1;
                continue;
            }
            if d == '\r' {
                out.push_str("\\r");
                modified = true;
                i += 1;
                continue;
            }
            if d == '\t' {
                out.push_str("\\t");
                modified = true;
                i += 1;
                continue;
            }
            if d == '"' {
                let next = peek_non_ws_non_comment(&chars, i + 1);
                let is_genuine_close = match next {
                    None => true,
                    Some(':' | ',' | '}' | ']' | '/') => true,
                    Some('"') => looks_like_next_key_start(&chars, i + 1),
                    Some(_) => false,
                };
                if is_genuine_close {
                    out.push('"');
                    i += 1;
                    break;
                }
                out.push('\\');
                out.push('"');
                modified = true;
                i += 1;
                continue;
            }
            out.push(d);
            i += 1;
        }
    }

    StringQuoteFix {
        text: out,
        modified,
    }
}

fn looks_like_next_key_start(chars: &[char], mut j: usize) -> bool {
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    if chars.get(j) != Some(&'"') {
        return false;
    }
    j += 1;
    while j < chars.len() {
        let ch = chars[j];
        if ch == '\\' && j + 1 < chars.len() {
            j += 2;
            continue;
        }
        if ch == '"' {
            return peek_non_ws_non_comment(chars, j + 1) == Some(':');
        }
        j += 1;
    }
    false
}

struct BracketRepairResult {
    text: String,
    modified: bool,
    trimmed_wrapper: bool,
}

const CREATE_ISLAND_TOP_SECTIONS: &[&str] = &["state", "queries", "views", "actions"];

/// Deterministic stack-guided closing-bracket reconciliation for malformed LLM JSON (such as
/// minified single-line `CreateIsland` outputs where the model miscounts `}}}]}}` / `}}]}]}]}`
/// or forgets one `}` closing `schema` before `state` / `queries` / `views` / `actions`).
fn repair_json_brackets(text: &str) -> Option<BracketRepairResult> {
    let start = text.find(['{', '['])?;
    let chars: Vec<char> = text[start..].chars().collect();
    let n = chars.len();
    let leading_dropped = !text[..start].trim().is_empty();

    let header_len = chars.len().min(120);
    let header: String = chars[..header_len].iter().collect();
    let is_create_island = header.contains("\"create_island\"");

    let mut stack: Vec<(char, Option<String>)> = Vec::new();
    let mut seen_top_keys: BTreeSet<String> = BTreeSet::new();
    let mut last_key: Option<String> = None;
    let mut out = String::with_capacity(n + 16);
    let mut i = 0usize;
    let mut modified = false;

    while i < n {
        let c = chars[i];
        if c == '"' {
            let end = read_double_quoted_end(&chars, i)?;
            let tok: String = chars[i..end].iter().collect();
            let raw_key = if end >= i + 2 {
                Some(chars[i + 1..end - 1].iter().collect::<String>())
            } else {
                None
            };
            out.push_str(&tok);
            let k = skip_ws_idx(&chars, end);
            if chars.get(k) == Some(&':') {
                if stack.len() == 1 {
                    if let Some(ref key) = raw_key {
                        seen_top_keys.insert(key.clone());
                    }
                }
                last_key = raw_key;
            }
            i = end;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            modified = true;
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            modified = true;
            i += 2;
            while i + 1 < n && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(n);
            continue;
        }
        if c == ',' {
            let next_sig = peek_non_ws_non_comment(&chars, i + 1);
            if matches!(next_sig, Some('}' | ']' | ',')) {
                modified = true;
            } else {
                out.push(',');
            }
            i += 1;
            continue;
        }
        if c == '{' || c == '[' {
            stack.push((c, last_key.take()));
            out.push(c);
            i += 1;
            continue;
        }
        if c == '}' || c == ']' {
            let mut j = i;
            let mut emitted_len = 0usize;
            let mut emitted = String::new();
            while j < n && (matches!(chars[j], '}' | ']') || chars[j].is_whitespace()) {
                if matches!(chars[j], '}' | ']') {
                    emitted.push(chars[j]);
                    emitted_len += 1;
                }
                j += 1;
            }
            // Do not swallow trailing whitespace after the closing bracket run.
            let mut end_ws = j;
            while end_ws > i && chars[end_ws - 1].is_whitespace() {
                end_ws -= 1;
            }

            let look = peek_after_closing_run(&chars, end_ws);
            let exact_match = emitted_len <= stack.len()
                && stack[stack.len() - emitted_len..]
                    .iter()
                    .rev()
                    .map(|(op, _)| if *op == '{' { '}' } else { ']' })
                    .eq(emitted.chars());
            let rem_exact = stack.len().saturating_sub(emitted_len);
            let valid_for_lookahead = match &look {
                AfterClose::Eof => emitted_len <= stack.len() && rem_exact == 0,
                AfterClose::Key { .. } => {
                    emitted_len <= stack.len() && rem_exact > 0 && stack[rem_exact - 1].0 == '{'
                }
                AfterClose::Val => {
                    emitted_len <= stack.len() && rem_exact > 0 && stack[rem_exact - 1].0 == '['
                }
                AfterClose::Other => true,
            };
            let unclosed_top_section = is_create_island
                && emitted_len <= stack.len()
                && rem_exact == 2
                && stack[0].0 == '{'
                && matches!(stack[1].1.as_deref(), Some("meta" | "schema"))
                && matches!(
                    &look,
                    AfterClose::Key { key, .. }
                        if CREATE_ISLAND_TOP_SECTIONS.contains(&key.as_str())
                            && !seen_top_keys.contains(key)
                );

            if exact_match && valid_for_lookahead && !unclosed_top_section {
                let new_len = stack.len() - emitted_len;
                stack.truncate(new_len);
                for ch in &chars[i..end_ws] {
                    out.push(*ch);
                }
            } else {
                let pop_count = choose_closing_pop_count(
                    &stack,
                    emitted_len,
                    &look,
                    is_create_island,
                    &seen_top_keys,
                )?;
                let fixed: String = stack[stack.len() - pop_count..]
                    .iter()
                    .rev()
                    .map(|(op, _)| if *op == '{' { '}' } else { ']' })
                    .collect();
                let new_len = stack.len() - pop_count;
                stack.truncate(new_len);
                if fixed != emitted {
                    modified = true;
                }
                out.push_str(&fixed);
            }
            i = end_ws;
            // After closing an object/array at EOF, drop any trailing whitespace/prose.
            if stack.is_empty() {
                let trailing_dropped = chars[i..].iter().any(|ch| !ch.is_whitespace());
                return Some(BracketRepairResult {
                    text: out,
                    modified,
                    trimmed_wrapper: leading_dropped || trailing_dropped,
                });
            }
            continue;
        }
        out.push(c);
        i += 1;
    }

    // Truncated EOF: close any remaining open containers if we ended cleanly outside a string.
    if !stack.is_empty() {
        while let Some((op, _)) = stack.pop() {
            out.push(if op == '{' { '}' } else { ']' });
        }
        modified = true;
    }

    Some(BracketRepairResult {
        text: out,
        modified,
        trimmed_wrapper: leading_dropped,
    })
}

enum AfterClose {
    Eof,
    Key {
        key: String,
        value_looks_like_page: bool,
    },
    Val,
    Other,
}

fn read_double_quoted_end(chars: &[char], start: usize) -> Option<usize> {
    if chars.get(start) != Some(&'"') {
        return None;
    }
    let mut j = start + 1;
    while j < chars.len() {
        let ch = chars[j];
        if ch == '\\' && j + 1 < chars.len() {
            j += 2;
            continue;
        }
        if ch == '"' {
            return Some(j + 1);
        }
        j += 1;
    }
    None
}

fn skip_ws_idx(chars: &[char], mut j: usize) -> usize {
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    j
}

fn peek_after_closing_run(chars: &[char], pos: usize) -> AfterClose {
    let k = match peek_non_ws_non_comment_idx(chars, pos) {
        Some(idx) => idx,
        None => return AfterClose::Eof,
    };
    if chars[k] != ',' {
        return AfterClose::Other;
    }
    let k2 = match peek_non_ws_non_comment_idx(chars, k + 1) {
        Some(idx) => idx,
        None => return AfterClose::Eof,
    };
    if chars[k2] == '"' {
        if let Some(end) = read_double_quoted_end(chars, k2) {
            if let Some(k3) = peek_non_ws_non_comment_idx(chars, end) {
                if chars[k3] == ':' {
                    let key: String = chars[k2 + 1..end - 1].iter().collect();
                    let val_start = peek_non_ws_non_comment_idx(chars, k3 + 1);
                    let value_looks_like_page = val_start.is_some_and(|vs| {
                        if chars.get(vs) != Some(&'{') {
                            return false;
                        }
                        let scan_end = (vs + 160).min(chars.len());
                        let snippet: String = chars[vs..scan_end].iter().collect();
                        snippet.contains("\"type\":\"page\"")
                            || snippet.contains("\"type\": \"page\"")
                    });
                    return AfterClose::Key {
                        key,
                        value_looks_like_page,
                    };
                }
            }
        }
    }
    AfterClose::Val
}

fn peek_non_ws_non_comment_idx(chars: &[char], mut j: usize) -> Option<usize> {
    loop {
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'/') {
            while j < chars.len() && chars[j] != '\n' {
                j += 1;
            }
            continue;
        }
        if chars.get(j) == Some(&'/') && chars.get(j + 1) == Some(&'*') {
            j += 2;
            while j + 1 < chars.len() && !(chars[j] == '*' && chars[j + 1] == '/') {
                j += 1;
            }
            j = (j + 2).min(chars.len());
            continue;
        }
        return (j < chars.len()).then_some(j);
    }
}

fn choose_closing_pop_count(
    stack: &[(char, Option<String>)],
    emitted_len: usize,
    look: &AfterClose,
    is_create_island: bool,
    seen_top_keys: &BTreeSet<String>,
) -> Option<usize> {
    if stack.is_empty() {
        return None;
    }
    match look {
        AfterClose::Eof => Some(stack.len()),
        AfterClose::Key {
            key,
            value_looks_like_page,
        } => {
            // Unclosed `schema` / `meta` right before an unseen top-level IR section key.
            if is_create_island
                && CREATE_ISLAND_TOP_SECTIONS.contains(&key.as_str())
                && !seen_top_keys.contains(key)
                && stack.len() >= 2
                && stack[0].0 == '{'
                && matches!(stack[1].1.as_deref(), Some("meta" | "schema"))
            {
                let rem = stack.len().saturating_sub(emitted_len);
                let in_schema_entities = stack[1].1.as_deref() == Some("schema")
                    && stack
                        .iter()
                        .skip(2)
                        .any(|(_, kn)| kn.as_deref() == Some("entities"));
                if rem == 2 || (key == "actions" && !in_schema_entities) {
                    return Some(stack.len() - 1);
                }
            }
            // A sibling page view inside `views` (`"type": "page"`): close back to `views`,
            // never out into the root object.
            if is_create_island && *value_looks_like_page {
                if let Some(views_idx) = stack
                    .iter()
                    .position(|(op, kn)| *op == '{' && kn.as_deref() == Some("views"))
                {
                    let target_rem = views_idx + 1;
                    if stack.len() > target_rem {
                        return Some(stack.len() - target_rem);
                    }
                }
            }
            (1..=stack.len())
                .filter(|&k| {
                    let rem = stack.len() - k;
                    rem > 0 && stack[rem - 1].0 == '{'
                })
                .min_by_key(|&k| (k.abs_diff(emitted_len), k))
        }
        AfterClose::Val => (1..=stack.len())
            .filter(|&k| {
                let rem = stack.len() - k;
                rem > 0 && stack[rem - 1].0 == '['
            })
            .min_by_key(|&k| (k.abs_diff(emitted_len), k)),
        AfterClose::Other => Some(emitted_len.clamp(1, stack.len())),
    }
}

/// Strips optional Markdown code fences (e.g. ```` ```json ... ``` ````) around an LLM JSON payload.
#[must_use]
pub fn strip_markdown_json_fence(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        // Drop optional language tag on the opening fence line (e.g. `json` or `JSON`).
        let after_lang = match rest.find('\n') {
            Some(nl) => &rest[nl + 1..],
            None => rest,
        };
        let without_closing = after_lang
            .trim_end()
            .strip_suffix("```")
            .unwrap_or(after_lang);
        return without_closing.trim().to_string();
    }

    // Also tolerate a fenced block embedded inside brief conversational prose.
    if let Some(start) = trimmed.find("```json") {
        let after_open = &trimmed[start + "```json".len()..];
        if let Some(end) = after_open.find("```") {
            return after_open[..end].trim().to_string();
        }
    } else if let Some(start) = trimmed.find("```") {
        let after_open = &trimmed[start + 3..];
        let after_lang = match after_open.find('\n') {
            Some(nl) => &after_open[nl + 1..],
            None => after_open,
        };
        if let Some(end) = after_lang.find("```") {
            return after_lang[..end].trim().to_string();
        }
    }

    trimmed.to_string()
}

// ---------------------------------------------------------------------------------------------
// JSON level (L0 / L1)
// ---------------------------------------------------------------------------------------------

/// IR property names for which `camelCase` / `kebab-case` spellings are folded to `snake_case`.
const KNOWN_KEYS: &[&str] = &[
    "accent",
    "action",
    "action_id",
    "action_label",
    "actions",
    "active",
    "aggregate",
    "alignment",
    "alternatives",
    "anchor",
    "capabilities",
    "chart_type",
    "children",
    "columns",
    "compute",
    "condition",
    "confirm",
    "confirm_label",
    "cancel_label",
    "content",
    "current",
    "data",
    "days",
    "def",
    "default",
    "degradation_note",
    "deprecated_at",
    "description",
    "desktop_layout",
    "destructive",
    "direction",
    "disabled",
    "else_steps",
    "empty_state",
    "entity",
    "entities",
    "enum_values",
    "expr",
    "field",
    "field_id",
    "field_type",
    "fields",
    "fill_empty_buckets",
    "filter",
    "group_alias",
    "group_by",
    "icon",
    "id",
    "index_slot",
    "integrations",
    "ir_version",
    "island_id",
    "item_template",
    "key",
    "kind",
    "label",
    "limit",
    "max",
    "message",
    "meta",
    "min",
    "mode",
    "name",
    "new_node",
    "node",
    "node_id",
    "on_delete",
    "on_tap",
    "op",
    "ops",
    "options",
    "order_by",
    "params",
    "parent_id",
    "patch",
    "placeholder",
    "position",
    "presentation",
    "progress",
    "prompt",
    "props_patch",
    "queries",
    "query_id",
    "reason",
    "record_id",
    "required",
    "schema",
    "shortcut",
    "show_percentage",
    "sibling_id",
    "slot",
    "spacing",
    "spec",
    "state",
    "state_key",
    "steps",
    "style",
    "submit_action",
    "submit_label",
    "subtitle",
    "summary",
    "target",
    "target_parent_id",
    "then",
    "threshold_line",
    "title",
    "toolbar",
    "tone",
    "trailing",
    "type",
    "value",
    "view_id",
    "views",
    "when",
    "x",
    "y",
    "y_label",
    "badge",
];

/// Object keys whose object value is a user-named identifier map (keys are never rewritten).
const IDENT_MAP_KEYS: &[&str] = &[
    "entities",
    "fields",
    "state",
    "queries",
    "views",
    "actions",
    "aggregate",
    "compute",
    "params",
    "data",
];

const TONE_VALUES: &[&str] = &["neutral", "accent", "positive", "warning", "danger"];
const STYLE_VALUES: &[&str] = &[
    "headline",
    "subheadline",
    "body",
    "caption",
    "monospace",
    "primary",
    "secondary",
    "destructive",
    "plain",
    "light",
    "medium",
    "heavy",
    "success",
    "warning",
    "error",
];
const CHART_TYPE_VALUES: &[&str] = &["bar", "line", "area", "pie", "horizontal_bar"];
const ALIGNMENT_VALUES: &[&str] = &["leading", "center", "trailing", "top", "bottom"];
const DESKTOP_LAYOUT_VALUES: &[&str] = &["single_column", "two_column", "split"];
const PRESENTATION_VALUES: &[&str] = &["push", "sheet"];
const MODE_VALUES: &[&str] = &["create", "edit"];
const DIRECTION_VALUES: &[&str] = &["asc", "desc"];
const SLOT_VALUES: &[&str] = &["children", "toolbar"];
const POSITION_VALUES: &[&str] = &["prepend", "append", "before", "after"];
const FIELD_TYPE_VALUES: &[&str] = &["text", "number", "timestamp", "enum", "bool"];

fn enum_candidates(key: &str) -> Option<&'static [&'static str]> {
    Some(match key {
        "tone" => TONE_VALUES,
        "style" => STYLE_VALUES,
        "chart_type" => CHART_TYPE_VALUES,
        "alignment" => ALIGNMENT_VALUES,
        "desktop_layout" => DESKTOP_LAYOUT_VALUES,
        "presentation" => PRESENTATION_VALUES,
        "mode" => MODE_VALUES,
        "direction" => DIRECTION_VALUES,
        "slot" => SLOT_VALUES,
        "position" => POSITION_VALUES,
        "field_type" => FIELD_TYPE_VALUES,
        _ => return None,
    })
}

/// Every canonical `ViewNode.type` tag.
const PRIMITIVE_TYPES: &[&str] = &[
    "page",
    "section",
    "v_stack",
    "h_stack",
    "metric_grid",
    "metric_card",
    "chart",
    "list",
    "record_row",
    "empty_state",
    "text",
    "action_chips",
    "chip_item",
    "button",
    "icon_button",
    "search_bar",
    "progress_bar",
    "segmented_control",
    "form",
    "field_input",
    "heatmap_grid",
    "live_timer",
    "timeline",
    "cover_shelf",
    "kanban_board",
    "quadrant_board",
    "stamp_grid",
    "random_picker",
    "media_gallery",
    "image_pinboard",
    "filmstrip",
    "compare_slider",
    "tactile_dial",
    "layout_frame",
    "visual_plot",
    "pebble_jar",
    "living_scene",
    "creative_canvas",
    "code_diff",
    "log_stream",
    "json_tree",
    "artifact_canvas",
    "node_graph",
    "interval_track",
];

type PrimitiveAliasEntry = (
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
);

/// Fixed alias table `(collapsed spelling, canonical type, implied field (key, value))`.
const PRIMITIVE_ALIASES: &[PrimitiveAliasEntry] = &[
    ("progress", "progress_bar", None),
    ("progressindicator", "progress_bar", None),
    ("visualproof", "artifact_canvas", None),
    ("imageproof", "artifact_canvas", None),
    ("systemmap", "node_graph", None),
    ("spanwaterfall", "interval_track", None),
    ("waterfall", "interval_track", None),
    ("progressview", "progress_bar", None),
    ("segmented", "segmented_control", None),
    ("segmentedpicker", "segmented_control", None),
    ("segmentedtabs", "segmented_control", None),
    ("segment", "segmented_control", None),
    // Natural-language heading/title vocabulary used by patch_island drafts
    // (captured G10 ladder: heading -> header_text -> type:text + variant:title).
    // All lower losslessly to a canonical Text node styled as a headline.
    ("heading", "text", Some(("style", "headline"))),
    ("headertext", "text", Some(("style", "headline"))),
    ("headline", "text", Some(("style", "headline"))),
    ("title", "text", Some(("style", "headline"))),
    ("h1", "text", Some(("style", "headline"))),
    ("subtitle", "text", Some(("style", "subheadline"))),
    ("subheading", "text", Some(("style", "subheadline"))),
    ("h2", "text", Some(("style", "subheadline"))),
    ("barchart", "chart", Some(("chart_type", "bar"))),
    ("linechart", "chart", Some(("chart_type", "line"))),
    ("areachart", "chart", Some(("chart_type", "area"))),
    ("piechart", "chart", Some(("chart_type", "pie"))),
    (
        "horizontalbarchart",
        "chart",
        Some(("chart_type", "horizontal_bar")),
    ),
    ("stack", "v_stack", None),
    ("row", "h_stack", None),
    ("column", "v_stack", None),
    ("card", "metric_card", None),
    // Item109 P1-1 live run (customer follow-up): models emit a select form
    // child as `field_select` carrying `options_from/option_value/
    // option_label` relation-picker hints. The canonical form leaf is
    // `field_input`; select options are authored on the entity
    // `FieldSpec.enum_values`, and the relation-picker hint keys are ignored by
    // the strict contract (relation pickers remain a documented boundary).
    ("fieldselect", "field_input", None),
    // Captured G24 rep3 container dialect `stat_group` (collapses to
    // `statgroup`) carries `children` of leaf `stat` metric cards. It is the
    // same row/grid container as `metric_grid`; the children survive and are
    // lowered recursively by normalize_leaf_stat_to_metric_card.
    ("statgroup", "metric_grid", None),
    ("heatmap", "heatmap_grid", None),
    ("calendarheatmap", "heatmap_grid", None),
    ("timer", "live_timer", None),
    ("pomodoro", "live_timer", None),
    ("countdown", "live_timer", None),
    ("stopwatch", "live_timer", None),
    ("shelf", "cover_shelf", None),
    ("bookshelf", "cover_shelf", None),
    ("vinylshelf", "cover_shelf", None),
    ("kanban", "kanban_board", None),
    ("swimlane", "kanban_board", None),
    ("quadrant", "quadrant_board", None),
    ("quadrants", "quadrant_board", None),
    ("stampwall", "stamp_grid", None),
    ("stamps", "stamp_grid", None),
    ("picker", "random_picker", None),
    ("wheel", "random_picker", None),
    ("blindbox", "random_picker", None),
    ("gallery", "media_gallery", None),
    ("photogallery", "media_gallery", None),
    ("photos", "media_gallery", None),
    (
        "bentogrid",
        "layout_frame",
        Some(("frame_kind", "bento_grid")),
    ),
    ("tabs", "layout_frame", Some(("frame_kind", "tabs"))),
    ("carousel", "layout_frame", Some(("frame_kind", "carousel"))),
    (
        "viewlens",
        "layout_frame",
        Some(("frame_kind", "view_lens")),
    ),
    ("lollipopchart", "visual_plot", Some(("mark", "lollipop"))),
    ("bandchart", "visual_plot", Some(("mark", "band"))),
    ("achievementjar", "pebble_jar", None),
    (
        "livevector",
        "living_scene",
        Some(("scene_kind", "live_vector")),
    ),
    (
        "livingdiorama",
        "living_scene",
        Some(("scene_kind", "living_diorama")),
    ),
    (
        "moodboard",
        "creative_canvas",
        Some(("canvas_kind", "moodboard")),
    ),
    (
        "nativesketch",
        "creative_canvas",
        Some(("canvas_kind", "native_sketch")),
    ),
];

fn collapse(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn to_snake_case(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 4);
    let mut prev_lower_or_digit = false;
    for ch in key.chars() {
        if ch == '-' || ch == ' ' {
            out.push('_');
            prev_lower_or_digit = false;
        } else if ch.is_ascii_uppercase() {
            if prev_lower_or_digit {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_lower_or_digit = false;
        } else {
            out.push(ch);
            prev_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        }
    }
    out
}

fn canonical_enum_value(raw: &str, candidates: &[&'static str]) -> Option<&'static str> {
    let collapsed = collapse(raw);
    if collapsed.is_empty() {
        return None;
    }
    candidates
        .iter()
        .find(|cand| collapse(cand) == collapsed)
        .copied()
}

fn normalize_json_inner(value: &mut Value, ctx: &NormalizeContext<'_>, log: &mut RepairLog) {
    unwrap_top_level_array(value, log);

    // Fold key spellings and enum values across the whole tree first, so that the structural
    // rules below can rely on canonical `snake_case` keys and values.
    walk_keys_and_scalars(value, "", false, log);

    let Some(root) = value.as_object_mut() else {
        return;
    };

    // Item109: repair the default model's declarative dialect (island
    // envelope, root entities, `$ns.path` refs, `record.id` chains,
    // `default_view`, list shortcuts) before any generic pass runs.
    normalize_item109_dialect(root, log);

    lift_misnested_top_sections_out_of_schema(root, log);

    normalize_top_level_shape_output(root, log);
    canonicalize_island_meta(root, log);
    canonicalize_island_document_shape(root, log);

    let mut lifted_theme_ops: Vec<Value> = Vec::new();
    let is_patch_kind = root.get("kind").and_then(Value::as_str) == Some("patch");
    if is_patch_kind {
        if let Some(mut theme_val) = root.remove("theme") {
            // Item109 P1-1: a bare string theme is a dialect of ThemeSpec.
            // Lift it to an object before object-field normalization and the
            // theme.update op promotion below.
            if theme_val.is_string() {
                let raw = theme_val.as_str().unwrap_or("").to_string();
                if log.apply(
                    "item109_lift_theme_string",
                    "theme",
                    "bare_theme_string",
                    "theme_object",
                ) {
                    theme_val = crate::theme_normalize::lift_theme_string(&raw);
                }
            }
            if theme_val.is_object() {
                for edit in crate::theme_normalize::normalize_theme_object(&mut theme_val) {
                    log.apply(
                        "normalize_theme_field",
                        &join_key("theme", edit.field),
                        "raw_theme_token",
                        if edit.to == "<removed>" {
                            "removed_unsafe_accent"
                        } else {
                            "canonical_theme_token"
                        },
                    );
                }
                if log.apply(
                    "lift_top_level_theme_to_patch_op",
                    "theme",
                    "top_level_theme",
                    "theme.update",
                ) {
                    let mut op_obj = Map::new();
                    op_obj.insert("op".to_string(), Value::String("theme.update".to_string()));
                    op_obj.insert("patch".to_string(), theme_val);
                    lifted_theme_ops.push(Value::Object(op_obj));
                }
            }
        }
    } else if let Some(theme_val) = root.get_mut("theme") {
        // Item109 P1-1: same bare-string lift on the create/dry-run path.
        if theme_val.is_string() {
            let raw = theme_val.as_str().unwrap_or("").to_string();
            if log.apply(
                "item109_lift_theme_string",
                "theme",
                "bare_theme_string",
                "theme_object",
            ) {
                *theme_val = crate::theme_normalize::lift_theme_string(&raw);
            }
        }
        for edit in crate::theme_normalize::normalize_theme_object(theme_val) {
            log.apply(
                "normalize_theme_field",
                &join_key("theme", edit.field),
                "raw_theme_token",
                if edit.to == "<removed>" {
                    "removed_unsafe_accent"
                } else {
                    "canonical_theme_token"
                },
            );
        }
    }

    normalize_schema_and_state_in_ir(root, log);
    // Run schema-critical action-step wrapper unwrapping before query/action expression punctuation
    // normalization so hitting MAX_REPAIRS_PER_ROUND on cosmetic expr edits never leaves a
    // Gate-1-blocking map value inside `actions.*.steps[*]`.
    if let Some(actions_val) = root.get_mut("actions") {
        unwrap_actions_value_maps(actions_val, "actions", log);
    }
    let entity_text_fields = collect_entity_text_fields_json(root, ctx.base_ir);
    if let Some(Value::Object(queries)) = root.get_mut("queries") {
        for (qid, qspec) in queries.iter_mut() {
            normalize_query_spec_exprs(qspec, &join_key("queries", qid), log);
        }
    }
    // Item118 N8/B-AGENT-02: deterministically lower the captured R3-94
    // metric dialects (`type:"metric"` view roots and inline
    // `value:{aggregate:{...}}` cards) into canonical queries plus templates
    // before strict parse. The lift only applies to the full-IR section tree;
    // patch ops keep their storage-aware inline aggregate resolution.
    normalize_r3_metric_dialects(root, log);
    if let Some(Value::Object(queries)) = root.get_mut("queries") {
        for (qid, qspec) in queries.iter_mut() {
            normalize_query_spec_exprs(qspec, &join_key("queries", qid), log);
        }
    }
    complete_single_column_query_refs(root, log);
    if let Some(actions_val) = root.get_mut("actions") {
        normalize_actions_map(actions_val, "actions", &entity_text_fields, log);
    }

    // Captured G21 drafts use the canonical `schema.entities` / `views` containers
    // but the model's natural UI vocabulary inside them (fields ARRAYS, form field
    // descriptors, mustache item_template strings, meta.title). Reshape those
    // authored structures before strict node normalization / serde parsing.
    normalize_nested_g21_friendly_dialect(root, log);

    // Item109: after friendly-dialect lowering has synthesized canonical
    // record_row templates, bind row-mutating actions to row taps.
    normalize_item109_row_bindings(root, log);

    let mut used_ids = collect_existing_json_ids(root);
    if let Some(base) = ctx.base_ir {
        for view in base.views.values() {
            for id in view.collect_subtree_ids() {
                used_ids.insert(id);
            }
        }
    }
    let mut auto_counter = 1usize;

    // Item109 P1-1 live run (monthly expense): a root `page` node omitted the
    // required `title` and strict parse rejected the whole IR with
    // `missing field title`. Propagate model-authored copy instead of inventing
    // it: a node-local heading alias first, then the island `meta.name`, and
    // only a stable Chinese fallback when neither exists.
    let page_title_hint = root
        .get("meta")
        .and_then(|m| m.get("name").or_else(|| m.get("title")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("页面")
        .to_string();

    if let Some(Value::Object(views)) = root.get_mut("views") {
        for (view_id, root_node) in views.iter_mut() {
            normalize_root_view_node(
                view_id,
                root_node,
                &join_key("views", view_id),
                &mut used_ids,
                &mut auto_counter,
                log,
            );
            if let Some(obj) = root_node.as_object_mut() {
                let title_missing = obj
                    .get("title")
                    .and_then(Value::as_str)
                    .is_none_or(|s| s.trim().is_empty());
                let title_path = join_key(&join_key("views", view_id), "title");
                if title_missing
                    && log.apply(
                        "fill_default_page_title",
                        &title_path,
                        "missing",
                        "meta_name_or_default",
                    )
                {
                    let local_heading = ["name", "heading", "label"].into_iter().find_map(|key| {
                        obj.get(key)
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                    });
                    let title = local_heading.unwrap_or_else(|| page_title_hint.clone());
                    obj.insert("title".to_string(), Value::String(title));
                }
            }
        }
    }

    if let Some(Value::Array(ops)) = root.get_mut("ops") {
        for (idx, op) in ops.iter_mut().enumerate() {
            normalize_patch_op(
                op,
                &join_idx("ops", idx),
                &entity_text_fields,
                &mut used_ids,
                &mut auto_counter,
                ctx.base_ir,
                log,
            );
        }
        // Hoist any `meta.update.patch.theme` into a dedicated `theme.update` op so it is never dropped.
        for (idx, op) in ops.iter_mut().enumerate() {
            if let Some(op_obj) = op.as_object_mut() {
                if op_obj.get("op").and_then(Value::as_str) == Some("meta.update") {
                    if let Some(Value::Object(patch)) = op_obj.get_mut("patch") {
                        if let Some(mut theme_val) = patch.remove("theme") {
                            if theme_val.is_object() {
                                for edit in
                                    crate::theme_normalize::normalize_theme_object(&mut theme_val)
                                {
                                    log.apply(
                                        "normalize_theme_field",
                                        &join_key(&join_idx("ops", idx), edit.field),
                                        "raw_theme_token",
                                        if edit.to == "<removed>" {
                                            "removed_unsafe_accent"
                                        } else {
                                            "canonical_theme_token"
                                        },
                                    );
                                }
                                if log.apply(
                                    "lift_meta_theme_to_patch_op",
                                    &join_key(&join_idx("ops", idx), "patch.theme"),
                                    "meta.update.theme",
                                    "theme.update",
                                ) {
                                    let mut theme_op = Map::new();
                                    theme_op.insert(
                                        "op".to_string(),
                                        Value::String("theme.update".to_string()),
                                    );
                                    theme_op.insert("patch".to_string(), theme_val);
                                    lifted_theme_ops.push(Value::Object(theme_op));
                                }
                            }
                        }
                    }
                }
            }
        }
        // Drop any `meta.update` ops whose patch became empty after hoisting `theme`.
        ops.retain(|op| {
            let Some(op_obj) = op.as_object() else {
                return true;
            };
            if op_obj.get("op").and_then(Value::as_str) == Some("meta.update") {
                return !op_obj
                    .get("patch")
                    .and_then(Value::as_object)
                    .is_some_and(Map::is_empty);
            }
            true
        });
        ops.extend(lifted_theme_ops);
    } else if !lifted_theme_ops.is_empty() {
        root.insert("ops".to_string(), Value::Array(lifted_theme_ops));
    }
}

/// `[ {..patch..} ]` -> the object; `[ {op:..}, ... ]` -> `{kind: patch, ops: [...]}`.
fn unwrap_top_level_array(value: &mut Value, log: &mut RepairLog) {
    let Value::Array(items) = value else {
        return;
    };
    if items.len() == 1 && items[0].is_object() {
        if log.apply("unwrap_envelope", "$", "array", "object") {
            let inner = items.remove(0);
            *value = inner;
        }
        return;
    }
    let all_ops = !items.is_empty()
        && items
            .iter()
            .all(|it| it.as_object().is_some_and(|o| o.contains_key("op")));
    if all_ops && log.apply("unwrap_envelope", "$", "array", "object") {
        let ops = std::mem::take(items);
        *value = json!({
            "kind": "patch",
            "summary": "自动应用结构修改",
            "ops": ops,
        });
    }
}

fn is_ident_container(key: &str, val: &Value) -> bool {
    val.is_object() && IDENT_MAP_KEYS.contains(&key)
}

/// Folds `camelCase` keys, canonicalizes enum values and coerces unambiguous scalar types.
fn walk_keys_and_scalars(value: &mut Value, path: &str, in_ident_map: bool, log: &mut RepairLog) {
    match value {
        Value::Object(map) => {
            // 1. Key case folding (only for known IR keys, never inside identifier maps).
            if !in_ident_map {
                let renames: Vec<(String, String)> = map
                    .keys()
                    .filter_map(|k| {
                        let snake = to_snake_case(k);
                        (snake != *k
                            && KNOWN_KEYS.contains(&snake.as_str())
                            && !map.contains_key(&snake))
                        .then(|| (k.clone(), snake))
                    })
                    .collect();
                for (old, new) in renames {
                    let key_path = join_key(path, &new);
                    if map.contains_key(&new) {
                        continue;
                    }
                    if log.apply(
                        "normalize_key_case",
                        &key_path,
                        "camel_case_key",
                        "snake_case_key",
                    ) {
                        if let Some(v) = map.remove(&old) {
                            map.insert(new, v);
                        }
                    }
                }
            }

            // 2. Per-key scalar rules, then recursion.
            let keys: Vec<String> = map.keys().cloned().collect();
            let is_threshold_line = path.ends_with(".threshold_line")
                || path == "threshold_line"
                || path_last_segment(path) == "reference_lines";
            for key in keys {
                let key_path = join_key(path, &key);
                if !in_ident_map {
                    apply_scalar_rules(map, &key, &key_path, is_threshold_line, log);
                } else if matches!(path_last_segment(path), "params" | "data") {
                    coerce_to_string_scalar(map, &key, &key_path, log);
                }
                let child_ident = if in_ident_map {
                    false
                } else {
                    map.get(&key).is_some_and(|v| is_ident_container(&key, v))
                };
                if let Some(child) = map.get_mut(&key) {
                    walk_keys_and_scalars(child, &key_path, child_ident, log);
                }
            }
        }
        Value::Array(items) => {
            for (idx, item) in items.iter_mut().enumerate() {
                walk_keys_and_scalars(item, &join_idx(path, idx), false, log);
            }
        }
        _ => {}
    }
}

fn path_last_segment(path: &str) -> &str {
    let last = path.rsplit('.').next().unwrap_or(path);
    last.split('[').next().unwrap_or(last)
}

const NUMBER_KEYS: &[&str] = &[
    "spacing",
    "gap",
    "padding",
    "columns",
    "limit",
    "days",
    "min",
    "max",
    "deprecated_at",
];
const LAYOUT_SIZE_U32_KEYS: &[&str] = &["spacing", "gap", "padding"];

fn parse_layout_u32_token(raw: &str) -> Option<u32> {
    match collapse(raw).as_str() {
        "none" | "zero" => Some(0),
        "xs" | "xsmall" | "extrasmall" | "tiny" => Some(4),
        "s" | "sm" | "small" | "compact" | "tight" => Some(8),
        "m" | "md" | "medium" | "normal" | "regular" | "default" | "cozy" => Some(12),
        "l" | "lg" | "large" | "relaxed" | "wide" | "comfortable" => Some(16),
        "xl" | "xlarge" | "extralarge" | "spacious" => Some(24),
        _ => None,
    }
}
const BOOL_KEYS: &[&str] = &["required", "destructive", "show_percentage"];
const STRING_FROM_SCALAR_KEYS: &[&str] = &["current", "target", "progress", "disabled", "active"];

fn tone_alias_value(raw: &str) -> Option<&'static str> {
    match collapse(raw).as_str() {
        "success" | "ok" | "good" | "green" | "emerald" | "mint" => Some("positive"),
        "error" | "err" | "critical" | "fail" | "failed" | "negative" | "neg" | "bad" | "red"
        | "pink" => Some("danger"),
        "info" | "primary" | "indigo" | "blue" | "teal" | "cyan" | "purple" => Some("accent"),
        // G14 online first-call dialect: the approved model emitted `tone:"alert"`
        // for a "提醒色" (reminder) card and, after the strict rejection,
        // re-issued the identical intent as `warning`. The Apple `alert` glyph
        // (exclamationmark.triangle) is the caution/warning mark, so `alert`
        // joins the warning family rather than the red/danger family.
        "warn" | "alert" | "caution" | "yellow" | "amber" | "orange" => Some("warning"),
        "muted" | "default" | "gray" | "grey" | "brown" => Some("neutral"),
        _ => None,
    }
}

fn is_dynamic_tone_expr(raw: &str) -> bool {
    raw.contains("{{")
        || raw.contains("}}")
        || raw.contains('?')
        || raw.contains('>')
        || raw.contains('<')
        || raw.contains('(')
        || raw.contains(')')
}

fn extract_static_tone_fallback(raw: &str) -> Option<&'static str> {
    // Scan quoted literals right-to-left so ternary fallbacks like `cond ? 'danger' : 'neutral'`
    // pick the default branch tone.
    let chars: Vec<char> = raw.chars().collect();
    let mut quoted: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\'' || ch == '"' {
            let quote = ch;
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != quote {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < chars.len() {
                quoted.push(chars[start..i].iter().collect());
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    for candidate in quoted.into_iter().rev() {
        if let Some(canon) =
            canonical_enum_value(&candidate, TONE_VALUES).or_else(|| tone_alias_value(&candidate))
        {
            return Some(canon);
        }
    }
    None
}

fn apply_scalar_rules(
    map: &mut Map<String, Value>,
    key: &str,
    key_path: &str,
    in_threshold_line: bool,
    log: &mut RepairLog,
) {
    // Enum canonicalization (plus unambiguous tone aliases and dynamic expression fallbacks).
    if let Some(candidates) = enum_candidates(key) {
        if let Some(Value::String(s)) = map.get(key) {
            if key == "tone" && is_dynamic_tone_expr(s) {
                let fallback = extract_static_tone_fallback(s).unwrap_or("accent");
                if fallback != s
                    && log.apply(
                        "normalize_enum_value",
                        key_path,
                        "dynamic_tone_expr",
                        "canonical_enum_variant",
                    )
                {
                    map.insert(key.to_string(), Value::String(fallback.to_string()));
                }
            } else {
                let canon = canonical_enum_value(s, candidates).or_else(|| {
                    if key == "tone" {
                        tone_alias_value(s)
                    } else {
                        None
                    }
                });
                if let Some(canon) = canon {
                    if canon != s
                        && log.apply(
                            "normalize_enum_value",
                            key_path,
                            "enum_variant",
                            "canonical_enum_variant",
                        )
                    {
                        map.insert(key.to_string(), Value::String(canon.to_string()));
                    }
                }
            }
        }
    }

    // Numbers written as strings (plus named size tokens for layout u32 keys like `spacing: "medium"`).
    let wants_number = NUMBER_KEYS.contains(&key) || (in_threshold_line && key == "value");
    if wants_number {
        if let Some(Value::String(s)) = map.get(key) {
            let coerced = parse_json_number(s).or_else(|| {
                if LAYOUT_SIZE_U32_KEYS.contains(&key) {
                    parse_layout_u32_token(s).map(|v| Value::Number(v.into()))
                } else {
                    None
                }
            });
            if let Some(num) = coerced {
                if log.apply("coerce_scalar_type", key_path, "string", "number") {
                    map.insert(key.to_string(), num);
                }
            }
        }
    }

    // Booleans written as strings.
    if BOOL_KEYS.contains(&key) {
        if let Some(Value::String(s)) = map.get(key) {
            let parsed = match s.trim().to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            };
            if let Some(b) = parsed {
                if log.apply("coerce_scalar_type", key_path, "string", "bool") {
                    map.insert(key.to_string(), Value::Bool(b));
                }
            }
        }
    }

    // Strings written as numbers / booleans.
    let wants_string =
        STRING_FROM_SCALAR_KEYS.contains(&key) || (key == "value" && !in_threshold_line);
    if wants_string {
        coerce_to_string_scalar(map, key, key_path, log);
    }

    // `ProgressBar.current/target` wrapper canonicalization.
    if matches!(key, "current" | "target") {
        if let Some(Value::String(s)) = map.get(key) {
            if let Some(canon) = canonical_expr_wrapper(s) {
                if log.apply(
                    "canonicalize_expr_wrapper",
                    key_path,
                    "single_brace_wrapper",
                    "template_wrapper",
                ) {
                    map.insert(key.to_string(), Value::String(canon));
                }
            }
        }
    }
}

fn coerce_to_string_scalar(
    map: &mut Map<String, Value>,
    key: &str,
    key_path: &str,
    log: &mut RepairLog,
) {
    let replacement = match map.get(key) {
        Some(Value::Number(n)) => Some((n.to_string(), "number")),
        Some(Value::Bool(b)) => Some((b.to_string(), "bool")),
        _ => None,
    };
    if let Some((text, from)) = replacement {
        if log.apply("coerce_scalar_type", key_path, from, "string") {
            map.insert(key.to_string(), Value::String(text));
        }
    }
}

fn parse_json_number(s: &str) -> Option<Value> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(i) = t.parse::<i64>() {
        return Some(Value::from(i));
    }
    let f = t.parse::<f64>().ok()?;
    if !f.is_finite() {
        return None;
    }
    serde_json::Number::from_f64(f).map(Value::Number)
}

/// `{queries.x.y}` / `${queries.x.y}` -> `{{queries.x.y}}`. Leaves canonical forms untouched.
fn canonical_expr_wrapper(raw: &str) -> Option<String> {
    let t = raw.trim();
    let inner = if let Some(rest) = t.strip_prefix("${") {
        rest.strip_suffix('}')?
    } else if t.starts_with('{') && !t.starts_with("{{") {
        t.strip_prefix('{')?.strip_suffix('}')?
    } else {
        return None;
    };
    if inner.is_empty() || inner.contains('{') || inner.contains('}') {
        return None;
    }
    Some(format!("{{{{{}}}}}", inner.trim()))
}

/// Lifts `state` / `queries` / `views` / `actions` back to the root object when a model forgot
/// one `}` after `schema` (and happened to balance at EOF). Safe because `SchemaSpec` only
/// defines `entities`.
fn lift_misnested_top_sections_out_of_schema(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let is_create = root
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|k| collapse(k) == "createisland");
    // The create_island tool passes the raw IslandIr directly (no `kind`
    // envelope), and captured G21 drafts additionally nest `actions`/`views`
    // inside `schema`. Treat a whole-island document the same way so those
    // sections are promoted before action-step unwrapping and view normalization.
    let is_whole_island = root.contains_key("meta")
        || root
            .get("schema")
            .and_then(Value::as_object)
            .is_some_and(|s| s.contains_key("entities"));
    if !is_create && !is_whole_island {
        return;
    }
    let keys_to_lift: Vec<&str> = match root.get("schema").and_then(Value::as_object) {
        Some(schema) => CREATE_ISLAND_TOP_SECTIONS
            .iter()
            .copied()
            .filter(|k| schema.contains_key(*k) && !root.contains_key(*k))
            .collect(),
        None => return,
    };
    for key in keys_to_lift {
        if !log.apply(
            "repair_envelope_fields",
            &format!("schema.{key}"),
            "nested_in_schema",
            "top_level_section",
        ) {
            break;
        }
        let moved = root
            .get_mut("schema")
            .and_then(Value::as_object_mut)
            .and_then(|s| s.remove(key));
        if let Some(val) = moved {
            root.insert(key.to_string(), val);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Item109: deterministic default-model dialect repair
//
// The shipped default model emits a declarative dialect (`version`/`island`
// envelope, root `entities`, `$form.x` refs, `{{record.id}}` chains,
// `default_view`, `row_actions`, `props.text`, ...). These early passes run
// before the generic structural normalization so every later stage sees
// canonical keys and the strict typed parse never meets a dialect-only shape.
// Every transform is deterministic and fixed-point stable.
// ---------------------------------------------------------------------------------------------

fn item109_looks_like_island(root: &Map<String, Value>) -> bool {
    if root.get("kind").and_then(Value::as_str) == Some("patch") {
        return false;
    }
    // Patch bundles carry `ops`; only treat them as an island document when
    // they also embed island sections.
    if root.contains_key("ops")
        && !root.contains_key("views")
        && !root.contains_key("schema")
        && !root.contains_key("meta")
    {
        return false;
    }
    root.contains_key("views")
        || root.contains_key("schema")
        || root.contains_key("island")
        || root.contains_key("meta")
        || root.contains_key("entities")
}

fn item109_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Unwraps `{ version, island: { id, name, schema, actions, views, ... } }`
/// into the flat island document the rest of the pipeline expects. Keys the
/// outer document already owns win; nothing authored is discarded.
fn item109_unwrap_island_envelope(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(island) = root.remove("island") else {
        return;
    };
    let Some(inner) = island.as_object().cloned() else {
        root.insert("island".to_string(), island);
        return;
    };
    let mut moved = 0usize;
    for (key, val) in inner.into_iter() {
        if !root.contains_key(&key) {
            root.insert(key, val);
            moved += 1;
        }
    }
    if moved > 0 {
        log.apply(
            "item109_unwrap_island_envelope",
            "island",
            "versioned_envelope",
            "flat_island",
        );
    }
}

fn item109_fold_version(root: &mut Map<String, Value>, log: &mut RepairLog) {
    if root.contains_key("ir_version") {
        return;
    }
    let Some(version) = root.remove("version") else {
        return;
    };
    let text = match version {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        other => {
            root.insert("version".to_string(), other);
            return;
        }
    };
    if text.trim().is_empty() {
        return;
    }
    if log.apply(
        "item109_version_to_ir_version",
        "version",
        "version",
        "ir_version",
    ) {
        root.insert("ir_version".to_string(), Value::String(text));
    }
}

/// Lifts loose `id`/`title`/`name`/`icon`/`description` identity into
/// `meta`. Authored ids are copied verbatim (never sanitized or minted here).
fn item109_lift_identity(root: &mut Map<String, Value>, log: &mut RepairLog) {
    if !root.get("meta").is_some_and(Value::is_object) {
        let mut meta = Map::new();
        if let Some(id) = item109_str(root, "id").or_else(|| item109_str(root, "island_id")) {
            meta.insert("island_id".to_string(), Value::String(id.to_string()));
        }
        if let Some(name) = item109_str(root, "name").or_else(|| item109_str(root, "title")) {
            meta.insert("name".to_string(), Value::String(name.to_string()));
        }
        if let Some(icon) = item109_str(root, "icon") {
            meta.insert("icon".to_string(), Value::String(icon.to_string()));
        }
        if let Some(desc) = item109_str(root, "description").or_else(|| item109_str(root, "desc")) {
            meta.insert("description".to_string(), Value::String(desc.to_string()));
        }
        if !meta.is_empty() {
            // Identity is a required structural lift: mutate even when the
            // repair-log budget is saturated, then record telemetry best
            // effort. The code mirrors the committed flat-dialect contract.
            root.insert("meta".to_string(), Value::Object(meta));
            // Single identity source: drop the moved root scalars (same
            // lossless move as `normalize_flat_spec_dialect`).
            root.remove("id");
            root.remove("island_id");
            root.remove("name");
            root.remove("icon");
            root.remove("description");
            log.apply(
                "normalize_flat_root_identity_to_meta",
                "meta",
                "root_id_name_icon",
                "meta",
            );
        }
        return;
    }

    let root_id = item109_str(root, "id")
        .or_else(|| item109_str(root, "island_id"))
        .map(str::to_string);
    let root_name = item109_str(root, "title")
        .or_else(|| item109_str(root, "name"))
        .map(str::to_string);
    let mut filled = false;
    if let Some(meta) = root.get_mut("meta").and_then(Value::as_object_mut) {
        if !meta.contains_key("island_id") {
            if let Some(id) = root_id {
                meta.insert("island_id".to_string(), Value::String(id));
                filled = true;
            }
        }
        if !meta.contains_key("name") {
            if let Some(name) = root_name {
                meta.insert("name".to_string(), Value::String(name));
                filled = true;
            }
        }
    }
    if filled {
        log.apply(
            "item109_fill_meta_from_root",
            "meta",
            "missing_identity",
            "root_identity",
        );
    }
}

/// Moves a root `entities` MAP into `schema.entities`. Root entity arrays are
/// left for the existing flat-spec dialect pass.
fn item109_lift_root_entities(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(entities) = root.remove("entities") else {
        return;
    };
    let Some(entity_map) = entities.as_object() else {
        root.insert("entities".to_string(), entities);
        return;
    };
    let schema = root
        .entry("schema")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(schema_obj) = schema.as_object_mut() else {
        root.insert("entities".to_string(), entities);
        return;
    };
    let target = schema_obj
        .entry("entities")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(target_map) = target.as_object_mut() else {
        root.insert("entities".to_string(), entities);
        return;
    };
    for (key, val) in entity_map {
        target_map.entry(key.clone()).or_insert_with(|| val.clone());
    }
    log.apply(
        "item109_lift_root_entities",
        "schema.entities",
        "root_entities_map",
        "schema.entities",
    );
}

/// Small deterministic emoji -> whitelisted SF Symbol table for the travel /
/// life-org vocabulary seen in real QA payloads.
fn item109_emoji_icon(raw: &str) -> Option<&'static str> {
    Some(match raw {
        "🧳" | "🧳️" => "airplane",
        "✈️" | "✈" | "🛫" => "airplane",
        "🗺️" | "🗺" => "map.fill",
        "🏝️" | "🏝" => "island",
        "📚" | "📖" | "📕" => "book.fill",
        "🏷️" | "🏷" => "tag.fill",
        "⭐" => "star.fill",
        "❤️" | "❤" => "heart.fill",
        "🔥" => "flame.fill",
        "💰" | "💴" => "dollarsign.circle.fill",
        "🍜" | "🍲" | "🍽️" | "🍽" => "cup.and.saucer.fill",
        "✅" | "✔️" | "✔" => "checkmark.circle.fill",
        "⚙️" | "⚙" => "gearshape.fill",
        "🏠" | "🏡" => "house.fill",
        "👤" | "🧑" => "person.fill",
        "📝" | "📄" => "doc.text",
        "🔔" => "bell.fill",
        "📅" => "calendar",
        "⏰" | "⏱️" | "⏱" => "clock.fill",
        "🛒" => "cart.fill",
        "🎵" | "🎶" => "music.note",
        _ => return None,
    })
}

/// Semantic, conservative icon classification for model-chosen names. Exact
/// whitelist tokens pass through; aliases use the audited alias table; emoji
/// and obvious travel/book/map vocabulary map to a semantic whitelisted icon;
/// anything else deterministically falls back to `island`.
fn item109_canonical_icon(raw: &str) -> String {
    let trimmed = raw.trim();
    if holm_validator::is_whitelisted_icon(trimmed) {
        return trimmed.to_string();
    }
    if let Some(alias) = alias_icon(trimmed) {
        return alias.to_string();
    }
    if let Some(emoji) = item109_emoji_icon(trimmed) {
        return emoji.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    let keyword = if lower.contains("airplane")
        || lower.contains("aircraft")
        || lower.contains("flight")
        || lower.contains("plane")
        || lower.contains("suitcase")
        || lower.contains("luggage")
        || lower.contains("travel")
        || lower.contains("trip")
        || lower.contains("journey")
    {
        Some("airplane")
    } else if lower.contains("map") || lower.contains("location") || lower.contains("place") {
        Some("map.fill")
    } else if lower.contains("island") || lower.contains("beach") || lower.contains("vacation") {
        Some("island")
    } else if lower.contains("book") || lower.contains("read") || lower.contains("reading") {
        Some("book.fill")
    } else if lower.contains("tag") || lower.contains("label") {
        Some("tag.fill")
    } else if lower.contains("note") || lower.contains("doc") {
        Some("note.text")
    } else if lower.contains("check") || lower.contains("done") || lower.contains("complete") {
        Some("checkmark.circle.fill")
    } else if lower.contains("star") || lower.contains("favorite") || lower.contains("favourite") {
        Some("star.fill")
    } else if lower.contains("heart") || lower.contains("like") {
        Some("heart.fill")
    } else {
        None
    };
    keyword.unwrap_or("island").to_string()
}

/// Whitelist token RGB anchors used for deterministic nearest-color repair
/// of hex / CSS-named accents.
const ITEM109_ACCENT_ANCHORS: &[(&str, (u8, u8, u8))] = &[
    ("blue", (59, 130, 246)),
    ("cyan", (6, 182, 212)),
    ("indigo", (99, 102, 241)),
    ("teal", (20, 184, 166)),
    ("mint", (52, 211, 153)),
    ("emerald", (16, 185, 129)),
    ("green", (34, 197, 94)),
    ("yellow", (234, 179, 8)),
    ("amber", (245, 158, 11)),
    ("orange", (249, 115, 22)),
    ("red", (239, 68, 68)),
    ("pink", (236, 72, 153)),
    ("purple", (168, 85, 247)),
    ("brown", (146, 64, 14)),
    ("gray", (107, 114, 128)),
    ("neutral", (115, 115, 115)),
];

fn item109_parse_hex_color(raw: &str) -> Option<(u8, u8, u8)> {
    let t = raw.trim().strip_prefix('#')?;
    let (r, g, b) = if t.len() == 6 {
        (
            u8::from_str_radix(&t[0..2], 16).ok()?,
            u8::from_str_radix(&t[2..4], 16).ok()?,
            u8::from_str_radix(&t[4..6], 16).ok()?,
        )
    } else if t.len() == 3 {
        let chars: Vec<char> = t.chars().collect();
        let comp = |c: char| u8::from_str_radix(&format!("{c}{c}"), 16).ok();
        (comp(chars[0])?, comp(chars[1])?, comp(chars[2])?)
    } else {
        return None;
    };
    Some((r, g, b))
}

/// Maps a hex or common CSS/Tailwind accent name to the nearest Gate-1 token.
/// Returns `None` for values already legal or unparseable named colors (those
/// stay for Gate 1 to reject with a clear diagnostic).
fn item109_canonical_accent(raw: &str) -> Option<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if holm_validator::is_whitelisted_accent(&lower) {
        return None;
    }
    let rgb = if let Some(rgb) = item109_parse_hex_color(&lower) {
        rgb
    } else {
        // A handful of common non-whitelist names, expressed as RGB anchors.
        match lower.as_str() {
            "sky" => (14, 165, 233),
            "slate" => (100, 116, 139),
            "zinc" => (113, 113, 122),
            "stone" => (120, 113, 108),
            "rose" => (244, 63, 94),
            "fuchsia" => (217, 70, 239),
            "violet" => (139, 92, 246),
            "lime" => (132, 204, 22),
            "coral" => (255, 127, 80),
            "navy" => (30, 58, 138),
            "gold" => (234, 179, 8),
            _ => return None,
        }
    };
    let mut best = "blue";
    let mut best_dist = u64::MAX;
    for (token, (r, g, b)) in ITEM109_ACCENT_ANCHORS {
        let dist = (rgb.0 as i64 - *r as i64).pow(2) as u64
            + (rgb.1 as i64 - *g as i64).pow(2) as u64
            + (rgb.2 as i64 - *b as i64).pow(2) as u64;
        if dist < best_dist {
            best_dist = dist;
            best = token;
        }
    }
    Some(best.to_string())
}

fn item109_canonical_identity_tokens(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(meta) = root.get_mut("meta").and_then(Value::as_object_mut) else {
        return;
    };
    if let Some(icon) = meta.get("icon").and_then(Value::as_str).map(str::to_string) {
        let canon = item109_canonical_icon(&icon);
        if canon != icon
            && log.apply(
                "item109_canonical_icon",
                "meta.icon",
                "unknown_icon",
                &canon,
            )
        {
            meta.insert("icon".to_string(), Value::String(canon));
        }
    }
    if let Some(accent) = meta
        .get("accent")
        .and_then(Value::as_str)
        .map(str::to_string)
    {
        if let Some(canon) = item109_canonical_accent(&accent) {
            if log.apply("item109_canonical_accent", "meta.accent", &accent, &canon) {
                meta.insert("accent".to_string(), Value::String(canon));
            }
        }
    }
}

const ITEM109_DOLLAR_NAMESPACES: &[&str] = &[
    "form", "item", "record", "args", "state", "queries", "params", "data",
];

/// Replaces `$ns.path` references (including those embedded in prose) with
/// canonical `{{ns.path}}` templates. Currency-like values such as `$5` do
/// not match because the namespace must start with a letter/underscore.
fn item109_fold_dollar_refs(value: &mut Value, log: &mut RepairLog) {
    match value {
        Value::String(s) => {
            if let Some(folded) = item109_fold_dollar_string(s) {
                if log.apply(
                    "item109_dollar_ref_to_template",
                    "$ref",
                    "dollar_ref",
                    "template_ref",
                ) {
                    *s = folded;
                }
            }
        }
        Value::Array(arr) => {
            for v in arr.iter_mut() {
                item109_fold_dollar_refs(v, log);
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                item109_fold_dollar_refs(v, log);
            }
        }
        _ => {}
    }
}

fn item109_fold_dollar_string(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len() + 4);
    let mut changed = false;
    let mut i = 0usize;
    while i < raw.len() {
        let ch = raw[i..].chars().next().unwrap();
        if ch == '$' {
            // Avoid rewrapping an already-braced `{{$ns.x}}`.
            let preceded_by_double_brace = raw[..i].ends_with("{{");
            let rest = &raw[i + 1..];
            if !preceded_by_double_brace {
                if let Some((ns, ns_len)) = ITEM109_DOLLAR_NAMESPACES.iter().find_map(|ns| {
                    if rest.starts_with(ns) {
                        let after = rest.as_bytes().get(ns.len()).copied().unwrap_or(0);
                        if after == 0 || after == b'.' || after.is_ascii_alphabetic() {
                            Some((*ns, ns.len()))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }) {
                    let mut j = i + 1 + ns_len;
                    let mut path = ns.to_string();
                    // Consume `.ident` segments.
                    loop {
                        if j < raw.len() && raw.as_bytes()[j] == b'.' {
                            let seg_start = j + 1;
                            let mut k = seg_start;
                            while k < raw.len() {
                                let b = raw.as_bytes()[k];
                                if b.is_ascii_alphanumeric() || b == b'_' {
                                    k += 1;
                                } else {
                                    break;
                                }
                            }
                            if k == seg_start {
                                break;
                            }
                            path.push('.');
                            path.push_str(&raw[seg_start..k]);
                            j = k;
                        } else {
                            break;
                        }
                    }
                    out.push_str("{{");
                    out.push_str(&path);
                    out.push_str("}}");
                    i = j;
                    changed = true;
                    continue;
                }
            }
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    changed.then_some(out)
}

/// Rewrites row-identifier aliases inside action steps only. Binding params
/// (`on_tap.params`, `on_delete.params`) are intentionally untouched.
fn item109_repair_step_record_ids(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(actions) = root.get_mut("actions").and_then(Value::as_object_mut) else {
        return;
    };
    let action_names: Vec<String> = actions.keys().cloned().collect();
    for name in action_names {
        let Some(action) = actions.get_mut(&name).and_then(Value::as_object_mut) else {
            continue;
        };
        let Some(steps) = action.get_mut("steps").and_then(Value::as_array_mut) else {
            continue;
        };
        for (idx, step) in steps.iter_mut().enumerate() {
            item109_repair_record_id_in_step(step, &format!("actions.{name}.steps[{idx}]"), log);
        }
    }
}

fn item109_repair_record_id_in_step(step: &mut Value, path: &str, log: &mut RepairLog) {
    let Some(obj) = step.as_object_mut() else {
        return;
    };
    if let Some(raw) = obj
        .get("record_id")
        .and_then(Value::as_str)
        .map(str::to_string)
    {
        if let Some(canon) = item109_canonical_step_record_id(&raw) {
            if canon != raw
                && log.apply(
                    "item109_record_id_alias_to_args",
                    &join_key(path, "record_id"),
                    "row_id_alias",
                    "args.id",
                )
            {
                obj.insert("record_id".to_string(), Value::String(canon));
            }
        }
    }
    // Branch steps nest children under `then` / `else_steps`.
    for nested_key in ["then", "else_steps", "steps"] {
        if let Some(arr) = obj.get_mut(nested_key).and_then(Value::as_array_mut) {
            for (idx, child) in arr.iter_mut().enumerate() {
                item109_repair_record_id_in_step(
                    child,
                    &format!("{path}.{nested_key}[{idx}]"),
                    log,
                );
            }
        }
    }
}

fn item109_canonical_step_record_id(raw: &str) -> Option<String> {
    let t = raw.trim();
    let inner = t
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .unwrap_or(t);
    let normalized = inner.trim().trim_matches('{').trim_matches('}').trim();
    let lower = normalized.to_ascii_lowercase();
    match lower.as_str() {
        "id" | "_id" | "record.id" | "record._id" | "item.id" | "item._id" => {
            Some("{{args.id}}".to_string())
        }
        _ => None,
    }
}

/// Structural parse blockers in view nodes: object `data` bindings, string
/// `item_template`, `props.text` bodies, and `content`-only empty states.
fn item109_fix_view_shapes(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(views) = root.get_mut("views").and_then(Value::as_object_mut) else {
        return;
    };
    for (key, node) in views.iter_mut() {
        item109_fix_view_node(node, &format!("views.{key}"), log);
    }
}

fn item109_fix_view_node(node: &mut Value, path: &str, log: &mut RepairLog) {
    let Some(obj) = node.as_object_mut() else {
        return;
    };
    // `data: { entity: "wish", fields: [...] }` -> bare entity token; the
    // existing record-list pass compiles it to `queries.<entity>_list`.
    if let Some(data) = obj.get("data").and_then(Value::as_object) {
        let entity = data
            .get("entity")
            .or_else(|| data.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(entity) = entity {
            if log.apply(
                "item109_data_object_to_entity",
                &join_key(path, "data"),
                "data_object",
                &format!("entity:{entity}"),
            ) {
                obj.insert("data".to_string(), Value::String(entity));
            }
        }
    }

    // String item template -> record_row title.
    if let Some(template) = obj.get("item_template") {
        if template.is_string() {
            let text = template.as_str().unwrap_or_default().to_string();
            // Bare identifier strings are sibling-child references owned by
            // `resolve_list_item_template_ref` (or preserved as the committed
            // normalization contract for unmatched refs). Only mustache/prose
            // bodies are lowered here, since those can never name a child id.
            let is_bare_ref = !text.is_empty()
                && text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            if is_bare_ref {
                // Leave the string for the canonical ref resolver.
            } else if log.apply(
                "item109_string_item_template_to_row",
                &join_key(path, "item_template"),
                "string_template",
                "record_row",
            ) {
                let mut row = Map::new();
                row.insert("type".to_string(), Value::String("record_row".to_string()));
                row.insert("title".to_string(), Value::String(text));
                obj.insert("item_template".to_string(), Value::Object(row));
            }
        } else if template.is_object() {
            item109_fix_template_object(obj, path, log);
        }
    }

    if let Some(empty) = obj.get_mut("empty_state") {
        item109_fix_empty_state(empty, &join_key(path, "empty_state"), log);
    }

    // Recurse into common container keys so nested lists/forms are covered.
    for child_key in ["children", "toolbar"] {
        if let Some(arr) = obj.get_mut(child_key).and_then(Value::as_array_mut) {
            for (idx, child) in arr.iter_mut().enumerate() {
                item109_fix_view_node(child, &format!("{}.{child_key}[{idx}]", path), log);
            }
        }
    }
}

fn item109_fix_template_object(list_obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    let Some(template) = list_obj
        .get_mut("item_template")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    // `props.text` / `props.content` -> top-level body field.
    if !template.contains_key("content") && !template.contains_key("title") {
        if let Some(props) = template.get("props").and_then(Value::as_object) {
            let body = props
                .get("content")
                .or_else(|| props.get("text"))
                .or_else(|| props.get("title"))
                .cloned();
            if let Some(body) = body {
                let key = if template.get("type").and_then(Value::as_str) == Some("record_row") {
                    "title"
                } else {
                    "content"
                };
                template.insert(key.to_string(), body);
                log.apply(
                    "item109_props_body_to_node_field",
                    &join_key(path, "item_template.props"),
                    "props.body",
                    key,
                );
            }
        }
    }
    // A body-only node missing its tag defaults to a text node.
    if !template.contains_key("type") {
        if template.contains_key("content") || template.contains_key("text") {
            template.insert("type".to_string(), Value::String("text".to_string()));
        } else if template.contains_key("title") {
            template.insert("type".to_string(), Value::String("record_row".to_string()));
        }
    }
}

fn item109_fix_empty_state(empty: &mut Value, path: &str, log: &mut RepairLog) {
    let Some(obj) = empty.as_object_mut() else {
        return;
    };
    let ty = obj
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("empty_state")
        .to_ascii_lowercase();

    // Promote `content`/`text` bodies to the required `title`.
    if !obj.contains_key("title") {
        let body = obj
            .get("title")
            .or_else(|| obj.get("content"))
            .or_else(|| obj.get("text"))
            .cloned();
        if let Some(body) = body {
            if log.apply(
                "item109_empty_state_content_to_title",
                &join_key(path, "title"),
                "content/text",
                "title",
            ) {
                obj.insert("title".to_string(), body);
            }
        }
    }
    if !obj.contains_key("subtitle") {
        if let Some(desc) = obj.remove("description") {
            obj.insert("subtitle".to_string(), desc);
            log.apply(
                "item109_empty_state_description_to_subtitle",
                &join_key(path, "subtitle"),
                "description",
                "subtitle",
            );
        }
    }
    // A `text` node standing in for an empty state becomes an empty_state node.
    if ty == "text"
        && obj.contains_key("title")
        && log.apply(
            "item109_text_empty_state_to_primitive",
            path,
            "text",
            "empty_state",
        )
    {
        obj.insert("type".to_string(), Value::String("empty_state".to_string()));
    }
}

/// Converts friendly empty-state navigation shorthand
/// (`action: { label, view }`, `action_view: "view"`) into a canonical
/// `ActionBinding` plus a deterministic synthesized navigate action.
fn item109_synthesize_empty_state_nav(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(views_val) = root.remove("views") else {
        return;
    };
    let Some(mut views) = views_val.as_object().cloned() else {
        root.insert("views".to_string(), views_val);
        return;
    };
    let mut synthesized: Map<String, Value> = Map::new();
    let mut seq = 0usize;
    for (vk, node) in views.iter_mut() {
        item109_fix_nav_shorthand(
            node,
            &format!("views.{vk}"),
            &mut synthesized,
            &mut seq,
            log,
        );
    }
    root.insert("views".to_string(), Value::Object(views));
    if synthesized.is_empty() {
        return;
    }
    let actions = root
        .entry("actions")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(actions_obj) = actions.as_object_mut() {
        for (name, action) in synthesized {
            actions_obj.entry(name).or_insert(action);
        }
    }
}

fn item109_fix_nav_shorthand(
    node: &mut Value,
    path: &str,
    synthesized: &mut Map<String, Value>,
    seq: &mut usize,
    log: &mut RepairLog,
) {
    let Some(obj) = node.as_object_mut() else {
        return;
    };

    // `empty_state` slot.
    if let Some(empty) = obj.get_mut("empty_state").and_then(Value::as_object_mut) {
        item109_fix_empty_state_nav(empty, &format!("{path}.empty_state"), synthesized, seq, log);
    }
    // Bare `action_view: "..."` shorthand on list/empty containers.
    if let Some(target) = obj
        .get("action_view")
        .and_then(Value::as_str)
        .map(str::to_string)
    {
        if !target.trim().is_empty() {
            let name = item109_nav_action_name(&target, *seq);
            *seq += 1;
            synthesized.insert(name.clone(), item109_nav_action_def(&target));
            obj.remove("action_view");
            obj.insert(
                "action".to_string(),
                Value::Object(Map::from_iter([(
                    "action".to_string(),
                    Value::String(name),
                )])),
            );
            log.apply(
                "item109_action_view_to_binding",
                &join_key(path, "action_view"),
                "action_view",
                "ActionBinding",
            );
        }
    }

    for key in ["children", "toolbar"] {
        if let Some(arr) = obj.get_mut(key).and_then(Value::as_array_mut) {
            for (idx, child) in arr.iter_mut().enumerate() {
                item109_fix_nav_shorthand(
                    child,
                    &format!("{path}.{key}[{idx}]"),
                    synthesized,
                    seq,
                    log,
                );
            }
        }
    }
}

fn item109_fix_empty_state_nav(
    empty: &mut Map<String, Value>,
    path: &str,
    synthesized: &mut Map<String, Value>,
    seq: &mut usize,
    log: &mut RepairLog,
) {
    // `action: { label, view }` friendly object without `action`.
    let needs_obj = empty
        .get("action")
        .and_then(Value::as_object)
        .is_some_and(|a| !a.contains_key("action"));
    if needs_obj {
        let target = empty
            .get("action")
            .and_then(Value::as_object)
            .and_then(|a| {
                a.get("view")
                    .or_else(|| a.get("view_id"))
                    .or_else(|| a.get("target_view"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        let label = empty
            .get("action")
            .and_then(Value::as_object)
            .and_then(|a| a.get("label"))
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(target) = target.filter(|t| !t.trim().is_empty()) {
            let name = item109_nav_action_name(&target, *seq);
            *seq += 1;
            synthesized.insert(name.clone(), item109_nav_action_def(&target));
            let mut binding = Map::new();
            binding.insert("action".to_string(), Value::String(name));
            empty.insert("action".to_string(), Value::Object(binding));
            if !empty.contains_key("action_label") {
                if let Some(label) = label.filter(|l| !l.trim().is_empty()) {
                    empty.insert("action_label".to_string(), Value::String(label));
                }
            }
            log.apply(
                "item109_empty_action_object_to_binding",
                &join_key(path, "action"),
                "label_view_object",
                "ActionBinding+navigate",
            );
        }
    }

    if let Some(target) = empty
        .get("action_view")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|t| !t.trim().is_empty())
    {
        let name = item109_nav_action_name(&target, *seq);
        *seq += 1;
        synthesized.insert(name.clone(), item109_nav_action_def(&target));
        empty.remove("action_view");
        let mut binding = Map::new();
        binding.insert("action".to_string(), Value::String(name));
        empty.insert("action".to_string(), Value::Object(binding));
        log.apply(
            "item109_action_view_to_binding",
            &join_key(path, "action_view"),
            "action_view",
            "ActionBinding+navigate",
        );
    }
}

fn item109_nav_action_name(target_view: &str, seq: usize) -> String {
    let base = sanitize_identifier(target_view, "view");
    let mut name: String = format!("item109_nav_{base}").chars().take(48).collect();
    if seq != 0 {
        name.push_str(&format!("_{seq}"));
    }
    name
}

fn item109_nav_action_def(target_view: &str) -> Value {
    let mut step = Map::new();
    step.insert("op".to_string(), Value::String("navigate".to_string()));
    step.insert(
        "view_id".to_string(),
        Value::String(target_view.to_string()),
    );
    step.insert(
        "presentation".to_string(),
        Value::String("sheet".to_string()),
    );
    let mut action = Map::new();
    action.insert("steps".to_string(), Value::Array(vec![Value::Object(step)]));
    Value::Object(action)
}

/// Promotes the default view to the canonical `views.home` key and rewrites
/// the small set of view-reference fields across the document.
fn item109_canonical_home(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(views) = root.get("views").and_then(Value::as_object) else {
        return;
    };
    if views.contains_key("home") || views.is_empty() {
        return;
    }
    // Wrapper dialects (`pages`/`forms` arrays) are still raw arrays at this
    // early stage; only canonical view-node objects are candidates. The
    // later wrapper-unwrap pass materializes those keys.
    let object_keys: Vec<&String> = views
        .iter()
        .filter(|(_, node)| node.is_object())
        .map(|(key, _)| key)
        .collect();
    if object_keys.is_empty() {
        return;
    }
    let mut target: Option<String> = root
        .get("default_view")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && views.get(*s).is_some_and(Value::is_object))
        .map(str::to_string);
    if target.is_none() {
        for (key, node) in views {
            let Some(o) = node.as_object() else { continue };
            let is_default = matches!(o.get("default"), Some(Value::Bool(true)))
                || matches!(o.get("is_default"), Some(Value::Bool(true)));
            if is_default {
                target = Some(key.clone());
                break;
            }
        }
    }
    if target.is_none() {
        for (key, node) in views {
            let Some(o) = node.as_object() else { continue };
            let kind = o
                .get("type")
                .or_else(|| o.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if matches!(kind, "list" | "record_list") {
                target = Some(key.clone());
                break;
            }
        }
    }
    let old = match target {
        Some(t) => t,
        None => object_keys.first().cloned().cloned().unwrap_or_default(),
    };
    if old.is_empty() || old == "home" {
        return;
    }
    let Some(views_obj) = root.get_mut("views").and_then(Value::as_object_mut) else {
        return;
    };
    let Some(node) = views_obj.remove(&old) else {
        return;
    };
    views_obj.insert("home".to_string(), node);
    let mut wrapper = Value::Object(std::mem::take(root));
    item109_rewrite_view_refs(&mut wrapper, &old, "home");
    if let Value::Object(m) = wrapper {
        *root = m;
    }
    log.apply(
        "item109_default_view_to_home",
        "views.home",
        &format!("views.{old}"),
        "home",
    );
}

fn item109_rewrite_view_refs(value: &mut Value, old: &str, new: &str) {
    match value {
        Value::Object(map) => {
            for (key, val) in map.iter_mut() {
                let is_ref_key = matches!(
                    key.as_str(),
                    "default_view" | "view_id" | "view" | "action_view" | "target_view"
                );
                if is_ref_key {
                    if let Some(s) = val.as_str() {
                        if s.trim() == old {
                            *val = Value::String(new.to_string());
                        }
                    }
                }
                item109_rewrite_view_refs(val, old, new);
            }
        }
        Value::Array(arr) => arr
            .iter_mut()
            .for_each(|v| item109_rewrite_view_refs(v, old, new)),
        _ => {}
    }
}

/// Post-G21 pass: wire row-mutating actions (`update_record` /
/// `delete_record`) named by `row_actions` / `item_actions` onto the row
/// template's `on_tap`, supplying the canonical `item._id` param.
fn item109_wire_row_actions(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let mut row_mutating: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    if let Some(actions) = root.get("actions").and_then(Value::as_object) {
        for (name, action) in actions {
            let Some(steps) = action.get("steps").and_then(Value::as_array) else {
                continue;
            };
            let is_row = steps.iter().any(|s| {
                matches!(
                    s.get("op").and_then(Value::as_str),
                    Some("update_record" | "delete_record")
                )
            });
            if is_row {
                row_mutating.insert(name.clone());
            }
        }
    }
    if row_mutating.is_empty() {
        return;
    }
    let Some(views) = root.get_mut("views").and_then(Value::as_object_mut) else {
        return;
    };
    for (vk, node) in views.iter_mut() {
        item109_wire_list_node(node, &format!("views.{vk}"), &row_mutating, log);
    }
}

fn item109_wire_list_node(
    node: &mut Value,
    path: &str,
    row_mutating: &std::collections::BTreeSet<String>,
    log: &mut RepairLog,
) {
    let Some(obj) = node.as_object_mut() else {
        return;
    };
    let kind = obj
        .get("type")
        .or_else(|| obj.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if matches!(kind, "list" | "record_list") {
        let chosen = ["row_actions", "item_actions"].into_iter().find_map(|key| {
            obj.get(key).and_then(Value::as_array).and_then(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .find(|name| row_mutating.contains(*name))
                    .map(str::to_string)
            })
        });
        if let Some(action_name) = chosen {
            if let Some(template) = obj.get_mut("item_template").and_then(Value::as_object_mut) {
                // A text row template can carry on_tap only as a record_row.
                if template.get("type").and_then(Value::as_str) == Some("text") {
                    let title = template
                        .remove("content")
                        .or_else(|| template.remove("text"))
                        .unwrap_or_else(|| Value::String("{{item.name}}".to_string()));
                    template.insert("type".to_string(), Value::String("record_row".to_string()));
                    template.insert("title".to_string(), title);
                }
                let is_row = template
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|t| t == "record_row");
                if is_row && !template.contains_key("on_tap") {
                    let mut params = Map::new();
                    params.insert("id".to_string(), Value::String("{{item._id}}".to_string()));
                    let mut binding = Map::new();
                    binding.insert("action".to_string(), Value::String(action_name.clone()));
                    binding.insert("params".to_string(), Value::Object(params));
                    template.insert("on_tap".to_string(), Value::Object(binding));
                    log.apply(
                        "item109_row_action_to_on_tap",
                        &join_key(path, "item_template.on_tap"),
                        "row_actions",
                        &format!("on_tap:{action_name}"),
                    );
                }
            }
        }
    }
    for key in ["children", "toolbar"] {
        if let Some(arr) = obj.get_mut(key).and_then(Value::as_array_mut) {
            for (idx, child) in arr.iter_mut().enumerate() {
                item109_wire_list_node(child, &format!("{path}.{key}[{idx}]"), row_mutating, log);
            }
        }
    }
}

/// Entry point for the early Item109 declarative-dialect repair pass.
/// No-op unless the document looks like an island/tool payload, so patch
/// bundles and unrelated JSON keep their existing normalization.
fn normalize_item109_dialect(root: &mut Map<String, Value>, log: &mut RepairLog) {
    if !item109_looks_like_island(root) {
        return;
    }
    item109_unwrap_island_envelope(root, log);
    item109_fold_version(root, log);
    item109_lift_identity(root, log);
    item109_lift_root_entities(root, log);
    item109_canonical_identity_tokens(root, log);

    // Whole-document `$ns.path` folding (values only; keys are untouched).
    let mut wrapper = Value::Object(std::mem::take(root));
    item109_fold_dollar_refs(&mut wrapper, log);
    if let Value::Object(folded) = wrapper {
        *root = folded;
    }

    item109_repair_step_record_ids(root, log);
    item109_fix_view_shapes(root, log);
    item109_synthesize_empty_state_nav(root, log);
    item109_canonical_home(root, log);
}

/// Entry point for the post-G21 row-action wiring pass.
fn normalize_item109_row_bindings(root: &mut Map<String, Value>, log: &mut RepairLog) {
    if !item109_looks_like_island(root) {
        return;
    }
    item109_wire_row_actions(root, log);
}

/// Repairs loose `meta` spellings on a full island IR document:
/// `meta.id` -> `meta.island_id` (captured G21 model output) and fills the
/// Gate-1-required `icon`/`accent` tokens with safe whitelisted defaults when
/// the model omitted them. Only acts on documents that look like an island IR
/// (`meta` plus `views`/`schema`); patch bundles are untouched.
fn canonicalize_island_meta(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let looks_like_island = root.contains_key("views") || root.contains_key("schema");
    if !looks_like_island {
        return;
    }
    let Some(meta) = root.get_mut("meta").and_then(Value::as_object_mut) else {
        return;
    };
    if !meta.contains_key("island_id") {
        if let Some(id) = meta
            .remove("id")
            .and_then(|v| v.as_str().map(str::to_string))
            .filter(|s| !s.trim().is_empty())
        {
            meta.insert("island_id".to_string(), Value::String(id));
            log.apply("normalize_meta_id_alias", "meta.id", "id", "island_id");
        }
    }
    if !meta.contains_key("icon") {
        meta.insert("icon".to_string(), Value::String("sparkles".to_string()));
        log.apply("normalize_meta_default", "meta.icon", "missing", "sparkles");
    }
    if !meta.contains_key("accent") {
        meta.insert("accent".to_string(), Value::String("blue".to_string()));
        log.apply("normalize_meta_default", "meta.accent", "missing", "blue");
    }
}

/// Structural dialect canonicalization for whole-island drafts emitted by the
/// model in a list-oriented shape (captured G21 response):
///
/// - missing top-level `ir_version` defaults to a Gate-1-accepted version;
/// - `queries` / `views` supplied as arrays of `{id, ...}` become the canonical
///   id-keyed maps the Rust IR requires;
/// - query `sort: [{field, direction}]` (list dialect) becomes the single
///   canonical `order_by: {expr, direction}`;
/// - title-bearing nodes accept `label` as an alias for the required `title`;
/// - timeline-style nodes accept a bare `query`/`query_id` reference and map it
///   to `data: "queries.<id>"`, inferring `date_field` from the referenced
///   query's ordering when the model supplied one.
///
/// Every repair here only reshapes or renames data the model already wrote.
/// It never invents metric expressions, actions, or form submit logic; those
/// remain the model's responsibility under Gates 2/3.
fn canonicalize_island_document_shape(root: &mut Map<String, Value>, log: &mut RepairLog) {
    // The captured G21 "flat spec" dialect lifts identity/schema/forms into the
    // canonical sections first; it can introduce `schema`/`meta`/`forms` the
    // island gate below keys on, so run it before the early return.
    normalize_flat_spec_dialect(root, log);

    let looks_like_island = root.contains_key("views") || root.contains_key("schema");
    if !looks_like_island {
        return;
    }

    if !root.contains_key("ir_version") {
        root.insert("ir_version".to_string(), Value::String("1.0".to_string()));
        log.apply(
            "normalize_ir_version_default",
            "ir_version",
            "missing",
            "1.0",
        );
    }

    // Reshape queries first so node rewrites can resolve ordering metadata.
    let mut query_order_expr: BTreeMap<String, String> = BTreeMap::new();
    if let Some(queries) = root.get_mut("queries") {
        if let Some(items) = queries.as_array() {
            let mut map = Map::new();
            for raw in items {
                let Some(q) = raw.as_object() else { continue };
                let Some(id) = q
                    .get("id")
                    .or_else(|| q.get("query_id"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .filter(|s| !s.trim().is_empty())
                else {
                    continue;
                };
                let mut qc = q.clone();
                qc.remove("id");
                qc.remove("query_id");
                if !qc.contains_key("order_by") {
                    if let Some(first) = qc
                        .get("sort")
                        .and_then(Value::as_array)
                        .and_then(|a| a.first())
                    {
                        if let Some(so) = first.as_object() {
                            if let Some(expr) = so
                                .get("field")
                                .or_else(|| so.get("expr"))
                                .and_then(Value::as_str)
                                .filter(|s| !s.trim().is_empty())
                            {
                                let expr = expr.to_string();
                                let direction = so
                                    .get("direction")
                                    .or_else(|| so.get("dir"))
                                    .and_then(Value::as_str)
                                    .unwrap_or("asc");
                                let canonical_dir = match direction {
                                    "desc" | "descending" | "dsc" => "desc",
                                    _ => "asc",
                                };
                                qc.insert(
                                    "order_by".to_string(),
                                    json!({"expr": expr, "direction": canonical_dir}),
                                );
                                query_order_expr.insert(id.clone(), expr);
                            }
                        }
                    }
                }
                qc.remove("sort");
                map.insert(id, Value::Object(qc));
            }
            *queries = Value::Object(map);
            log.apply("normalize_queries_list_to_map", "queries", "array", "map");
        }
    }

    // `actions` is a canonical id-keyed map but captured drafts sometimes emit an
    // empty array (or an action list). Reshape structurally, same as queries.
    if let Some(actions) = root.get_mut("actions") {
        if let Some(items) = actions.as_array() {
            let mut map = Map::new();
            for raw in items {
                let Some(a) = raw.as_object() else { continue };
                let Some(id) = a
                    .get("id")
                    .or_else(|| a.get("action_id"))
                    .or_else(|| a.get("name"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .filter(|s| !s.trim().is_empty())
                else {
                    continue;
                };
                map.insert(id, raw.clone());
            }
            *actions = Value::Object(map);
            log.apply("normalize_actions_list_to_map", "actions", "array", "map");
        }
    }

    if let Some(views) = root.get_mut("views") {
        if let Some(items) = views.as_array() {
            let mut map = Map::new();
            for raw in items {
                let Some(v) = raw.as_object() else { continue };
                let Some(id) = v
                    .get("id")
                    .or_else(|| v.get("view_id"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .filter(|s| !s.trim().is_empty())
                else {
                    continue;
                };
                map.insert(id, raw.clone());
            }
            *views = Value::Object(map);
            log.apply("normalize_views_list_to_map", "views", "array", "map");
        }
    }

    // Captured G21 dialect wraps collections as `views: { pages: [...], forms: [...] }`
    // instead of the canonical `views: { <view_id>: <ViewNode> }`. Every array value
    // under `views` is such a wrapper collection (canonical map values are node objects),
    // so flatten them into the id-keyed map. Pure reshaping: no node semantics invented.
    if let Some(views_obj) = root.get("views").and_then(Value::as_object) {
        let mut wrapped: Vec<(String, Vec<Value>)> = Vec::new();
        for (key, value) in views_obj {
            if let Some(items) = value.as_array() {
                wrapped.push((key.clone(), items.clone()));
            }
        }
        if !wrapped.is_empty() {
            if let Some(views_map) = root.get_mut("views").and_then(Value::as_object_mut) {
                for (key, items) in wrapped {
                    let mut emitted = 0u32;
                    for raw in items {
                        let Some(node) = raw.as_object() else {
                            continue;
                        };
                        let Some(id) = node
                            .get("id")
                            .or_else(|| node.get("view_id"))
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .filter(|s| !s.trim().is_empty())
                        else {
                            continue;
                        };
                        views_map.entry(id).or_insert(raw);
                        emitted += 1;
                    }
                    views_map.remove(&key);
                    log.apply(
                        "normalize_views_wrapper_unwrap",
                        &format!("views.{key}"),
                        "array",
                        &format!("map[{emitted}]"),
                    );
                }
            }
        }
    }

    if let Some(views) = root.get_mut("views").and_then(Value::as_object_mut) {
        for (view_id, view) in views.iter_mut() {
            canonicalize_draft_node(view, &format!("views.{view_id}"), &query_order_expr, log);
        }
    }

    // Flat top-level `forms: [...]` are merged into the id-keyed `views` map
    // after the array->map / wrapper unwrap passes have canonicalized `views`.
    normalize_flat_forms_to_views(root, log);

    // The prompt dialect only permits ts_1/num_1/text_1, at most once per
    // entity. Models occasionally invent `num_2`/`text_2` slots (captured G21).
    // Such a value cannot deserialize and would reject the whole document; drop
    // the unsupported *hint* while keeping the field itself. Remapping onto an
    // existing slot would collide with Gate 1's uniqueness rule.
    if let Some(entities) = root
        .get_mut("schema")
        .and_then(|s| s.get_mut("entities"))
        .and_then(Value::as_object_mut)
    {
        for (entity_id, entity) in entities.iter_mut() {
            let Some(fields) = entity.get_mut("fields").and_then(Value::as_object_mut) else {
                continue;
            };
            for (field_name, field) in fields.iter_mut() {
                let Some(spec) = field.as_object_mut() else {
                    continue;
                };
                let Some(slot) = spec.get("index_slot").and_then(Value::as_str) else {
                    continue;
                };
                if !matches!(slot, "ts_1" | "num_1" | "text_1") {
                    let removed = spec.remove("index_slot").unwrap_or(Value::Null);
                    log.apply(
                        "normalize_drop_unknown_index_slot",
                        &format!("schema.entities.{entity_id}.fields.{field_name}.index_slot"),
                        &removed.to_string(),
                        "dropped_unsupported_slot",
                    );
                }
            }
        }
    }
}

/// Loose field-type vocabulary captured in the flat G21 dialect, mapped onto
/// canonical [`crate::ir::FieldType`] wire names (`text|number|timestamp|enum|bool`).
/// Unknown tokens are left as-is so the strict deserializer reports them rather
/// than the normalizer guessing at semantics.
fn normalize_flat_field_type(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "text" | "string" | "str" | "longtext" | "textarea" | "long_text" | "paragraph" => {
            Some("text")
        }
        "number" | "num" | "int" | "integer" | "float" | "decimal" | "double" | "rating"
        | "score" | "stars" => Some("number"),
        "timestamp" | "date" | "datetime" | "time" | "date_time" => Some("timestamp"),
        "enum" | "select" | "choice" | "option" | "picker" => Some("enum"),
        "bool" | "boolean" | "switch" | "toggle" => Some("bool"),
        // Relation/FK descriptors carry a scalar id in this IR (there is no
        // relation field type). Lower to text; target_entity/target_field and
        // display_field remain as ignored metadata on the spec.
        "relation" | "rel" | "reference" | "ref" | "link" | "foreign_key" | "foreignkey" => {
            Some("text")
        }
        _ => None,
    }
}

/// Nested friendly-dialect reshape for captured G21 drafts that already use the
/// canonical `meta` / `schema.entities` / `views` containers but emit the model's
/// natural UI vocabulary inside them: `meta.title` instead of `meta.name`, a
/// `schema.entities.*.fields` ARRAY instead of the id-keyed map, form `fields`
/// input descriptors instead of `children: [field_input]`, and mustache / `item`
/// row templates instead of an `item_template` node.
///
/// Every rewrite is a lossless reshape or reference resolution of content the
/// model already authored. It never invents a root `home` view, a list `data`
/// source/query, an action program, metric values, or `meta.island_id`; those
/// remain explicit Gate/serde errors with actionable guidance.
fn normalize_nested_g21_friendly_dialect(root: &mut Map<String, Value>, log: &mut RepairLog) {
    if let Some(meta) = root.get_mut("meta").and_then(Value::as_object_mut) {
        if !meta.contains_key("name") {
            if let Some(title) = meta
                .remove("title")
                .and_then(|v| v.as_str().map(str::to_string))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
            {
                meta.insert("name".to_string(), Value::String(title));
                log.apply("normalize_meta_title_alias", "meta.name", "title", "name");
            }
        }
    }

    normalize_nested_entity_fields_array(root, log);
    let insert_entity_by_action = collect_insert_entities(root);
    let entity_fields = collect_entity_field_keys(root);
    // Semantic list completion (`entity` -> `queries.<id>` binding and
    // schema fields -> `item_template` row) invents canonical bindings that
    // are only safe once the draft already carries a real `insert_record`
    // action program. For earlier deviations (the captured live wrapper with
    // no identity, or the flat draft with no action), leave list nodes in
    // their authored dialect so the first precise contract wall is reported
    // and the conservative committed repair profile is preserved.
    let list_completion_ready = root_has_insert_record_program(root);

    // `record_list` nodes bind an authored `entity` but omit the canonical
    // `queries.<id>` reference. Temporarily own the queries map so the view
    // lowering can append the minimal entity-listing query without aliasing
    // `root` while the views tree is mutated.
    let had_queries = root.contains_key("queries");
    let mut queries = root
        .remove("queries")
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    if let Some(views) = root.get_mut("views").and_then(Value::as_object_mut) {
        for (view_id, node) in views.iter_mut() {
            normalize_friendly_view_node(
                node,
                &format!("views.{view_id}"),
                &insert_entity_by_action,
                &mut queries,
                &entity_fields,
                list_completion_ready,
                log,
            );
        }
    }

    if had_queries || !queries.is_empty() {
        root.insert("queries".to_string(), Value::Object(queries));
    }
}

/// Maps each `insert_record` action id to the entity its step writes. Steps have
/// already been canonicalized to the internally-tagged `op` form by the time this
/// runs, so the lookup only needs `op` + `entity`.
fn collect_insert_entities(root: &Map<String, Value>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(actions) = root.get("actions").and_then(Value::as_object) else {
        return out;
    };
    for (action_id, action) in actions {
        let Some(steps) = action.get("steps").and_then(Value::as_array) else {
            continue;
        };
        for step in steps {
            let is_insert = step
                .get("op")
                .and_then(Value::as_str)
                .is_some_and(|op| op == "insert_record");
            if is_insert {
                if let Some(entity) = step.get("entity").and_then(Value::as_str) {
                    out.insert(action_id.clone(), entity.to_string());
                }
                break;
            }
        }
    }
    out
}

/// Whether the IR already contains at least one `insert_record` step, in
/// either the internally-tagged (`op: "insert_record"`) or friendly
/// externally-tagged (`{ "insert_record": { ... } }`) form. This is the
/// readiness signal that distinguishes a contract-complete friendly draft
/// (whose list binding may safely be completed) from a draft whose first
/// deviation is the missing action program (which must keep its conservative
/// diagnostics and repair profile).
fn root_has_insert_record_program(root: &Map<String, Value>) -> bool {
    let Some(actions) = root.get("actions").and_then(Value::as_object) else {
        return false;
    };
    for action in actions.values() {
        let Some(steps) = action.get("steps").and_then(Value::as_array) else {
            continue;
        };
        for step in steps {
            let canonical = step
                .get("op")
                .and_then(Value::as_str)
                .is_some_and(|op| op == "insert_record");
            let external = step.get("insert_record").is_some();
            if canonical || external {
                return true;
            }
        }
    }
    false
}

fn field_carrier_key(obj: &Map<String, Value>) -> Option<String> {
    ["key", "name", "field", "id"].iter().find_map(|k| {
        obj.get(*k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    })
}

fn option_values_to_strings(value: &Value) -> Vec<String> {
    let Some(items) = value.as_array() else {
        if let Some(s) = value.as_str() {
            return vec![s.to_string()];
        }
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            Value::String(s) => Some(s.clone()),
            Value::Object(o) => o
                .get("value")
                .or_else(|| o.get("label"))
                .and_then(Value::as_str)
                .map(str::to_string),
            other => Some(other.to_string()),
        })
        .collect()
}

/// Extracts `{value, label}` display labels from an enum options/choices array into a
/// `value -> label` map so `FieldSpec.enum_labels` retains authored display copy.
fn extract_option_labels(value: &Value) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::new();
    let Some(items) = value.as_array() else {
        return labels;
    };
    for item in items {
        let Some(o) = item.as_object() else {
            continue;
        };
        let Some(val) = o.get("value").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        let Some(lbl) = o.get("label").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if !val.is_empty() && !lbl.is_empty() {
            labels.insert(val.to_string(), lbl.to_string());
        }
    }
    labels
}

/// `schema.entities.<id>.fields` as an ARRAY of `{id|key,type,...}` (or bare
/// name strings) -> the id-keyed `FieldSpec` map `EntitySpec.fields` requires.
fn normalize_nested_entity_fields_array(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(entities) = root
        .get_mut("schema")
        .and_then(|s| s.get_mut("entities"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    for (entity_id, entity_val) in entities.iter_mut() {
        let Some(entity) = entity_val.as_object_mut() else {
            continue;
        };
        let Some(fields_val) = entity.remove("fields") else {
            continue;
        };
        let Some(arr) = fields_val.as_array() else {
            entity.insert("fields".to_string(), fields_val);
            continue;
        };
        let mut fields_map = Map::new();
        for raw in arr {
            let (key, spec) = match raw {
                Value::String(s) => {
                    let key = s.trim().to_string();
                    if key.is_empty() {
                        continue;
                    }
                    let mut spec = Map::new();
                    spec.insert("field_type".to_string(), Value::String("text".to_string()));
                    (key, spec)
                }
                Value::Object(obj) => {
                    let Some(key) = field_carrier_key(obj) else {
                        continue;
                    };
                    let mut spec = Map::new();
                    for (k, v) in obj {
                        if matches!(
                            k.as_str(),
                            "id" | "key" | "name" | "field" | "type" | "options"
                        ) {
                            continue;
                        }
                        spec.insert(k.clone(), v.clone());
                    }
                    let raw_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
                    if let Some(canon) = normalize_flat_field_type(raw_type) {
                        spec.insert("field_type".to_string(), Value::String(canon.to_string()));
                    } else if !raw_type.is_empty() {
                        spec.insert(
                            "field_type".to_string(),
                            Value::String(raw_type.to_string()),
                        );
                    }
                    if let Some(opts) = obj.get("options") {
                        let values = option_values_to_strings(opts);
                        if !values.is_empty() {
                            spec.insert(
                                "enum_values".to_string(),
                                Value::Array(values.into_iter().map(Value::String).collect()),
                            );
                        }
                        if !spec.contains_key("enum_labels") {
                            let labels = extract_option_labels(opts);
                            if !labels.is_empty() {
                                let map: Map<String, Value> = labels
                                    .into_iter()
                                    .map(|(k, v)| (k, Value::String(v)))
                                    .collect();
                                spec.insert("enum_labels".to_string(), Value::Object(map));
                            }
                        }
                    }
                    (key, spec)
                }
                _ => continue,
            };
            fields_map.insert(key, Value::Object(spec));
        }
        entity.insert("fields".to_string(), Value::Object(fields_map));
        log.apply(
            "normalize_entity_fields_array_to_map",
            &format!("schema.entities.{entity_id}.fields"),
            "array",
            "map",
        );
    }
}

fn normalize_friendly_view_node(
    node: &mut Value,
    path: &str,
    insert_entity_by_action: &BTreeMap<String, String>,
    queries: &mut Map<String, Value>,
    entity_fields: &BTreeMap<String, Vec<String>>,
    list_completion_ready: bool,
    log: &mut RepairLog,
) {
    let Some(obj) = node.as_object_mut() else {
        return;
    };
    let kind = obj
        .get("type")
        .or_else(|| obj.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    if kind == "form" {
        lower_friendly_form(obj, path, insert_entity_by_action, log);
    } else if kind == "metric_grid" {
        lower_friendly_metric_grid(obj, path, log);
    } else if kind == "list" || kind == "record_list" {
        // Runs for both the explicit `record_list` alias and a `list` node that
        // still carries the friendly `entity`/`fields` dialect. It is a no-op
        // for an already-canonical list. The semantic binding/row completion is
        // only applied to contract-ready drafts; otherwise the list is left in
        // its authored dialect (the committed canonical sibling pass may still
        // resolve explicit string `item_template` refs).
        if list_completion_ready {
            lower_record_list_dialect(obj, path, queries, entity_fields, log);
            lower_friendly_list(obj, path, log);
        }
    } else if kind == "text" && !obj.contains_key("content") {
        // Friendly UI dialect names the body field `text`; the canonical
        // `Text` view node requires `content`.
        if let Some(body) = obj.remove("text") {
            obj.insert("content".to_string(), body);
            log.apply("normalize_text_field_to_content", path, "text", "content");
        }
    }

    if let Some(children) = obj.get_mut("children").and_then(Value::as_array_mut) {
        for (idx, child) in children.iter_mut().enumerate() {
            normalize_friendly_view_node(
                child,
                &join_idx(&join_key(path, "children"), idx),
                insert_entity_by_action,
                queries,
                entity_fields,
                list_completion_ready,
                log,
            );
        }
    }
}

fn lower_friendly_form(
    obj: &mut Map<String, Value>,
    path: &str,
    insert_entity_by_action: &BTreeMap<String, String>,
    log: &mut RepairLog,
) {
    let submit_action = obj
        .get("submit_action")
        .and_then(Value::as_str)
        .map(str::to_string);

    if !obj.contains_key("entity") {
        if let Some(entity) = submit_action
            .as_ref()
            .and_then(|sa| insert_entity_by_action.get(sa))
        {
            obj.insert("entity".to_string(), Value::String(entity.clone()));
            log.apply(
                "normalize_form_entity_from_action",
                &join_key(path, "entity"),
                "action.insert.entity",
                "entity",
            );
        }
    }

    if !obj.contains_key("mode") {
        // A form without an explicit mode defaults to create unless it binds an
        // existing record. The insert-action mapping keeps the more specific
        // repair code for drafts that already prove insert intent.
        let mode = if obj
            .get("record_id")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
        {
            "edit"
        } else {
            "create"
        };
        let code = if submit_action
            .as_ref()
            .is_some_and(|sa| insert_entity_by_action.contains_key(sa))
        {
            "normalize_form_mode_create_from_insert"
        } else {
            "normalize_form_mode_default"
        };
        log.apply(code, &join_key(path, "mode"), "missing", mode);
        obj.insert("mode".to_string(), Value::String(mode.to_string()));
    }

    // `fields: [{id|key,label,type,...}]` (or string names) -> canonical
    // `children: [{id,type:"field_input",field,label,placeholder?}]`.
    if obj.get("fields").is_some_and(Value::is_array) {
        let fields_val = obj.remove("fields").unwrap_or(Value::Null);
        if let Some(arr) = fields_val.as_array() {
            if !obj.contains_key("children") {
                let mut children = Vec::new();
                for raw in arr {
                    let (key, label, placeholder, input_style, role) = match raw {
                        Value::String(s) => {
                            let key = s.trim().to_string();
                            if key.is_empty() {
                                continue;
                            }
                            (key.clone(), key, None, None, None)
                        }
                        Value::Object(o) => {
                            let Some(key) = field_carrier_key(o) else {
                                continue;
                            };
                            let label = o
                                .get("label")
                                .or_else(|| o.get("title"))
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .unwrap_or_else(|| key.clone());
                            let placeholder = o
                                .get("placeholder")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            let input_style = o
                                .get("input_style")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string);
                            let role = o
                                .get("role")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string);
                            (key, label, placeholder, input_style, role)
                        }
                        _ => continue,
                    };
                    let mut kid = Map::new();
                    kid.insert("id".to_string(), Value::String(format!("input_{key}")));
                    kid.insert("type".to_string(), Value::String("field_input".to_string()));
                    kid.insert("field".to_string(), Value::String(key));
                    kid.insert("label".to_string(), Value::String(label));
                    if let Some(placeholder) = placeholder {
                        kid.insert("placeholder".to_string(), Value::String(placeholder));
                    }
                    if let Some(input_style) = input_style {
                        kid.insert("input_style".to_string(), Value::String(input_style));
                    }
                    if let Some(role) = role {
                        kid.insert("role".to_string(), Value::String(role));
                    }
                    children.push(Value::Object(kid));
                }
                obj.insert("children".to_string(), Value::Array(children));
                log.apply(
                    "normalize_form_fields_to_children",
                    path,
                    "fields[]",
                    "children[field_input]",
                );
            }
        }
    }
}

/// Lower the compact `metric_grid: { metrics: [{ label, query, value?, format? }] }`
/// dialect to the canonical `metric_grid` container whose `children` are
/// `metric_card` nodes. A `query` id compiles to the aggregate scalar binding
/// `{{queries.<id>.value}}` (the canonical `aggregate: { value: ... }` shape).
/// The IR has no currency/format field on metric cards, so the presentation
/// hint is not carried; the numeric value itself is preserved.
fn lower_friendly_metric_grid(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    if obj.contains_key("children") {
        return;
    }
    let Some(metrics_val) = obj.get("metrics").cloned() else {
        return;
    };
    let Some(items) = metrics_val.as_array() else {
        return;
    };
    let grid_id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("metric_grid");
    let mut children: Vec<Value> = Vec::with_capacity(items.len());
    let mut seq = 0u32;
    for raw in items {
        let Some(metric) = raw.as_object() else {
            continue;
        };
        let label = metric
            .get("label")
            .or_else(|| metric.get("title"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("指标")
            .to_string();
        let query_id = metric
            .get("query")
            .or_else(|| metric.get("query_id"))
            .or_else(|| metric.get("data"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let value = metric
            .get("value")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| query_id.map(|q| format!("{{{{queries.{q}.value}}}}")))
            .unwrap_or_else(|| "0".to_string());
        seq += 1;
        let id = metric
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("{grid_id}_card_{seq}"));
        let mut card = Map::new();
        card.insert("id".to_string(), Value::String(id));
        card.insert("type".to_string(), Value::String("metric_card".to_string()));
        card.insert("label".to_string(), Value::String(label));
        card.insert("value".to_string(), Value::String(value));
        if let Some(subtitle) = metric.get("subtitle").and_then(Value::as_str) {
            if !subtitle.trim().is_empty() {
                card.insert("subtitle".to_string(), Value::String(subtitle.to_string()));
            }
        }
        children.push(Value::Object(card));
    }
    if children.is_empty() {
        return;
    }
    obj.insert("children".to_string(), Value::Array(children));
    obj.remove("metrics");
    log.apply(
        "normalize_metric_grid_metrics_to_cards",
        path,
        "metrics[]",
        "children[metric_card]",
    );
}

/// Lower the friendly `record_list` dialect
/// (`{type:"record_list", entity, fields:[...], title?}`) to a canonical
/// `list`.
///
/// `record_list.entity` is an explicit declaration of the records the list
/// renders, so binding it to a minimal `queries.<id> = { entity }` is a
/// lossless reference compilation: no filter/aggregate/compute is invented.
/// Authored `fields` become a `record_row` template (first field = title, the
/// rest joined into subtitle); a required `empty_state` gets a generic title
/// only when the author omitted one.
fn lower_record_list_dialect(
    obj: &mut Map<String, Value>,
    path: &str,
    queries: &mut Map<String, Value>,
    entity_fields: &BTreeMap<String, Vec<String>>,
    log: &mut RepairLog,
) {
    if obj.get("type").and_then(Value::as_str) == Some("record_list") {
        obj.insert("type".to_string(), Value::String("list".to_string()));
        log.apply(
            "normalize_record_list_kind_to_list",
            &join_key(path, "type"),
            "record_list",
            "list",
        );
    }

    // Resolve the authored entity. The dedicated `entity` key wins; otherwise a
    // bare `data` token names the entity directly (e.g. `data: "book"`). A
    // canonical `queries.<id>` ref is already bound.
    let bound_qid = obj
        .get("data")
        .and_then(Value::as_str)
        .map(str::trim)
        .and_then(|d| d.strip_prefix("queries."))
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_string);
    let already_bound = bound_qid.is_some();
    let mut entity = obj
        .get("entity")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            obj.get("data")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.starts_with("queries."))
                .map(str::to_string)
        });
    if !already_bound {
        if let Some(entity) = entity.as_ref() {
            let qid = ensure_entity_list_query(queries, entity);
            obj.insert("data".to_string(), Value::String(format!("queries.{qid}")));
            obj.remove("entity");
            log.apply(
                "normalize_record_list_entity_to_query",
                &join_key(path, "data"),
                &format!("entity:{entity}"),
                &format!("queries.{qid}"),
            );
        }
    } else if entity.is_none() {
        // Bound to an existing query: recover its entity so a missing column
        // list can still fall back to the schema fields.
        if let Some(qid) = bound_qid.as_ref() {
            if let Some(e) = queries
                .get(qid)
                .and_then(|q| q.get("entity"))
                .and_then(Value::as_str)
            {
                entity = Some(e.to_string());
            }
        }
    }

    // Authored display columns -> a canonical record_row template.
    if !obj.contains_key("item_template") && !obj.contains_key("item") {
        let mut fields = extract_record_list_fields(obj);
        let mut field_source = "fields";
        if fields.is_empty() {
            // The list names an entity but omits columns; resolve them from the
            // same IR's `schema.entities.<entity>.fields`. This is reference
            // completion (the generated detail query exposes exactly these
            // columns), not a fabricated projection.
            if let Some(entity) = entity.as_deref() {
                if let Some(keys) = entity_fields.get(entity) {
                    if !keys.is_empty() {
                        fields = keys.clone();
                        field_source = "schema.fields";
                    }
                }
            }
        }
        if !fields.is_empty() {
            // Item109 P1-1 live run: a fixed "list" fallback made every
            // id-less list mint the same `list_row`; omit the semantic id when
            // the list has no real id so the shared filler assigns a unique
            // auto_record_row_N instead (avoids Gate1 duplicate_node_id).
            let explicit_list_id = obj
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string);
            let mut row = Map::new();
            if let Some(list_id) = &explicit_list_id {
                row.insert("id".to_string(), Value::String(format!("{list_id}_row")));
            }
            row.insert("type".to_string(), Value::String("record_row".to_string()));
            row.insert(
                "title".to_string(),
                Value::String(format!("{{{{item.{}}}}}", fields[0])),
            );
            if fields.len() > 1 {
                let subtitle = fields[1..]
                    .iter()
                    .map(|f| format!("{{{{item.{f}}}}}"))
                    .collect::<Vec<_>>()
                    .join(" · ");
                row.insert("subtitle".to_string(), Value::String(subtitle));
            }
            obj.insert("item_template".to_string(), Value::Object(row));
            obj.remove("fields");
            log.apply(
                if field_source == "schema.fields" {
                    "normalize_record_list_schema_fields_to_row"
                } else {
                    "normalize_record_list_fields_to_row"
                },
                &join_key(path, "fields"),
                field_source,
                "item_template.record_row",
            );
        }
    }

    // Required empty_state: fill a generic title only when the author omitted
    // both `empty_state` and the `empty` shorthand.
    if !obj.contains_key("empty_state") && !obj.contains_key("empty") {
        obj.insert("empty".to_string(), Value::String("暂无记录".to_string()));
        log.apply(
            "normalize_record_list_empty_state_default",
            &join_key(path, "empty_state"),
            "missing",
            "empty_state.title",
        );
    }
}

/// Reuse an existing detail listing query for `entity`, or insert a minimal
/// `{ entity }` query (no filter/aggregate/compute) and return its id.
fn ensure_entity_list_query(queries: &mut Map<String, Value>, entity: &str) -> String {
    for (qid, qspec) in queries.iter() {
        if qspec.get("entity").and_then(Value::as_str) != Some(entity) {
            continue;
        }
        let is_detail = qspec.as_object().is_some_and(|o| {
            let has_group = o
                .get("group_by")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            let has_filter = o
                .get("filter")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty());
            let agg_empty = o
                .get("aggregate")
                .and_then(Value::as_object)
                .is_none_or(|m| m.is_empty());
            let compute_empty = o
                .get("compute")
                .and_then(Value::as_object)
                .is_none_or(|m| m.is_empty());
            !has_group && !has_filter && agg_empty && compute_empty
        });
        if is_detail {
            return qid.clone();
        }
    }

    let base = sanitize_query_id(&format!("{entity}_list"));
    let mut qid = base.clone();
    let mut suffix = 2u32;
    while queries.contains_key(&qid) {
        qid = format!("{base}_{suffix}");
        suffix += 1;
    }
    let mut spec = Map::new();
    spec.insert("entity".to_string(), Value::String(entity.to_string()));
    queries.insert(qid.clone(), Value::Object(spec));
    qid
}

fn extract_record_list_fields(obj: &Map<String, Value>) -> Vec<String> {
    let Some(arr) = obj.get("fields").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for raw in arr {
        let key = match raw {
            Value::String(s) => Some(s.trim().to_string()),
            Value::Object(o) => field_carrier_key(o),
            _ => None,
        };
        if let Some(k) = key {
            if !k.is_empty() && !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

/// Ordered display columns for each entity declared in `schema.entities`.
/// Accepts both the authored fields array and the normalized fields map. Map
/// iteration is alphabetical without `preserve_order`, so a title-like key is
/// promoted to the front to keep the synthesized row title meaningful.
fn collect_entity_field_keys(root: &Map<String, Value>) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let Some(entities) = root
        .get("schema")
        .and_then(|s| s.get("entities"))
        .and_then(Value::as_object)
    else {
        return out;
    };
    for (entity_id, entity_val) in entities {
        let Some(fields) = entity_val.get("fields") else {
            continue;
        };
        let mut keys = Vec::new();
        match fields {
            Value::Object(map) => {
                for key in map.keys() {
                    if !key.is_empty() && !keys.contains(key) {
                        keys.push(key.clone());
                    }
                }
            }
            Value::Array(arr) => {
                for raw in arr {
                    let key = match raw {
                        Value::String(s) => Some(s.trim().to_string()),
                        Value::Object(o) => field_carrier_key(o),
                        _ => None,
                    };
                    if let Some(key) = key {
                        if !key.is_empty() && !keys.contains(&key) {
                            keys.push(key);
                        }
                    }
                }
            }
            _ => {}
        }
        if keys.is_empty() {
            continue;
        }
        let primary_rank = |key: &str| -> u8 {
            match key {
                "title" => 0,
                "name" => 1,
                "subject" => 2,
                "headline" => 3,
                "label" => 4,
                "summary" => 5,
                _ => 9,
            }
        };
        let best = keys
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| primary_rank(a).cmp(&primary_rank(b)))
            .map(|(idx, _)| idx);
        if let Some(idx) = best {
            if primary_rank(&keys[idx]) < 9 {
                let primary = keys.remove(idx);
                keys.insert(0, primary);
            }
        }
        out.insert(entity_id.clone(), keys);
    }
    out
}

/// Normalize an authored query id to Gate-1's `[a-z][a-z0-9_]{1,47}` rule.
fn sanitize_query_id(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' {
            out.push(ch);
        } else if ch.is_ascii_uppercase() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    while out.contains("__") {
        out = out.replace("__", "_");
    }
    let trimmed = out.trim_matches('_').to_string();
    let mut out = if trimmed.is_empty()
        || !trimmed
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase())
    {
        format!("q_{trimmed}")
    } else {
        trimmed
    };
    if out.len() > 48 {
        out.truncate(48);
        while out.ends_with('_') {
            out.pop();
        }
    }
    if out.len() < 2 {
        out.push('q');
    }
    out
}

fn lower_friendly_list(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    // Item109 P1-1 live run: semantic child ids (`<list>_row`/`<list>_empty`)
    // are only unique when the list carries a real id. The old `"list"`
    // fallback made two id-less lists collide on `list_empty`/`list_row` and
    // fail Gate1 duplicate_node_id. Without an explicit id we omit the
    // semantic id and let the shared node-id filler assign a unique auto id.
    let explicit_list_id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string);

    // `item_template` as a mustache string, or an `item` content object, becomes
    // the required `item_template: ViewNode` (a record_row). A *string*
    // `item_template` is intentionally left untouched here: the canonical list
    // pass resolves it as a sibling-child reference when it names one (and
    // otherwise preserves the ref per the committed normalization contract).
    let mut row: Option<Map<String, Value>> = None;
    // The `item` content-object dialect lowers to a record_row only when no
    // explicit `item_template` is present. A string ref is deferred to the
    // sibling-resolution pass above.
    if !obj.contains_key("item_template") {
        if let Some(item) = obj.remove("item") {
            if let Some(item_obj) = item.as_object() {
                let mut r = Map::new();
                if let Some(list_id) = &explicit_list_id {
                    r.insert("id".to_string(), Value::String(format!("{list_id}_row")));
                }
                r.insert("type".to_string(), Value::String("record_row".to_string()));
                for k in ["title", "subtitle", "trailing", "badge", "tone", "progress"] {
                    if let Some(v) = item_obj.get(k) {
                        r.insert(k.to_string(), v.clone());
                    }
                }
                if !r.contains_key("title") {
                    let fallback = item_obj
                        .get("label")
                        .or_else(|| item_obj.get("name"))
                        .cloned()
                        .unwrap_or(Value::String(String::new()));
                    r.insert("title".to_string(), fallback);
                }
                row = Some(r);
                log.apply(
                    "normalize_list_item_object_to_template",
                    &join_key(path, "item"),
                    "object",
                    "item_template.record_row",
                );
            }
        }
    }
    if let Some(r) = row {
        obj.insert("item_template".to_string(), Value::Object(r));
    }
    // An `item_template` that is already an object but omits the internally
    // tagged `type` is a record_row content dialect (`{title,subtitle,badge}`).
    if let Some(tpl) = obj.get_mut("item_template").and_then(Value::as_object_mut) {
        if !tpl.contains_key("type") {
            tpl.insert("type".to_string(), Value::String("record_row".to_string()));
            if !tpl.contains_key("id") {
                if let Some(list_id) = &explicit_list_id {
                    tpl.insert("id".to_string(), Value::String(format!("{list_id}_row")));
                }
            }
        }
    }

    // `empty_state` needs the internally-tagged `type`; a bare `empty` string or
    // a `{title,description}` dialect object is folded into an empty_state node.
    let empty_val = obj.remove("empty_state").or_else(|| obj.remove("empty"));
    if let Some(empty_val) = empty_val {
        let mut dialect_changed = false;
        match empty_val {
            Value::String(s) => {
                dialect_changed = true;
                let mut es = Map::new();
                if let Some(list_id) = &explicit_list_id {
                    es.insert("id".to_string(), Value::String(format!("{list_id}_empty")));
                }
                es.insert("type".to_string(), Value::String("empty_state".to_string()));
                es.insert("title".to_string(), Value::String(s));
                obj.insert("empty_state".to_string(), Value::Object(es));
            }
            Value::Object(mut es) => {
                if !es.contains_key("type") {
                    dialect_changed = true;
                    es.insert("type".to_string(), Value::String("empty_state".to_string()));
                }
                // Friendly dialect names the empty-state sentence `text`
                // (sometimes `message`/`copy`); canonical EmptyState requires
                // `title`, so fold the sentence into it.
                if !es.contains_key("title") {
                    if let Some(sentence) = es
                        .remove("text")
                        .or_else(|| es.remove("message"))
                        .or_else(|| es.remove("copy"))
                    {
                        dialect_changed = true;
                        es.insert("title".to_string(), sentence);
                    }
                }
                if !es.contains_key("subtitle") {
                    if let Some(desc) = es.remove("description") {
                        dialect_changed = true;
                        es.insert("subtitle".to_string(), desc);
                    }
                }
                if !es.contains_key("id") {
                    if let Some(list_id) = &explicit_list_id {
                        dialect_changed = true;
                        es.insert("id".to_string(), Value::String(format!("{list_id}_empty")));
                    }
                    // No explicit list id: leave id absent so the shared
                    // filler assigns a unique auto_empty_state_N.
                }
                obj.insert("empty_state".to_string(), Value::Object(es));
            }
            _ => {}
        }
        if dialect_changed {
            log.apply(
                "normalize_list_empty_state_dialect",
                &join_key(path, "empty_state"),
                "dialect",
                "empty_state",
            );
        }
    }
}

/// Reshape the captured G21 "flat spec" dialect's *identity and schema* sections
/// into the canonical `meta` / `schema.entities` shape.
///
/// Captured shape (the model's first `create_island` call):
/// `{ id, name, icon, entities: [{ id, name, fields: [{ key, type, ... }] }], ... }`.
///
/// This is a lossless structural alias only. It never synthesizes actions, form
/// submit programs, or list `item_template`s; those remain the model's
/// responsibility under Gates 2/3 and the caller returns an actionable error.
/// Returns `true` when flat-dialect markers were present.
fn normalize_flat_spec_dialect(root: &mut Map<String, Value>, log: &mut RepairLog) -> bool {
    let has_flat_entities = root.get("entities").and_then(Value::as_array).is_some();
    let has_flat_forms = root.get("forms").and_then(Value::as_array).is_some();
    let has_flat_identity = root
        .get("id")
        .and_then(Value::as_str)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
        && root.get("meta").is_none();
    if !has_flat_entities && !has_flat_forms && !has_flat_identity {
        return false;
    }

    // 1) Root identity scalars -> meta. `island_id` is the storage primary key
    //    and is only copied from authored input, never minted.
    if root.get("meta").is_none() {
        let mut meta = Map::new();
        let island_id = root
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(id) = island_id {
            meta.insert("island_id".to_string(), Value::String(id));
        }
        let name = root
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                meta.get("island_id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        if let Some(name) = name {
            meta.insert("name".to_string(), Value::String(name));
        }
        match root.get("icon") {
            Some(icon) if icon.is_string() && !icon.as_str().unwrap_or("").trim().is_empty() => {
                meta.insert("icon".to_string(), icon.clone());
            }
            _ => {
                meta.insert("icon".to_string(), Value::String("sparkles".to_string()));
                log.apply("normalize_meta_default", "meta.icon", "missing", "sparkles");
            }
        }
        if !meta.contains_key("accent") {
            meta.insert("accent".to_string(), Value::String("blue".to_string()));
            log.apply("normalize_meta_default", "meta.accent", "missing", "blue");
        }
        if let Some(desc) = root.get("description").filter(|v| v.is_string()) {
            meta.insert("description".to_string(), desc.clone());
        }
        root.insert("meta".to_string(), Value::Object(meta));
        log.apply(
            "normalize_flat_root_identity_to_meta",
            "meta",
            "root_id_name_icon",
            "meta",
        );
        // Single identity source: remove the moved root scalars.
        root.remove("id");
        root.remove("name");
        root.remove("icon");
        root.remove("description");
    }

    // 2) `entities: [{ id|name, fields: [{ key|name, type, ... }] }]` ->
    //    `schema.entities: { <id>: { label?, fields: { <key>: { field_type,... } } } }`.
    if let Some(entities_val) = root.remove("entities") {
        if let Some(items) = entities_val.as_array() {
            let mut entities_map = Map::new();
            let mut entity_count = 0u32;
            for raw_entity in items {
                let Some(eobj) = raw_entity.as_object() else {
                    continue;
                };
                let Some(eid) = eobj
                    .get("id")
                    .or_else(|| eobj.get("entity_id"))
                    .or_else(|| eobj.get("key"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let mut entity = Map::new();
                if let Some(label) = eobj
                    .get("name")
                    .or_else(|| eobj.get("label"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    entity.insert("label".to_string(), Value::String(label.to_string()));
                }
                let mut fields_map = Map::new();
                // Real models emit entity fields either as the flat-spec
                // ARRAY of descriptors or as an id-keyed MAP (the canonical
                // container shape). Normalize both into descriptors carrying
                // their key so the shared conversion below is lossless.
                let fields_descriptors: Vec<Value> = match eobj.get("fields") {
                    Some(Value::Array(items)) => items.clone(),
                    Some(Value::Object(map)) => map
                        .iter()
                        .map(|(k, v)| {
                            let mut obj = v.as_object().cloned().unwrap_or_default();
                            obj.entry("key").or_insert_with(|| Value::String(k.clone()));
                            Value::Object(obj)
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                {
                    for raw_field in &fields_descriptors {
                        let Some(fobj) = raw_field.as_object() else {
                            continue;
                        };
                        let Some(fkey) = fobj
                            .get("key")
                            .or_else(|| fobj.get("name"))
                            .or_else(|| fobj.get("field"))
                            .or_else(|| fobj.get("id"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        else {
                            continue;
                        };
                        let mut field = Map::new();
                        for (k, v) in fobj {
                            // Key carriers and dialect aliases are emitted in
                            // canonical form below; everything else is preserved.
                            if matches!(k.as_str(), "key" | "name" | "field" | "type" | "options") {
                                continue;
                            }
                            field.insert(k.clone(), v.clone());
                        }
                        let raw_type = fobj.get("type").and_then(Value::as_str).unwrap_or("");
                        if let Some(canon) = normalize_flat_field_type(raw_type) {
                            field
                                .insert("field_type".to_string(), Value::String(canon.to_string()));
                            if !raw_type.trim().eq_ignore_ascii_case(canon) {
                                log.apply(
                                    "normalize_flat_field_type_alias",
                                    &format!("schema.entities.{eid}.fields.{fkey}.field_type"),
                                    raw_type.trim(),
                                    canon,
                                );
                            }
                        } else if !raw_type.is_empty() {
                            field.insert(
                                "field_type".to_string(),
                                Value::String(raw_type.to_string()),
                            );
                        }
                        if !field.contains_key("enum_values") {
                            if let Some(opts) =
                                fobj.get("options").or_else(|| fobj.get("enum_values"))
                            {
                                field.insert("enum_values".to_string(), opts.clone());
                            }
                        }
                        fields_map.insert(fkey.to_string(), Value::Object(field));
                    }
                }
                entity.insert("fields".to_string(), Value::Object(fields_map));
                entities_map.insert(eid.to_string(), Value::Object(entity));
                entity_count += 1;
            }
            if entity_count > 0 {
                let schema_obj = root
                    .entry("schema")
                    .or_insert_with(|| Value::Object(Map::new()));
                let schema_map = schema_obj.as_object_mut().expect("schema is an object");
                let entities_obj = schema_map
                    .entry("entities")
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(existing) = entities_obj.as_object_mut() {
                    for (k, v) in entities_map {
                        existing.entry(k).or_insert(v);
                    }
                }
                log.apply(
                    "normalize_flat_entities_list_to_schema_map",
                    "schema.entities",
                    "entities[]",
                    &format!("map[{entity_count}]"),
                );
            }
        }
    }

    true
}

/// Merge the flat top-level `forms: [{ id, type:"create", submit, ... }]` list
/// into the canonical id-keyed `views` map as `form` nodes. Only dialect keys
/// are aliased (`type:"create"` -> `mode:"create"`, `submit` ->
/// `submit_label`); the required `submit_action` and its action program are
/// never invented here.
fn normalize_flat_forms_to_views(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(forms_val) = root.remove("forms") else {
        return;
    };
    let Some(items) = forms_val.as_array() else {
        return;
    };
    if !root.contains_key("views") {
        root.insert("views".to_string(), Value::Object(Map::new()));
    }
    let Some(views) = root.get_mut("views").and_then(Value::as_object_mut) else {
        return;
    };
    let mut count = 0u32;
    for raw in items {
        let Some(fobj) = raw.as_object() else {
            continue;
        };
        let Some(fid) = fobj
            .get("id")
            .or_else(|| fobj.get("form_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let mut node = fobj.clone();
        let dialect_type = node
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !node.contains_key("mode") {
            let mode = match dialect_type.trim().to_ascii_lowercase().as_str() {
                "create" | "new" | "add" => Some("create"),
                "edit" | "update" => Some("edit"),
                _ => None,
            };
            if let Some(mode) = mode {
                node.insert("mode".to_string(), Value::String(mode.to_string()));
                log.apply(
                    "normalize_flat_form_type_to_mode",
                    &format!("views.{fid}.mode"),
                    "type",
                    mode,
                );
            }
        }
        node.insert("type".to_string(), Value::String("form".to_string()));
        if !node.contains_key("submit_label") {
            if let Some(submit) = node.get("submit").or_else(|| node.get("submit_text")) {
                node.insert("submit_label".to_string(), submit.clone());
                log.apply(
                    "normalize_flat_form_submit_to_label",
                    &format!("views.{fid}.submit_label"),
                    "submit",
                    "submit_label",
                );
            }
        }
        views.entry(fid.to_string()).or_insert(Value::Object(node));
        count += 1;
    }
    if count > 0 {
        log.apply(
            "normalize_flat_forms_list_to_views",
            "views",
            "forms[]",
            &format!("map[{count}]"),
        );
    }
}

/// Node-level aliases applied recursively inside a draft island document.
fn canonicalize_draft_node(
    node: &mut Value,
    path: &str,
    query_order_expr: &BTreeMap<String, String>,
    log: &mut RepairLog,
) {
    let Some(obj) = node.as_object_mut() else {
        return;
    };
    let kind = obj
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // `label` is a common draft alias for the required `title` on nodes whose
    // canonical shape carries a title. metric_card deliberately excluded: its
    // required `label` is genuinely distinct from the absent `value`.
    const TITLE_ALIAS_KINDS: &[&str] = &[
        "page",
        "section",
        "timeline",
        "empty_state",
        "record_row",
        "chart",
        "cover_shelf",
        "kanban_board",
        "heatmap_grid",
        "stamp_grid",
        "image_pinboard",
        "random_picker",
    ];
    if TITLE_ALIAS_KINDS.contains(&kind.as_str()) && !obj.contains_key("title") {
        if let Some(label) = obj
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            obj.insert("title".to_string(), Value::String(label.to_string()));
            log.apply(
                "normalize_node_label_to_title",
                &format!("{path}.title"),
                "label",
                "title",
            );
        }
    }

    // Bare query reference -> canonical `data: "queries.<id>"`.
    if !obj.contains_key("data") {
        if let Some(qid) = obj
            .get("query")
            .or_else(|| obj.get("query_id"))
            .or_else(|| obj.get("query_ref"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let qid = qid.to_string();
            let data_ref = if qid.starts_with("queries.") {
                qid.clone()
            } else {
                format!("queries.{qid}")
            };
            obj.insert("data".to_string(), Value::String(data_ref.clone()));
            log.apply(
                "normalize_node_query_to_data",
                &format!("{path}.data"),
                "query",
                "queries.<id>",
            );
            if kind == "timeline"
                && !obj.contains_key("date_field")
                && !obj.contains_key("dateField")
            {
                if let Some(expr) = query_order_expr.get(qid.as_str()) {
                    obj.insert("date_field".to_string(), Value::String(expr.clone()));
                    log.apply(
                        "normalize_timeline_date_field_inferred",
                        &format!("{path}.date_field"),
                        "query.order_by",
                        expr,
                    );
                }
            }
        }
    }

    // Recurse into nested node containers.
    for container_key in ["children", "toolbar"] {
        if let Some(items) = obj.get_mut(container_key).and_then(Value::as_array_mut) {
            for (idx, child) in items.iter_mut().enumerate() {
                canonicalize_draft_node(
                    child,
                    &format!("{path}.{container_key}[{idx}]"),
                    query_order_expr,
                    log,
                );
            }
        }
    }
    if let Some(empty_state) = obj.get_mut("empty_state") {
        canonicalize_draft_node(
            empty_state,
            &format!("{path}.empty_state"),
            query_order_expr,
            log,
        );
    }
}

fn normalize_top_level_shape_output(root: &mut Map<String, Value>, log: &mut RepairLog) {
    if let Some(kind_str) = root.get("kind").and_then(Value::as_str).map(str::to_owned) {
        let normalized_kind = match collapse(&kind_str).as_str() {
            "createisland" => Some("create_island"),
            "patch" | "patchisland" | "patchbundle" => Some("patch"),
            "unsupported" | "unsupportedcapability" | "notsupported" => Some("unsupported"),
            _ => None,
        };
        if let Some(k) = normalized_kind {
            if k != kind_str
                && log.apply(
                    "normalize_enum_value",
                    "kind",
                    "enum_variant",
                    "canonical_enum_variant",
                )
            {
                root.insert("kind".to_string(), Value::String(k.to_string()));
            }
        }
    }

    const CREATE_ALIASES: &[&str] = &[
        "ir",
        "island",
        "island_ir",
        "create_island",
        "result",
        "output",
        "response",
        "shape_output",
    ];
    const PATCH_ALIASES: &[&str] = &[
        "bundle",
        "patch",
        "patch_bundle",
        "result",
        "output",
        "response",
        "shape_output",
    ];

    let kind_opt = root.get("kind").and_then(Value::as_str).map(str::to_owned);
    match kind_opt.as_deref() {
        Some("unsupported") => {
            normalize_unsupported_capability(root, log);
            return;
        }
        Some("create_island") if !root.contains_key("views") && !root.contains_key("meta") => {
            unwrap_alias_object(root, CREATE_ALIASES, log);
        }
        Some("patch") if !root.contains_key("ops") => {
            unwrap_alias_object(root, PATCH_ALIASES, log);
        }
        None => {
            let mut unwrapped = false;
            for alias in CREATE_ALIASES {
                if let Some(Value::Object(inner)) = root.get(*alias).cloned() {
                    if (inner.contains_key("meta")
                        || inner.contains_key("views")
                        || inner.contains_key("schema"))
                        && log.apply("unwrap_envelope", alias, "wrapped_object", "flat_object")
                    {
                        root.remove(*alias);
                        for (k, v) in inner {
                            root.entry(k).or_insert(v);
                        }
                        root.insert(
                            "kind".to_string(),
                            Value::String("create_island".to_string()),
                        );
                        unwrapped = true;
                        break;
                    }
                }
            }
            if !unwrapped {
                for alias in PATCH_ALIASES {
                    if let Some(Value::Object(inner)) = root.get(*alias).cloned() {
                        if inner.contains_key("ops")
                            && log.apply("unwrap_envelope", alias, "wrapped_object", "flat_object")
                        {
                            root.remove(*alias);
                            for (k, v) in inner {
                                root.entry(k).or_insert(v);
                            }
                            root.insert("kind".to_string(), Value::String("patch".to_string()));
                            unwrapped = true;
                            break;
                        }
                    }
                }
            }
            if !unwrapped {
                if root.contains_key("meta") && root.contains_key("views") {
                    if log.apply("unwrap_envelope", "kind", "missing", "create_island") {
                        root.insert(
                            "kind".to_string(),
                            Value::String("create_island".to_string()),
                        );
                    }
                } else if root.get("ops").is_some_and(Value::is_array)
                    && log.apply("unwrap_envelope", "kind", "missing", "patch")
                {
                    root.entry("summary".to_string())
                        .or_insert_with(|| Value::String("自动应用结构修改".to_string()));
                    root.insert("kind".to_string(), Value::String("patch".to_string()));
                }
            }
        }
        _ => {}
    }

    normalize_optional_degradation_note(root, log);
}

/// Normalizes and sanitizes optional 1-line `degradation_note` on `patch` / `create_island`.
fn normalize_optional_degradation_note(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(raw_val) = root.get("degradation_note").cloned() else {
        return;
    };
    let cleaned = raw_val
        .as_str()
        .and_then(|s| sanitize_user_copy(s, MAX_DEGRADATION_NOTE_CHARS));
    match cleaned {
        Some(note) => {
            if raw_val.as_str() != Some(note.as_str()) {
                log.apply(
                    "sanitize_degradation_note",
                    "degradation_note",
                    "raw_note",
                    "sanitized_note",
                );
                root.insert("degradation_note".to_string(), Value::String(note));
            }
        }
        None => {
            log.apply(
                "drop_empty_degradation_note",
                "degradation_note",
                "invalid_or_empty",
                "removed",
            );
            root.remove("degradation_note");
        }
    }
}

/// Normalizes `kind: "unsupported"` payloads: sanitizes/truncates `reason`, preserves up to 3
/// non-empty `{label, prompt}` alternatives (sanitized and bounded), and strips stray keys.
fn normalize_unsupported_capability(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let raw_reason = root
        .get("reason")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let reason = raw_reason
        .as_deref()
        .and_then(|s| sanitize_user_copy(s, MAX_UNSUPPORTED_REASON_CHARS))
        .unwrap_or_else(|| DEFAULT_UNSUPPORTED_REASON.to_string());
    if raw_reason.as_deref() != Some(reason.as_str()) {
        log.apply(
            "sanitize_unsupported_reason",
            "reason",
            "raw_reason",
            "sanitized_reason",
        );
    }

    let raw_alts = root.get("alternatives").and_then(Value::as_array).cloned();
    let mut normalized_alts: Vec<Value> = Vec::new();
    let mut alts_changed = raw_alts.is_none() && root.contains_key("alternatives");
    if let Some(items) = raw_alts {
        let orig_len = items.len();
        for item in items {
            if normalized_alts.len() >= MAX_UNSUPPORTED_ALTERNATIVES {
                alts_changed = true;
                break;
            }
            let Some(obj) = item.as_object() else {
                alts_changed = true;
                continue;
            };
            let raw_label = obj.get("label").and_then(Value::as_str);
            let raw_prompt = obj.get("prompt").and_then(Value::as_str);
            let (Some(label), Some(prompt)) = (
                raw_label.and_then(|s| sanitize_user_copy(s, MAX_UNSUPPORTED_ALT_LABEL_CHARS)),
                raw_prompt.and_then(|s| sanitize_user_copy(s, MAX_UNSUPPORTED_ALT_PROMPT_CHARS)),
            ) else {
                alts_changed = true;
                continue;
            };
            if raw_label != Some(label.as_str())
                || raw_prompt != Some(prompt.as_str())
                || obj.len() != 2
            {
                alts_changed = true;
            }
            normalized_alts.push(json!({
                "label": label,
                "prompt": prompt,
            }));
        }
        if orig_len > normalized_alts.len() {
            alts_changed = true;
        }
    }
    if alts_changed {
        log.apply(
            "normalize_unsupported_alternatives",
            "alternatives",
            "raw_alternatives",
            "bounded_alternatives",
        );
    }

    root.retain(|k, _| matches!(k.as_str(), "kind" | "reason" | "alternatives"));
    root.insert("kind".to_string(), Value::String("unsupported".to_string()));
    root.insert("reason".to_string(), Value::String(reason));
    root.insert("alternatives".to_string(), Value::Array(normalized_alts));
}

/// Collapses whitespace into single spaces, redacts emails/credentials/6+ digit runs, and caps
/// length at `max_chars` Unicode scalar values.
pub(crate) fn sanitize_user_copy(raw: &str, max_chars: usize) -> Option<String> {
    let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let redacted = redact_snippet_tokens(&collapsed);
    let trimmed = redacted.trim();
    if trimmed.is_empty() {
        return None;
    }
    let char_count = trimmed.chars().count();
    if char_count <= max_chars {
        return Some(trimmed.to_string());
    }
    if max_chars == 0 {
        return None;
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    Some(out)
}

fn unwrap_alias_object(root: &mut Map<String, Value>, aliases: &[&str], log: &mut RepairLog) {
    for alias in aliases {
        if let Some(Value::Object(inner)) = root.get(*alias).cloned() {
            if log.apply("unwrap_envelope", alias, "wrapped_object", "flat_object") {
                root.remove(*alias);
                for (k, v) in inner {
                    root.entry(k).or_insert(v);
                }
            }
            break;
        }
    }
}

fn normalize_schema_and_state_in_ir(root: &mut Map<String, Value>, log: &mut RepairLog) {
    if let Some(Value::Object(entities)) =
        root.get_mut("schema").and_then(|s| s.get_mut("entities"))
    {
        for (entity_id, entity_val) in entities.iter_mut() {
            let entity_path = format!("schema.entities.{entity_id}");
            if let Some(Value::Object(fields)) = entity_val.get_mut("fields") {
                for (field_id, field_spec) in fields.iter_mut() {
                    normalize_field_spec_json(
                        field_spec,
                        &format!("{entity_path}.fields.{field_id}"),
                        log,
                    );
                }
            }
        }
    }

    if let Some(Value::Object(state)) = root.get_mut("state") {
        for (key, state_spec) in state.iter_mut() {
            // Live-model dialect: `state: { selected_id: null }` or
            // `state: { count: 0 }` authors bare defaults instead of the
            // canonical `{field_type, default}` spec. Lower scalars (and a
            // null selection slot -> empty text) losslessly; leave arrays /
            // objects for the precise contract wall.
            if !state_spec.is_object() {
                let inferred = match state_spec {
                    Value::String(s) => Some(("text".to_string(), Value::String(s.clone()))),
                    Value::Bool(_) => Some(("bool".to_string(), state_spec.clone())),
                    Value::Number(_) => Some(("number".to_string(), state_spec.clone())),
                    Value::Null => Some(("text".to_string(), Value::String(String::new()))),
                    _ => None,
                };
                if let Some((field_type, default)) = inferred {
                    let from_kind = match state_spec {
                        Value::Null => "null_default",
                        Value::String(_) => "string_default",
                        Value::Bool(_) => "bool_default",
                        Value::Number(_) => "number_default",
                        _ => "scalar",
                    };
                    if log.apply(
                        "item109_state_bare_default_to_spec",
                        &join_key("state", key),
                        from_kind,
                        "StateFieldSpec",
                    ) {
                        *state_spec = json!({
                            "field_type": field_type,
                            "default": default,
                        });
                    }
                }
            }
            normalize_field_spec_json(state_spec, &join_key("state", key), log);
        }
    }
}

fn normalize_field_spec_json(spec: &mut Value, path: &str, log: &mut RepairLog) {
    let Some(obj) = spec.as_object_mut() else {
        return;
    };
    if !obj.contains_key("field_type") {
        if let Some(t) = obj.get("type").filter(|v| v.is_string()).cloned() {
            if log.apply(
                "repair_envelope_fields",
                &join_key(path, "type"),
                "type_key",
                "field_type_key",
            ) {
                obj.remove("type");
                obj.insert("field_type".to_string(), t);
            }
        }
    }
    if let Some(ft_str) = obj
        .get("field_type")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase)
    {
        let mapped =
            match ft_str.as_str() {
                "string" | "str" | "varchar" | "text" | "longtext" | "textarea"
                | "multi_line_text" => "text",
                "int" | "integer" | "float" | "double" | "decimal" | "numeric" | "number"
                | "num" => "number",
                "boolean" | "bool" | "switch" | "toggle" => "bool",
                "date" | "datetime" | "time" | "ts" | "timestamp" => "timestamp",
                // Item109 declarative dialect uses `select`/`choice`/`option`/`picker`
                // for the canonical `enum` field type.
                "enum" | "select" | "choice" | "choices" | "option" | "options" | "picker"
                | "dropdown" => "enum",
                other => other,
            };
        let current = obj.get("field_type").and_then(Value::as_str).unwrap_or("");
        if mapped != current
            && log.apply(
                "normalize_enum_value",
                &join_key(path, "field_type"),
                "type_alias",
                "canonical_enum_variant",
            )
        {
            obj.insert("field_type".to_string(), Value::String(mapped.to_string()));
        }
    }
    // Declarative drafts carry enum choices as `options`/`choices` (strings or
    // `{value,label}` objects). Preserve canonical values in `enum_values` AND
    // authored display labels in `enum_labels` so UI/runtime can render labels
    // while keeping DB/expression comparisons canonical.
    let is_enum = obj.get("field_type").and_then(Value::as_str) == Some("enum");
    if is_enum {
        let choices_val = obj.get("options").or_else(|| obj.get("choices")).cloned();
        if let Some(choices_val) = choices_val {
            if !obj.contains_key("enum_values") {
                let values = option_values_to_strings(&choices_val);
                if !values.is_empty()
                    && log.apply(
                        "normalize_enum_options",
                        &join_key(path, "enum_values"),
                        "options_or_choices",
                        "enum_values",
                    )
                {
                    obj.insert(
                        "enum_values".to_string(),
                        Value::Array(values.into_iter().map(Value::String).collect()),
                    );
                }
            }
            if !obj.contains_key("enum_labels") {
                let labels = extract_option_labels(&choices_val);
                if !labels.is_empty()
                    && log.apply(
                        "normalize_enum_labels",
                        &join_key(path, "enum_labels"),
                        "options_or_choices",
                        "enum_labels",
                    )
                {
                    let map: Map<String, Value> = labels
                        .into_iter()
                        .map(|(k, v)| (k, Value::String(v)))
                        .collect();
                    obj.insert("enum_labels".to_string(), Value::Object(map));
                }
            }
        }
    }
    if obj.get("field_type").and_then(Value::as_str) == Some("timestamp") {
        let is_state_field = path.starts_with("state.");
        let valid_default = match obj.get("default") {
            None => true,
            Some(Value::Number(n)) => n.as_i64().is_some(),
            Some(Value::Object(map)) => {
                map.len() == 1
                    && (map.contains_key("timestamp_ms") || map.contains_key("TimestampMs"))
            }
            Some(_) => false,
        };
        if !valid_default {
            if is_state_field {
                // On `state.*`, `default` is required by Gate 1 — never drop it into a deadlock.
                // A `YYYY-MM` string (e.g. `state.budget_month = "2026-12"`) is a month label, so
                // coerce `field_type` to `text` and keep `default` intact.
                let default_str = obj
                    .get("default")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .map(str::to_owned);
                if let Some(s) = default_str {
                    if is_year_month_literal(&s) {
                        if log.apply(
                            "repair_envelope_fields",
                            &join_key(path, "field_type"),
                            "timestamp_with_month_string",
                            "text",
                        ) {
                            obj.insert("field_type".to_string(), Value::String("text".to_string()));
                        }
                    } else if let Some(ms) = parse_iso_date_or_datetime_ms(&s) {
                        if log.apply(
                            "repair_envelope_fields",
                            &join_key(path, "default"),
                            "iso_timestamp_default",
                            "timestamp_ms_object",
                        ) {
                            obj.insert("default".to_string(), json!({ "timestamp_ms": ms }));
                        }
                    } else if log.apply(
                        "repair_envelope_fields",
                        &join_key(path, "field_type"),
                        "timestamp_with_text_default",
                        "text",
                    ) {
                        obj.insert("field_type".to_string(), Value::String("text".to_string()));
                    }
                } else if log.apply(
                    "repair_envelope_fields",
                    &join_key(path, "default"),
                    "invalid_state_timestamp_default",
                    "timestamp_ms_zero",
                ) {
                    obj.insert("default".to_string(), json!({ "timestamp_ms": 0 }));
                }
            } else if log.apply(
                "repair_envelope_fields",
                &join_key(path, "default"),
                "invalid_timestamp_default",
                "absent",
            ) {
                obj.remove("default");
            }
        }
    }
}

fn is_year_month_literal(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2].is_ascii_digit()
        && b[3].is_ascii_digit()
        && b[4] == b'-'
        && b[5].is_ascii_digit()
        && b[6].is_ascii_digit()
}

fn parse_iso_date_or_datetime_ms(s: &str) -> Option<i64> {
    if !s.is_ascii() {
        return None;
    }
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    let days = days_from_civil(year, month, day)?;
    if b.len() == 10 {
        return Some(days * 86_400_000);
    }
    if b[10] != b'T' && b[10] != b't' && b[10] != b' ' {
        return None;
    }
    let rest = &s[11..];
    if rest.len() < 8 || rest.as_bytes()[2] != b':' || rest.as_bytes()[5] != b':' {
        return None;
    }
    let hour: i64 = rest[0..2].parse().ok()?;
    let min: i64 = rest[3..5].parse().ok()?;
    let sec: i64 = rest[6..8].parse().ok()?;
    if !(0..24).contains(&hour) || !(0..60).contains(&min) || !(0..60).contains(&sec) {
        return None;
    }
    let mut tail = &rest[8..];
    let mut millis: i64 = 0;
    if let Some(after_dot) = tail.strip_prefix('.') {
        let digits_len = after_dot.bytes().take_while(|c| c.is_ascii_digit()).count();
        if digits_len == 0 {
            return None;
        }
        let frac = &after_dot[..digits_len];
        let mut scale = 100i64;
        for byte in frac.bytes().take(3) {
            millis += i64::from(byte - b'0') * scale;
            scale /= 10;
        }
        tail = &after_dot[digits_len..];
    }
    let tz_offset_ms: i64 = if tail.is_empty() || tail == "Z" || tail == "z" {
        0
    } else if (tail.starts_with('+') || tail.starts_with('-')) && tail.len() == 6 {
        let sign = if tail.starts_with('+') { 1i64 } else { -1i64 };
        if tail.as_bytes()[3] != b':' {
            return None;
        }
        let tz_h: i64 = tail[1..3].parse().ok()?;
        let tz_m: i64 = tail[4..6].parse().ok()?;
        if !(0..24).contains(&tz_h) || !(0..60).contains(&tz_m) {
            return None;
        }
        sign * (tz_h * 3_600_000 + tz_m * 60_000)
    } else {
        return None;
    };
    let local_ms = days * 86_400_000 + hour * 3_600_000 + min * 60_000 + sec * 1_000 + millis;
    Some(local_ms - tz_offset_ms)
}

/// Howard Hinnant's civil-from-days inverse: returns days since 1970-01-01.
fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return None,
    };
    if day > max_day {
        return None;
    }
    let m = i64::from(month);
    let d = i64::from(day);
    let y = year - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn unwrap_actions_value_maps(actions_val: &mut Value, path: &str, log: &mut RepairLog) {
    let Some(actions) = actions_val.as_object_mut() else {
        return;
    };
    for (action_id, def_val) in actions.iter_mut() {
        let def_path = join_key(path, action_id);
        match def_val {
            Value::Array(steps) => {
                for (idx, step) in steps.iter_mut().enumerate() {
                    unwrap_action_step_maps_recursive(
                        step,
                        &join_idx(&join_key(&def_path, "steps"), idx),
                        log,
                    );
                }
            }
            Value::Object(obj) => {
                if let Some(Value::Array(steps)) = obj.get_mut("steps") {
                    for (idx, step) in steps.iter_mut().enumerate() {
                        unwrap_action_step_maps_recursive(
                            step,
                            &join_idx(&join_key(&def_path, "steps"), idx),
                            log,
                        );
                    }
                } else if obj.contains_key("op") {
                    unwrap_action_step_maps_recursive(
                        def_val,
                        &join_idx(&join_key(&def_path, "steps"), 0),
                        log,
                    );
                }
            }
            _ => {}
        }
    }
}

fn unwrap_action_step_maps_recursive(step: &mut Value, path: &str, log: &mut RepairLog) {
    unwrap_externally_tagged_step(step, path, log);
    let Some(obj) = step.as_object_mut() else {
        return;
    };
    unwrap_action_step_string_fields(obj, path, log);
    let op_name = obj.get("op").and_then(Value::as_str).map(str::to_owned);
    match op_name.as_deref() {
        Some("insert_record" | "update_record") => {
            normalize_action_step_string_map(obj, "data", &join_key(path, "data"), log);
        }
        Some("navigate") => {
            normalize_action_step_string_map(obj, "params", &join_key(path, "params"), log);
        }
        _ => {}
    }
    if let Some(Value::Array(then_steps)) = obj.get_mut("then") {
        for (idx, s) in then_steps.iter_mut().enumerate() {
            unwrap_action_step_maps_recursive(s, &join_idx(&join_key(path, "then"), idx), log);
        }
    }
    if let Some(Value::Array(else_steps)) = obj.get_mut("else_steps") {
        for (idx, s) in else_steps.iter_mut().enumerate() {
            unwrap_action_step_maps_recursive(
                s,
                &join_idx(&join_key(path, "else_steps"), idx),
                log,
            );
        }
    }
}

/// Canonical `ActionStep` op tags (snake_case) accepted as external wrapper keys.
const ACTION_STEP_OP_TAGS: &[&str] = &[
    "validate",
    "set_state",
    "branch",
    "insert_record",
    "update_record",
    "delete_record",
    "navigate",
    "toast",
    "haptic",
    "navigate_island",
    "dispatch_island_action",
    "insert_cross_island_record",
];

/// Rewrites the externally-tagged dialect taught by the create_island tool description,
/// `{"insert_record": {"entity": .., "data": {..}}}`, into the internally-tagged form
/// `{"op": "insert_record", "entity": .., "data": {..}}` that `ActionStep` serde expects.
/// This is a pure structural reshape of authored content: no program, entity, or value is
/// invented. Leaves already-internal steps and unknown single-key objects untouched.
fn unwrap_externally_tagged_step(step: &mut Value, path: &str, log: &mut RepairLog) {
    let Some(obj) = step.as_object() else {
        return;
    };
    if obj.contains_key("op") || obj.len() != 1 {
        return;
    }
    let Some((tag, inner)) = obj.iter().next() else {
        return;
    };
    if !ACTION_STEP_OP_TAGS.contains(&tag.as_str()) {
        return;
    }
    let Some(inner_obj) = inner.as_object() else {
        return;
    };
    if !log.apply("unwrap_external_tag_step", path, "external_tag", "op_tag") {
        return;
    }
    let mut merged = Map::new();
    merged.insert("op".to_string(), Value::String(tag.clone()));
    for (key, value) in inner_obj {
        merged.insert(key.clone(), value.clone());
    }
    *step = Value::Object(merged);
}

fn normalize_actions_map(
    actions_val: &mut Value,
    path: &str,
    entity_text_fields: &BTreeMap<String, BTreeSet<String>>,
    log: &mut RepairLog,
) {
    let Some(actions) = actions_val.as_object_mut() else {
        return;
    };
    for (action_id, def_val) in actions.iter_mut() {
        normalize_action_def_json(def_val, &join_key(path, action_id), entity_text_fields, log);
    }
}

fn normalize_action_def_json(
    def_val: &mut Value,
    path: &str,
    entity_text_fields: &BTreeMap<String, BTreeSet<String>>,
    log: &mut RepairLog,
) {
    match def_val {
        Value::Array(steps) => {
            if !log.apply(
                "repair_envelope_fields",
                path,
                "bare_steps_array",
                "action_def",
            ) {
                return;
            }
            let mut owned_steps = std::mem::take(steps);
            for (idx, step) in owned_steps.iter_mut().enumerate() {
                normalize_action_step_json(
                    step,
                    &join_idx(&join_key(path, "steps"), idx),
                    entity_text_fields,
                    log,
                );
            }
            *def_val = json!({
                "confirm": null,
                "steps": owned_steps
            });
        }
        Value::Object(obj) => {
            // A map value under `actions` is an ActionDef ({steps:[...]}).
            // Models frequently author the value itself as a bare step using
            // the `type`/`kind` discriminator instead of `op`; wrap it the same
            // way as the `op`-tagged bare step before step normalization.
            let bare_step_tag = if obj.contains_key("op") {
                Some("op")
            } else if !obj.contains_key("steps") {
                ["type", "kind"].into_iter().find(|key| {
                    obj.get(*key)
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.trim().is_empty())
                })
            } else {
                None
            };
            if !obj.contains_key("steps") && bare_step_tag.is_some() {
                let from_kind = if bare_step_tag == Some("op") {
                    "bare_step"
                } else {
                    "bare_step_type_tag"
                };
                if !log.apply("repair_envelope_fields", path, from_kind, "action_def") {
                    return;
                }
                let mut single = Value::Object(std::mem::take(obj));
                normalize_action_step_json(
                    &mut single,
                    &join_idx(&join_key(path, "steps"), 0),
                    entity_text_fields,
                    log,
                );
                *def_val = json!({
                    "confirm": null,
                    "steps": [single]
                });
                return;
            }
            if let Some(Value::Array(steps)) = obj.get_mut("steps") {
                for (idx, step) in steps.iter_mut().enumerate() {
                    normalize_action_step_json(
                        step,
                        &join_idx(&join_key(path, "steps"), idx),
                        entity_text_fields,
                        log,
                    );
                }
            }
        }
        _ => {}
    }
}

fn extract_scalar_wrapper_string(val: &Value) -> Option<String> {
    let Value::Object(inner) = val else {
        return None;
    };
    let scalar_to_string = |v: &Value| -> Option<String> {
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    };
    if inner.len() == 1 {
        for key in [
            "expr", "$expr", "value", "literal", "const", "formula", "text", "template", "id",
        ] {
            if let Some(s) = inner.get(key).and_then(scalar_to_string) {
                return Some(s);
            }
        }
        if let Some(fn_name) = inner
            .get("op")
            .or_else(|| inner.get("fn"))
            .or_else(|| inner.get("call"))
            .and_then(Value::as_str)
        {
            if fn_name.eq_ignore_ascii_case("now") {
                return Some("now()".to_string());
            }
        }
        if inner.get("now").and_then(Value::as_bool) == Some(true) {
            return Some("now()".to_string());
        }
        return None;
    }
    if inner.len() == 2 {
        if let Some(kind) = inner
            .get("type")
            .or_else(|| inner.get("kind"))
            .and_then(Value::as_str)
        {
            if matches!(
                kind.to_ascii_lowercase().as_str(),
                "expr"
                    | "expression"
                    | "literal"
                    | "const"
                    | "value"
                    | "text"
                    | "template"
                    | "string"
            ) {
                return inner
                    .get("value")
                    .or_else(|| inner.get("expr"))
                    .or_else(|| inner.get("text"))
                    .and_then(scalar_to_string);
            }
        }
    }
    None
}

fn unwrap_action_step_string_fields(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    for key in [
        "entity",
        "view_id",
        "key",
        "value",
        "condition",
        "when",
        "message",
        "field_id",
        "record_id",
    ] {
        let Some(val) = obj.get(key) else {
            continue;
        };
        let replacement = match val {
            Value::Object(_) => extract_scalar_wrapper_string(val).map(|s| (s, "map")),
            Value::Number(n) if key != "entity" && key != "view_id" && key != "key" => {
                Some((n.to_string(), "number"))
            }
            Value::Bool(b) if key != "entity" && key != "view_id" && key != "key" => {
                Some((b.to_string(), "bool"))
            }
            _ => None,
        };
        if let Some((text, from_kind)) = replacement {
            let field_path = join_key(path, key);
            if log.apply(
                "normalize_action_step_value_map",
                &field_path,
                from_kind,
                "string",
            ) {
                obj.insert(key.to_string(), Value::String(text));
            }
        }
    }
}

fn normalize_action_step_string_map(
    obj: &mut Map<String, Value>,
    map_key: &str,
    path: &str,
    log: &mut RepairLog,
) {
    let Some(Value::Object(map)) = obj.get_mut(map_key) else {
        return;
    };
    let keys: Vec<String> = map.keys().cloned().collect();
    for k in keys {
        let Some(val) = map.get(&k) else {
            continue;
        };
        let replacement = match val {
            Value::Object(_) => extract_scalar_wrapper_string(val).map(|s| (s, "map")),
            Value::Number(n) => Some((n.to_string(), "number")),
            Value::Bool(b) => Some((b.to_string(), "bool")),
            _ => None,
        };
        if let Some((text, from_kind)) = replacement {
            let entry_path = join_key(path, &k);
            if log.apply(
                "normalize_action_step_value_map",
                &entry_path,
                from_kind,
                "string",
            ) {
                map.insert(k, Value::String(text));
            }
        }
    }
}

fn normalize_action_step_json(
    step: &mut Value,
    path: &str,
    entity_text_fields: &BTreeMap<String, BTreeSet<String>>,
    log: &mut RepairLog,
) {
    let Some(obj) = step.as_object_mut() else {
        return;
    };

    // Unwrap externally wrapped validate step: `{"validate": {...}}` -> `{"op": "validate", ...}`
    if obj.len() == 1 && !obj.contains_key("op") {
        if let Some(Value::Object(inner)) = obj.remove("validate") {
            if log.apply(
                "unwrap_validate_step",
                path,
                "wrapped_object",
                "validate_op",
            ) {
                *obj = inner;
                obj.insert("op".to_string(), Value::String("validate".to_string()));
            } else {
                obj.insert("validate".to_string(), Value::Object(inner));
            }
        }
    }

    // Item109 declarative dialect: steps carry the discriminator as `type`
    // instead of the canonical `op`. Promote before any op-dependent logic reads
    // `op` so match arms, gates, and typed parsing all see one shape.
    if !obj.contains_key("op") {
        if let Some(t) = obj.get("type").and_then(Value::as_str).map(str::to_owned) {
            if log.apply(
                "normalize_action_step_op_alias",
                &join_key(path, "op"),
                "type_key",
                "op_key",
            ) {
                obj.remove("type");
                obj.insert("op".to_string(), Value::String(t));
            }
        }
    }

    // Unwrap `{ "op": "insert_record", "insert_record": { entity, data } }`
    // envelopes the default model emits (Item109 HYQK_8): the payload is nested
    // under a key matching the op name.
    if let Some(op) = obj.get("op").and_then(Value::as_str).map(str::to_owned) {
        if let Some(inner) = obj.get(&op).and_then(Value::as_object).cloned() {
            let mut merged = false;
            for (k, v) in inner {
                if !obj.contains_key(&k) {
                    obj.insert(k, v);
                    merged = true;
                }
            }
            if merged
                && log.apply(
                    "unwrap_action_step_op_envelope",
                    path,
                    "nested_op_payload",
                    "flat_step_fields",
                )
            {
                obj.remove(&op);
            }
        }
    }

    // Item118 N5.4: deterministically alias conversational record-write verb
    // names in action steps to the strict Gate vocabulary
    // (`insert_record`/`update_record`/`delete_record`). This is a semantic
    // equivalent lowering only; Gate 1-4 strength is unchanged and unknown
    // ops still fail validation.
    if let Some(raw_op) = obj.get("op").and_then(Value::as_str).map(str::to_owned) {
        let normalized = raw_op.trim().to_ascii_lowercase().replace('-', "_");
        let canonical = match normalized.as_str() {
            "add_record" | "create_record" | "new_record" => Some("insert_record"),
            "edit_record" | "modify_record" | "patch_record" | "change_record" | "set_record" => {
                Some("update_record")
            }
            "remove_record" | "destroy_record" => Some("delete_record"),
            _ => None,
        };
        if let Some(canonical) = canonical {
            if canonical != normalized
                && log.apply(
                    "normalize_action_step_record_verb_alias",
                    &join_key(path, "op"),
                    &normalized,
                    canonical,
                )
            {
                obj.insert("op".to_string(), Value::String(canonical.to_string()));
            }
        }
    }

    let op_name = obj.get("op").and_then(Value::as_str).map(str::to_owned);

    // Item109: record-writing steps name their payload `fields` or `values`
    // instead of the canonical `data`. Promote object payloads only; array
    // `fields` dialect belongs to view nodes and is handled separately.
    if matches!(op_name.as_deref(), Some("insert_record" | "update_record"))
        && !obj.contains_key("data")
    {
        for payload_key in ["values", "fields"] {
            if obj.get(payload_key).is_some_and(Value::is_object)
                && log.apply(
                    "normalize_action_data_alias",
                    &join_key(path, "data"),
                    payload_key,
                    "data",
                )
            {
                let payload = obj.remove(payload_key).unwrap_or(Value::Null);
                obj.insert("data".to_string(), payload);
                break;
            }
        }
    }

    unwrap_action_step_string_fields(obj, path, log);
    if matches!(op_name.as_deref(), Some("update_record" | "delete_record")) {
        unwrap_string_wrapped_record_id(obj, &join_key(path, "record_id"), log);
    }

    match op_name.as_deref() {
        Some("validate") => {
            normalize_bare_expr_field(obj, "condition", &join_key(path, "condition"), log);
        }
        Some("set_state") => {
            normalize_bare_expr_field(obj, "value", &join_key(path, "value"), log);
        }
        Some("branch") => {
            normalize_bare_expr_field(obj, "when", &join_key(path, "when"), log);
        }
        Some("insert_record") => {
            let data_path = join_key(path, "data");
            normalize_action_step_string_map(obj, "data", &data_path, log);
            // Quote bare plain-text literals BEFORE normalize_bare_expr_map so words like
            // `and`/`or` in `"Coffee and tea"` are not rewritten to `&&`/`||`.
            repair_action_data_literals_in_json(obj, entity_text_fields, &data_path, log);
            normalize_bare_expr_map(obj, "data", &data_path, log);
        }
        Some("update_record") => {
            let data_path = join_key(path, "data");
            normalize_bare_expr_field(obj, "record_id", &join_key(path, "record_id"), log);
            normalize_action_step_string_map(obj, "data", &data_path, log);
            repair_action_data_literals_in_json(obj, entity_text_fields, &data_path, log);
            normalize_bare_expr_map(obj, "data", &data_path, log);
        }
        Some("delete_record") => {
            normalize_bare_expr_field(obj, "record_id", &join_key(path, "record_id"), log);
        }
        Some("navigate") => {
            normalize_action_step_string_map(obj, "params", &join_key(path, "params"), log);
            normalize_bare_expr_map(obj, "params", &join_key(path, "params"), log);
        }
        _ => {}
    }

    let is_branch = op_name.as_deref() == Some("branch")
        || (obj.contains_key("when") && obj.contains_key("then"));
    if is_branch
        && !obj.contains_key("else_steps")
        && obj.contains_key("else")
        && log.apply(
            "repair_envelope_fields",
            &join_key(path, "else"),
            "else_key",
            "else_steps_key",
        )
    {
        if let Some(else_val) = obj.remove("else") {
            obj.insert("else_steps".to_string(), else_val);
        }
    }

    if let Some(Value::Array(then_steps)) = obj.get_mut("then") {
        for (idx, s) in then_steps.iter_mut().enumerate() {
            normalize_action_step_json(
                s,
                &join_idx(&join_key(path, "then"), idx),
                entity_text_fields,
                log,
            );
        }
    }
    if let Some(Value::Array(else_steps)) = obj.get_mut("else_steps") {
        for (idx, s) in else_steps.iter_mut().enumerate() {
            normalize_action_step_json(
                s,
                &join_idx(&join_key(path, "else_steps"), idx),
                entity_text_fields,
                log,
            );
        }
    }
}

/// Object-valued envelopes carrying an `ui.update_node` props patch.
///
/// `fields` is added for the verbatim round-7 run3 G25 first call
/// (`update_node` with `fields: {title: "记账"}`, captured in
/// r7-full32-20261223-r7-unify-pin-g16alias). Promotion below only fires for
/// object values, so the array-shaped form `fields: [...]` dialect (handled by
/// the form/children normalization) is untouched. Promoted props still pass
/// strict node re-validation, so an unknown inner key is still rejected.
const PROPS_PATCH_ALIASES: &[&str] = &[
    "props",
    "properties",
    "changes",
    "updates",
    "set",
    "patch",
    "fields",
];

/// Sibling-id carrier keys models emit inside an anchor or an insert envelope.
const SIBLING_ID_ALIASES: &[&str] = &[
    "sibling_id",
    "node_id",
    "target_id",
    "ref_id",
    "anchor_id",
    "sibling",
    "id",
    "before_id",
    "after_id",
];

/// Lower a friendly position word to one of the four canonical anchor positions.
/// Returns `before`/`after` without a sibling; the caller completes the id.
fn friendly_anchor_position(raw: &str) -> Option<&'static str> {
    match collapse(raw).as_str() {
        "prepend" | "top" | "start" | "begin" | "beginning" | "first" | "front" | "head"
        | "above" | "beforefirst" | "topof" => Some("prepend"),
        "append" | "bottom" | "end" | "last" | "back" | "tail" | "below" | "afterend" | "endof" => {
            Some("append")
        }
        "before" => Some("before"),
        "after" => Some("after"),
        _ => None,
    }
}

fn nonempty_str(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Resolve the canonical `view_id` for a node patch op from the base IR.
///
/// The captured G10 draft omitted `view_id` and only supplied `parent_id`
/// (`ledger_home_page`); the view is the one owning that node. Falls back to
/// the `home` view then the first view.
fn complete_node_op_view_id(
    obj: &mut Map<String, Value>,
    path: &str,
    base_ir: Option<&IslandIr>,
    log: &mut RepairLog,
) {
    if nonempty_str(obj.get("view_id")).is_some() {
        return;
    }
    let Some(base) = base_ir else {
        return;
    };
    let mut resolved: Option<String> = None;
    if let Some(parent_id) = nonempty_str(obj.get("parent_id")) {
        for (view_id, view) in &base.views {
            if view.id == parent_id || view.collect_subtree_ids().iter().any(|id| id == parent_id) {
                resolved = Some(view_id.clone());
                break;
            }
        }
    }
    if resolved.is_none() {
        if base.views.contains_key("home") {
            resolved = Some("home".to_string());
        } else if let Some((view_id, _)) = base.views.iter().next() {
            resolved = Some(view_id.clone());
        }
    }
    if let Some(view_id) = resolved {
        if log.apply(
            "normalize_patch_default_view_id",
            &join_key(path, "view_id"),
            "missing",
            &view_id,
        ) {
            obj.insert("view_id".to_string(), Value::String(view_id));
        }
    }
}

/// Alias the generic envelope `id` key to the strict `node_id` target key.
///
/// Captured online G14 trajectory at candidate 4de277f: the approved model
/// emitted the semantically exact dialect
/// `{op:"update_node", id:"card_active_mg", tone:"warning", subtitle:"…"}`,
/// but the strict `PatchOp::UiUpdateNode` contract requires `node_id` and
/// rejected it with `missing field node_id`. The model only recovered on a
/// later turn using `node_id` + `patch`, which tripped G14's
/// `max_tool_turns=2` and `no_tool_error` bars. `id` is node identity, never a
/// writable property, so it is consumed here before flat-prop lifting can fold
/// it into `props_patch`. Applied unconditionally (like the title→label alias)
/// so a saturated repair-log budget cannot drop the identity.
fn alias_node_id_from_id_key(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    let Some(id) = nonempty_str(obj.get("id")).map(str::to_owned) else {
        return;
    };
    if nonempty_str(obj.get("node_id")).is_none() {
        log.apply(
            "normalize_patch_op_id_to_node_id",
            &join_key(path, "node_id"),
            "id",
            "node_id",
        );
        obj.insert("node_id".to_string(), Value::String(id));
    } else {
        // Canonical node_id already present: consume the redundant envelope id
        // so it is not lifted as a writable node property.
        log.apply(
            "normalize_patch_op_drop_redundant_id",
            &join_key(path, "id"),
            "id",
            "node_id",
        );
    }
    obj.remove("id");
}

/// Pull a sibling id out of an insert/move envelope's friendly keys.
fn sibling_id_from_op(obj: &Map<String, Value>) -> Option<String> {
    for key in SIBLING_ID_ALIASES {
        if let Some(id) = nonempty_str(obj.get(*key)) {
            // `id` on the envelope itself is the new node's id, not a sibling.
            if *key == "id" {
                continue;
            }
            return Some(id.to_string());
        }
    }
    None
}

/// Normalize one anchor value in place to the `PositionAnchor` JSON contract.
fn canonicalize_anchor_value(anchor: &mut Value, path: &str, log: &mut RepairLog) {
    match anchor {
        Value::String(word) => {
            if let Some(position) = friendly_anchor_position(word) {
                if log.apply("normalize_anchor_position_word", path, word, position) {
                    *anchor = json!({ "position": position });
                }
            } else if log.apply(
                "normalize_anchor_string_to_before_sibling",
                path,
                "anchor_string",
                "before_sibling",
            ) {
                *anchor = json!({ "position": "before", "sibling_id": word });
            }
        }
        Value::Object(map) => {
            if !map.contains_key("position") {
                let raw = map
                    .get("pos")
                    .or_else(|| map.get("kind"))
                    .or_else(|| map.get("type"))
                    .and_then(Value::as_str);
                if let Some(raw) = raw {
                    let canonical = friendly_anchor_position(raw)
                        .or_else(|| canonical_enum_value(raw, POSITION_VALUES));
                    if let Some(canonical) = canonical {
                        if log.apply(
                            "normalize_anchor_position_key",
                            &join_key(path, "position"),
                            raw,
                            canonical,
                        ) {
                            map.remove("pos");
                            map.remove("kind");
                            map.remove("type");
                            map.insert(
                                "position".to_string(),
                                Value::String(canonical.to_string()),
                            );
                        }
                    }
                }
            }
            let position = map.get("position").and_then(Value::as_str).unwrap_or("");
            if (position == "before" || position == "after") && !map.contains_key("sibling_id") {
                for alias in SIBLING_ID_ALIASES {
                    let Some(sibling) = nonempty_str(map.get(*alias)) else {
                        continue;
                    };
                    if log.apply(
                        "normalize_anchor_sibling_alias",
                        &join_key(path, alias),
                        alias,
                        "sibling_id",
                    ) {
                        map.insert("sibling_id".to_string(), Value::String(sibling.to_string()));
                        if *alias != "sibling_id" {
                            map.remove(*alias);
                        }
                    }
                    break;
                }
            }
        }
        _ => {}
    }
}

fn anchor_is_complete(anchor: &Value) -> bool {
    let Some(map) = anchor.as_object() else {
        return false;
    };
    match map.get("position").and_then(Value::as_str) {
        Some("prepend") | Some("append") => true,
        Some("before") | Some("after") => nonempty_str(map.get("sibling_id")).is_some(),
        _ => false,
    }
}

/// Build an anchor from an integer `index` against the base parent's children.
fn anchor_from_index(obj: &Map<String, Value>, base_ir: Option<&IslandIr>) -> Option<Value> {
    let index = obj.get("index").and_then(Value::as_u64)?;
    let parent_id = nonempty_str(obj.get("parent_id"))?;
    let base = base_ir?;
    let parent = base
        .views
        .values()
        .find_map(|view| view.find_node(parent_id))?;
    let children = parent.slot_vec(holm_ir::ir::ContainerSlot::Children)?;
    if index == 0 {
        return Some(json!({ "position": "prepend" }));
    }
    if let Some(sibling) = children.get(index as usize) {
        return Some(json!({ "position": "before", "sibling_id": sibling.id }));
    }
    Some(json!({ "position": "append" }))
}

/// Lift an op-level node wrapper into the canonical `node` field.
///
/// Captured G24 round 7 rendered the whole inserted node as
/// `{op:"ui.insert_node", parent_id:"home", content:{...}}` instead of
/// `node`. `content` is not a `UiInsertNode` field, so strict deserialization
/// fails with `missing field node` (after view_id is defaulted). Only lift when
/// `node` is absent and `content` is a node-shaped object carrying a `type`
/// tag, which makes the intent unambiguous and avoids touching any payload
/// that already uses the canonical field or a non-node `content`.
fn lift_insert_node_content_alias(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    if obj.contains_key("node") {
        return;
    }
    let node_shaped = obj
        .get("content")
        .and_then(Value::as_object)
        .is_some_and(|content| content.contains_key("type"));
    if !node_shaped {
        return;
    }
    if log.apply(
        "normalize_insert_content_wrapper_to_node",
        &join_key(path, "content"),
        "content_wrapper",
        "node",
    ) {
        if let Some(content) = obj.remove("content") {
            obj.insert("node".to_string(), content);
        }
    }
}

/// Complete the required `view_id`/`parent_id`/`anchor` envelope for an insert.
fn normalize_insert_node_envelope(
    obj: &mut Map<String, Value>,
    path: &str,
    base_ir: Option<&IslandIr>,
    log: &mut RepairLog,
) {
    complete_node_op_view_id(obj, path, base_ir, log);

    if nonempty_str(obj.get("parent_id")).is_none() {
        if let Some(view_id) = nonempty_str(obj.get("view_id")) {
            if let Some(view) = base_ir.and_then(|base| base.views.get(view_id)) {
                if log.apply(
                    "normalize_patch_default_parent",
                    &join_key(path, "parent_id"),
                    "missing",
                    &view.id,
                ) {
                    obj.insert("parent_id".to_string(), Value::String(view.id.clone()));
                }
            }
        }
    }

    // Captured G24 first call sets `parent_id` to the view KEY (`"home"`)
    // while `view_id` is also `"home"`. Patch application resolves the parent
    // against the node tree (whose root node id is e.g. `home_page`), not the
    // `views` map key, so the literal value produces `parent_not_found`. When
    // the explicit parent equals the view key but is not itself a node id,
    // rewrite it to the view's root node id.
    if let (Some(parent_id), Some(view_id)) = (
        nonempty_str(obj.get("parent_id")).map(str::to_owned),
        nonempty_str(obj.get("view_id")).map(str::to_owned),
    ) {
        if parent_id == view_id {
            if let Some(view) = base_ir.and_then(|base| base.views.get(&view_id)) {
                let is_real_node = view.id == parent_id
                    || view.collect_subtree_ids().iter().any(|id| id == &parent_id);
                if !is_real_node
                    && log.apply(
                        "normalize_patch_parent_view_key_to_root",
                        &join_key(path, "parent_id"),
                        &parent_id,
                        &view.id,
                    )
                {
                    obj.insert("parent_id".to_string(), Value::String(view.id.clone()));
                }
            }
        }
    }

    // Candidate anchor: an explicit `anchor`, else an op-level friendly position.
    let signal_key = ["position", "where", "placement", "location", "at"]
        .iter()
        .find(|key| obj.contains_key(**key))
        .copied();
    let stored_anchor = obj.get("anchor").cloned();
    let mut candidate: Option<Value> = stored_anchor
        .clone()
        .or_else(|| signal_key.and_then(|key| obj.get(key).cloned()));
    let candidate_path = if obj.contains_key("anchor") {
        join_key(path, "anchor")
    } else {
        signal_key.map_or_else(|| path.to_string(), |key| join_key(path, key))
    };
    let mut from_explicit_anchor = obj.contains_key("anchor");

    if let Some(anchor) = candidate.as_mut() {
        canonicalize_anchor_value(anchor, &candidate_path, log);
        if !anchor_is_complete(anchor) {
            if let Some(map) = anchor.as_object_mut() {
                if !map.contains_key("sibling_id") {
                    if let Some(sibling) = sibling_id_from_op(obj) {
                        if log.apply(
                            "normalize_anchor_sibling_from_op",
                            &join_key(path, "sibling_id"),
                            "op_sibling_alias",
                            "sibling_id",
                        ) {
                            map.insert("sibling_id".to_string(), Value::String(sibling));
                        }
                    }
                }
            }
        }
        if anchor_is_complete(anchor) {
            let changed = stored_anchor.as_ref() != Some(&*anchor);
            if changed
                && log.apply(
                    "normalize_patch_anchor_lowering",
                    &candidate_path,
                    "friendly_anchor",
                    "canonical_anchor",
                )
            {
                obj.insert("anchor".to_string(), anchor.clone());
                if !from_explicit_anchor {
                    if let Some(key) = signal_key {
                        obj.remove(key);
                    }
                }
            }
            return;
        }
        // An explicit but unresolvable anchor: prefer index resolution below,
        // otherwise fall through to a safe prepend default.
        from_explicit_anchor = true;
    }

    if let Some(anchor) = anchor_from_index(obj, base_ir) {
        if log.apply(
            "normalize_patch_index_to_anchor",
            &join_key(path, "index"),
            "index",
            "position_anchor",
        ) {
            obj.insert("anchor".to_string(), anchor);
            obj.remove("index");
        }
        return;
    }

    if (!obj.contains_key("anchor")
        || !anchor_is_complete(obj.get("anchor").unwrap_or(&Value::Null)))
        && log.apply(
            "normalize_patch_default_anchor",
            &join_key(path, "anchor"),
            "missing_or_unresolved",
            "prepend",
        )
    {
        obj.insert("anchor".to_string(), json!({ "position": "prepend" }));
        if !from_explicit_anchor {
            if let Some(key) = signal_key {
                obj.remove(key);
            }
        }
    }
}

/// Map a friendly/near-synonym patch-op verb (with or without the `ui.`
/// prefix) to its strict internally-tagged [`PatchOp`] name. Returns `None`
/// for an unrecognized verb so callers leave it to the strict gate rather
/// than laundering an ambiguous value.
fn canonical_patch_op_verb(raw_op: &str) -> Option<&'static str> {
    let tail = raw_op.strip_prefix("ui.").unwrap_or(raw_op);
    let collapsed = collapse(tail);
    Some(match collapsed.as_str() {
        "addnode" | "insertnode" | "createnode" | "newnode" | "putnode" => "ui.insert_node",
        "updatenode" | "editnode" | "modifynode" | "setnode" | "patchnode" => "ui.update_node",
        // Captured G25 first call uses the `change_node` dialect verb.
        "changenode" => "ui.update_node",
        // Captured online G13 retest (c5c9779) emitted the dedicated
        // `set_title` verb with a flat `title`; the flat-props lift turns
        // that sibling into props_patch.
        "settitle" => "ui.update_node",
        // Captured round-7 authoritative full32 first run
        // (r7-full32-20261223-r7-unify-pin, G13 at candidate bc13b07)
        // emitted the near-synonym `change_title` with the identical flat
        // `title` sibling (`慢慢记账，好好生活`); collapse -> changetitle.
        // The same flat-props lift lowers it to props_patch.title.
        "changetitle" => "ui.update_node",
        // Captured round-7 confirmation run2
        // (r7-full32-20261223-r7-unify-pin-g13alias, G16 at d9150db) emitted
        // the explicit snake verb `update_node_title` with a flat `title`
        // sibling (`今日摄入明细`, node sec_today_list); collapse ->
        // updatenodetitle. G16 tolerates the recovered error by design, but
        // the verb is unambiguous and is locked here like change_title.
        "updatenodetitle" => "ui.update_node",
        // Captured G25 round-3 dialect: the analogous `set_label` verb for
        // label-headed cards, carrying a flat `label`.
        "setlabel" => "ui.update_node",
        "removenode" | "deletenode" | "destroynode" => "ui.remove_node",
        "movenode" => "ui.move_node",
        "replacenode" | "swapnode" => "ui.replace_node",
        "queryupsert" | "upsertquery" | "updatequery" | "setquery" => "query.upsert",
        _ => return None,
    })
}

/// Apply friendly-vocabulary lowering to a single patch op before strict
/// `PatchOp` deserialization. See [`normalize_insert_node_envelope`].
fn normalize_friendly_patch_op(
    obj: &mut Map<String, Value>,
    path: &str,
    base_ir: Option<&IslandIr>,
    log: &mut RepairLog,
) {
    // Captured round-7 run4 G14 first call
    // (r7-full32-20261223-r7-unify-pin-g25fields, candidate 5391bc8) tagged the
    // op with the generic discriminator key `type` instead of the internally
    // tagged `op`: `{type:"update_node", node_id:"card_active_mg",
    // patch:{tone,subtitle}}`. `PatchOp` is `#[serde(tag = "op")]` and no
    // variant declares a top-level `type` payload field (node `type` lives
    // nested inside `node`/props), so a recognized verb at envelope-level
    // `type` is unambiguous. Promote it straight to the canonical `op`; an
    // unrecognized `type` is left for the strict gate.
    if !obj.contains_key("op") {
        if let Some(type_raw) = obj.get("type").and_then(Value::as_str) {
            if let Some(canonical) = canonical_patch_op_verb(type_raw) {
                if log.apply(
                    "normalize_patch_op_type_discriminator",
                    &join_key(path, "type"),
                    type_raw,
                    canonical,
                ) {
                    obj.insert("op".to_string(), Value::String(canonical.to_string()));
                }
            }
        }
    }

    if let Some(raw_op) = obj.get("op").and_then(Value::as_str).map(str::to_owned) {
        if let Some(canonical) = canonical_patch_op_verb(&raw_op) {
            if raw_op != canonical
                && log.apply(
                    "normalize_patch_op_verb_alias",
                    &join_key(path, "op"),
                    &raw_op,
                    canonical,
                )
            {
                obj.insert("op".to_string(), Value::String(canonical.to_string()));
            }
        }
    }

    match obj.get("op").and_then(Value::as_str).unwrap_or("") {
        "ui.insert_node" => {
            lift_insert_node_content_alias(obj, path, log);
            normalize_insert_node_envelope(obj, path, base_ir, log);
        }
        "ui.update_node" | "ui.move_node" | "ui.replace_node" | "ui.remove_node" => {
            // Captured online G14 trajectory at candidate 4de277f: the model
            // named the target with the generic `id` key rather than `node_id`.
            alias_node_id_from_id_key(obj, path, log);
            complete_node_op_view_id(obj, path, base_ir, log);
            if obj.get("op").and_then(Value::as_str) == Some("ui.move_node") {
                // Move carries the same anchor contract as insert.
                if let Some(anchor_val) = obj.get_mut("anchor") {
                    canonicalize_anchor_value(anchor_val, &join_key(path, "anchor"), log);
                }
            }
        }
        "query.upsert" => {
            normalize_query_upsert_envelope(obj, path, log);
        }
        _ => {}
    }
}

const QUERY_UPSERT_SPEC_KEYS: &[&str] = &[
    "entity",
    "source_island_id",
    "filter",
    "group_by",
    "group_alias",
    "aggregate",
    "compute",
    "order_by",
    "limit",
    "fill_empty_buckets",
    "metric",
    "field",
    "fallback_empty_label",
];

fn normalize_query_upsert_envelope(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    fold_string_key_alias(obj, "query_id", &["id", "name"], path, log);
    fold_object_key_alias(obj, "spec", &["query", "value"], path, log);
    if obj.contains_key("spec") {
        return;
    }
    let flat_keys: Vec<String> = obj
        .keys()
        .filter(|k| QUERY_UPSERT_SPEC_KEYS.contains(&k.as_str()))
        .cloned()
        .collect();
    if flat_keys.is_empty() {
        return;
    }
    if log.apply(
        "normalize_query_upsert_flat_spec",
        path,
        "flat_query_fields",
        "spec",
    ) {
        let mut spec = Map::new();
        for k in flat_keys {
            if let Some(v) = obj.remove(&k) {
                spec.insert(k, v);
            }
        }
        obj.insert("spec".to_string(), Value::Object(spec));
    }
}

/// Envelope keys that name the operation itself rather than node properties.
const UPDATE_OP_RESERVED_KEYS: &[&str] = &[
    "op",
    "view_id",
    "node_id",
    "props_patch",
    "props",
    "properties",
    "changes",
    "updates",
    "set",
    "patch",
    "summary",
    "anchor",
    "slot",
];

/// Lift flat sibling properties of an update op into `props_patch`.
///
/// Captured G13/G25 first calls use the flat dialect
/// `{op:"update_node", node_id:"ledger_home_page", title:"…"}`, placing the
/// changed node property directly on the op envelope. The strict
/// `PatchOp::UiUpdateNode` contract requires `props_patch`, so these calls fail
/// with `missing field props_patch`. When no nested props object is present,
/// fold every non-envelope sibling into a new `props_patch`; this reproduces
/// the model's own later successful call (`props_patch:{title}`). Ops that
/// already carry `props_patch` or an object alias are untouched.
fn lift_flat_update_props(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    if obj.contains_key("props_patch") {
        return;
    }
    let flat: Vec<(String, Value)> = obj
        .iter()
        .filter(|(key, _)| !UPDATE_OP_RESERVED_KEYS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    if flat.is_empty() {
        return;
    }
    let before = flat
        .iter()
        .map(|(k, _)| k.as_str())
        .collect::<Vec<_>>()
        .join(",");
    if log.apply(
        "normalize_update_flat_props",
        path,
        &format!("flat:{before}"),
        "props_patch",
    ) {
        let mut patch = Map::new();
        for (key, value) in flat {
            obj.remove(&key);
            patch.insert(key, value);
        }
        obj.insert("props_patch".to_string(), Value::Object(patch));
    }
}

/// Rename friendly property-key dialects inside an `ui.update_node`
/// `props_patch`. Captured online G13 retest at c5c9779 emitted the model's
/// new-value wrapper `new_title` on a page node; the page contract only accepts
/// `title`, so strict patch application rejected it with
/// "property 'new_title' is not valid on primitive 'page'".
fn canonicalize_update_prop_keys(patch: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    const ALIASES: &[(&str, &str)] = &[("new_title", "title")];
    for (from, to) in ALIASES {
        if !patch.contains_key(*from) {
            continue;
        }
        let conflict = patch.contains_key(*to);
        if log.apply(
            "normalize_update_prop_key_alias",
            &join_key(path, from),
            from,
            to,
        ) {
            if let Some(value) = patch.remove(*from) {
                // The canonical key wins on a contradictory double payload.
                if !conflict {
                    patch.insert((*to).to_string(), value);
                }
            }
        }
    }
}

/// Lower a friendly `title` edit to `label` for label-headed primitives.
///
/// Captured G25 first call batches three `set_title` ops: the page root
/// (`ledger_home_page`, whose heading field is `title`) plus the seeded
/// `card_month_expense` / `card_month_income` metric cards (whose heading
/// field is `label`). The strict metric-card contract rejects `title` with
/// `property 'title' is not valid on primitive 'metric_card'`, and because the
/// batch is atomic the page rename fails with it too. The model's intent is
/// unambiguous ("shorten the card title"), so when the resolved base node is a
/// label-headed node (`label` present, `title` absent) rewrite the update's
/// `title` prop to `label`. Page/section nodes keep `title`; unknown nodes
/// and nodes without a base IR are left untouched so strict validation still
/// reports genuinely invalid fields.
fn alias_title_to_label_for_label_primitives(
    obj: &mut Map<String, Value>,
    base_ir: Option<&IslandIr>,
    path: &str,
    log: &mut RepairLog,
) {
    let Some(base) = base_ir else {
        return;
    };
    let Some(node_id) = nonempty_str(obj.get("node_id")).map(str::to_owned) else {
        return;
    };
    let Some(node) = base
        .views
        .values()
        .find_map(|view| view.find_node(&node_id))
    else {
        return;
    };
    let node_is_label_headed = serde_json::to_value(node)
        .is_ok_and(|value| value.get("label").is_some() && value.get("title").is_none());
    if !node_is_label_headed {
        return;
    }
    let Some(patch) = obj.get_mut("props_patch").and_then(Value::as_object_mut) else {
        return;
    };
    if !patch.contains_key("title") || patch.contains_key("label") {
        return;
    }
    let title_path = join_key(&join_key(path, "props_patch"), "title");
    // Record the repair for telemetry; the mapping itself is deterministic and
    // semantically exact, so it is applied even if the repair-log budget is
    // already saturated (never drop the edited value).
    log.apply(
        "normalize_update_title_to_label_for_label_node",
        &title_path,
        "title",
        "label",
    );
    if let Some(title) = patch.remove("title") {
        patch.insert("label".to_string(), title);
    }
}

/// Canonicalize `props_patch.tone` on `ui.update_node`.
///
/// The generic scalar-rule enum pass runs while a whole node is normalized, but
/// an update patch is merged onto the existing node and then re-deserialized, so
/// an uncanonicalized tone token reaches the strict `ViewNode` tone enum and
/// fails with `props_patch produced invalid node: unknown variant ...`. G14's
/// first online call used the friendly token `alert`; the same table as full-node
/// normalization is applied here before the merge.
fn canonicalize_update_prop_tone(patch: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    let Some(raw) = patch
        .get("tone")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return;
    };
    let Some(canon) = canonical_enum_value(&raw, TONE_VALUES).or_else(|| tone_alias_value(&raw))
    else {
        return;
    };
    if canon != raw
        && log.apply(
            "normalize_update_prop_tone_alias",
            &join_key(path, "tone"),
            &raw,
            canon,
        )
    {
        patch.insert("tone".to_string(), Value::String(canon.to_string()));
    }
}

fn normalize_patch_op(
    op: &mut Value,
    path: &str,
    entity_text_fields: &BTreeMap<String, BTreeSet<String>>,
    used_ids: &mut BTreeSet<String>,
    auto_counter: &mut usize,
    base_ir: Option<&IslandIr>,
    log: &mut RepairLog,
) {
    let Some(obj) = op.as_object_mut() else {
        return;
    };

    normalize_friendly_patch_op(obj, path, base_ir, log);

    // Loose JSON-pointer edits such as `{op:"set", path:"/views/home/nodes/<id>/tone", value}`
    // are a common model rendering of a targeted node update. Canonicalize them before the
    // dotted-op dispatch so the strict `PatchBundle` accepts the same unambiguous intent.
    canonicalize_pointer_set_op(obj, path, log);

    if let Some(anchor_val) = obj.get_mut("anchor") {
        let anchor_path = join_key(path, "anchor");
        match anchor_val {
            Value::String(pos) => {
                let norm = collapse(pos);
                let norm = canonical_enum_value(&norm, POSITION_VALUES)
                    .map_or_else(|| pos.to_ascii_lowercase(), str::to_string);
                if log.apply(
                    "repair_envelope_fields",
                    &anchor_path,
                    "string",
                    "anchor_object",
                ) {
                    *anchor_val = json!({ "position": norm });
                }
            }
            Value::Object(anchor_obj) if !anchor_obj.contains_key("position") => {
                if let Some(k) = anchor_obj
                    .get("kind")
                    .or_else(|| anchor_obj.get("type"))
                    .filter(|v| v.is_string())
                    .cloned()
                {
                    if log.apply(
                        "repair_envelope_fields",
                        &anchor_path,
                        "kind_key",
                        "position_key",
                    ) {
                        anchor_obj.remove("kind");
                        anchor_obj.remove("type");
                        let canon = k
                            .as_str()
                            .and_then(|s| canonical_enum_value(s, POSITION_VALUES))
                            .map_or(k, |c| Value::String(c.to_string()));
                        anchor_obj.insert("position".to_string(), canon);
                    }
                }
            }
            _ => {}
        }
    }

    let op_name = obj.get("op").and_then(Value::as_str).map(str::to_owned);
    match op_name.as_deref() {
        Some("theme.update") => {
            if let Some(theme_val) = obj.get_mut("patch") {
                for edit in crate::theme_normalize::normalize_theme_object(theme_val) {
                    log.apply(
                        "normalize_theme_field",
                        &join_key(&join_key(path, "patch"), edit.field),
                        "raw_theme_token",
                        if edit.to == "<removed>" {
                            "removed_unsafe_accent"
                        } else {
                            "canonical_theme_token"
                        },
                    );
                }
            }
        }
        Some("meta.update") => {
            if let Some(Value::Object(patch)) = obj.get_mut("patch") {
                if let Some(theme_val) = patch.get_mut("theme") {
                    for edit in crate::theme_normalize::normalize_theme_object(theme_val) {
                        log.apply(
                            "normalize_theme_field",
                            &join_key(&join_key(path, "patch.theme"), edit.field),
                            "raw_theme_token",
                            if edit.to == "<removed>" {
                                "removed_unsafe_accent"
                            } else {
                                "canonical_theme_token"
                            },
                        );
                    }
                }
            }
        }
        Some("ui.update_node") => {
            if !obj.contains_key("props_patch") {
                for alias in PROPS_PATCH_ALIASES {
                    if obj.get(*alias).is_some_and(Value::is_object)
                        && log.apply(
                            "repair_envelope_fields",
                            &join_key(path, alias),
                            "props_alias_key",
                            "props_patch_key",
                        )
                    {
                        if let Some(v) = obj.remove(*alias) {
                            obj.insert("props_patch".to_string(), v);
                        }
                        break;
                    }
                }
            }
            // Flat dialect (`title` directly on the op) is only liftable once
            // no object-valued props alias claimed the payload.
            lift_flat_update_props(obj, path, log);
            alias_title_to_label_for_label_primitives(obj, base_ir, path, log);
            if let Some(Value::Object(patch)) = obj.get_mut("props_patch") {
                let patch_path = join_key(path, "props_patch");
                canonicalize_update_prop_keys(patch, &patch_path, log);
                canonicalize_update_prop_tone(patch, &patch_path, log);
                promote_segmented_options(
                    patch,
                    &join_key(&join_key(path, "props_patch"), "options"),
                    log,
                );
                unwrap_string_wrapped_record_id(patch, &join_key(&patch_path, "record_id"), log);
                normalize_bare_expr_field(patch, "active", &join_key(&patch_path, "active"), log);
                normalize_bare_expr_field(
                    patch,
                    "disabled",
                    &join_key(&patch_path, "disabled"),
                    log,
                );
                normalize_expr_punctuation_field(
                    patch,
                    "record_id",
                    &join_key(&patch_path, "record_id"),
                    log,
                );
                for binding_key in ["action", "on_tap", "on_delete"] {
                    if let Some(Value::Object(binding)) = patch.get_mut(binding_key) {
                        let bpath = join_key(&patch_path, binding_key);
                        if let Some(Value::Object(params)) = binding.get_mut("params") {
                            let ppath = join_key(&bpath, "params");
                            unwrap_string_wrapped_record_id_key(
                                params,
                                "record_id",
                                &join_key(&ppath, "record_id"),
                                log,
                            );
                            unwrap_string_wrapped_record_id_key(
                                params,
                                "id",
                                &join_key(&ppath, "id"),
                                log,
                            );
                        }
                        normalize_expr_punctuation_map(
                            binding,
                            "params",
                            &join_key(&bpath, "params"),
                            log,
                        );
                    }
                }
            }
        }
        Some("action.upsert") => {
            if !obj.contains_key("def")
                && obj.get("action").is_some_and(Value::is_object)
                && log.apply(
                    "normalize_patch_op_key_alias",
                    &join_key(path, "action"),
                    "action_key",
                    "def_key",
                )
            {
                if let Some(v) = obj.remove("action") {
                    obj.insert("def".to_string(), v);
                }
            }
            if let Some(def) = obj.get_mut("def") {
                normalize_action_def_json(def, &join_key(path, "def"), entity_text_fields, log);
            }
        }
        Some("query.upsert") => {
            fold_string_key_alias(obj, "query_id", &["id", "name"], path, log);
            fold_object_key_alias(obj, "spec", &["query", "value"], path, log);
            let preferred_single_agg_col: Option<String> = base_ir
                .and_then(|base| {
                    obj.get("query_id")
                        .and_then(Value::as_str)
                        .and_then(|qid| base.queries.get(qid))
                })
                .and_then(|existing| {
                    if existing.aggregate.len() == 1 {
                        existing.aggregate.keys().next().cloned()
                    } else {
                        None
                    }
                });
            if let Some(spec) = obj.get_mut("spec") {
                normalize_query_spec_exprs_with_col(
                    spec,
                    &join_key(path, "spec"),
                    preferred_single_agg_col.as_deref(),
                    log,
                );
            }
        }
        Some("schema.add_field") => {
            fold_string_key_alias(obj, "field", &["field_name", "name"], path, log);
            fold_object_key_alias(obj, "spec", &["value"], path, log);
            if let Some(spec) = obj.get_mut("spec") {
                normalize_field_spec_json(spec, &join_key(path, "spec"), log);
            }
        }
        Some("schema.deprecate_field") => {
            fold_string_key_alias(obj, "field", &["field_name", "name"], path, log);
        }
        Some("state.upsert") => {
            fold_object_key_alias(obj, "spec", &["value", "state"], path, log);
            if let Some(spec) = obj.get_mut("spec") {
                normalize_field_spec_json(spec, &join_key(path, "spec"), log);
            }
        }
        Some("schema.add_entity") => {
            if let Some(Value::Object(fields)) =
                obj.get_mut("spec").and_then(|s| s.get_mut("fields"))
            {
                for (fid, spec) in fields.iter_mut() {
                    normalize_field_spec_json(spec, &format!("{path}.spec.fields.{fid}"), log);
                }
            }
        }
        Some("ui.insert_node") => {
            if let Some(node) = obj.get_mut("node") {
                normalize_view_node_json(
                    node,
                    None,
                    &join_key(path, "node"),
                    used_ids,
                    auto_counter,
                    log,
                );
            }
        }
        Some("ui.replace_node") => {
            if let Some(node) = obj.get_mut("new_node") {
                normalize_view_node_json(
                    node,
                    None,
                    &join_key(path, "new_node"),
                    used_ids,
                    auto_counter,
                    log,
                );
            }
        }
        _ => {}
    }
}

fn collect_existing_json_ids(root: &Map<String, Value>) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    if let Some(views) = root.get("views") {
        collect_ids_recursive(views, &mut ids);
    }
    if let Some(ops) = root.get("ops") {
        collect_ids_recursive(ops, &mut ids);
    }
    ids
}

fn collect_ids_recursive(val: &Value, ids: &mut BTreeSet<String>) {
    match val {
        Value::Object(map) => {
            if let Some(Value::String(id)) = map.get("id") {
                if !id.is_empty() {
                    ids.insert(id.clone());
                }
            }
            for (_, v) in map {
                collect_ids_recursive(v, ids);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_ids_recursive(item, ids);
            }
        }
        _ => {}
    }
}

fn next_unique_json_id(
    prefix: &str,
    used_ids: &mut BTreeSet<String>,
    counter: &mut usize,
) -> String {
    loop {
        let candidate = format!("auto_{prefix}_{}", *counter);
        *counter += 1;
        if used_ids.insert(candidate.clone()) {
            return candidate;
        }
    }
}

/// Translate a structural JSON-pointer set op into the canonical `ui.update_node` envelope.
///
/// Recognizes `/views/<view_id>/nodes/<node_id>/<prop...>` (a leading `#` and missing leading
/// slash are tolerated, as are the `json_pointer`/`pointer` key aliases). The trailing property
/// segments become a nested `props_patch`; the value is RFC-7396 merged by `ui.update_node`.
/// Returns without mutating when the shape is ambiguous, leaving strict validation to reject it.
fn canonicalize_pointer_set_op(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    let op_name = obj.get("op").and_then(Value::as_str).unwrap_or("");
    if !matches!(
        op_name.trim().to_ascii_lowercase().as_str(),
        "set" | "update" | "patch" | "replace"
    ) {
        return;
    }
    let Some(pointer) = obj
        .get("path")
        .or_else(|| obj.get("json_pointer"))
        .or_else(|| obj.get("pointer"))
        .and_then(Value::as_str)
    else {
        return;
    };
    let Some((view_id, node_id, prop_segments)) = parse_view_node_pointer(pointer) else {
        return;
    };
    let Some(value) = obj
        .get("value")
        .or_else(|| obj.get("val"))
        .or_else(|| obj.get("new_value"))
        .cloned()
    else {
        return;
    };

    let mut props_patch = Map::new();
    insert_nested_value(&mut props_patch, &prop_segments, value);

    if log.apply(
        "normalize_pointer_path_op",
        &join_key(path, "path"),
        "pointer_set",
        "ui.update_node",
    ) {
        obj.insert("op".to_string(), json!("ui.update_node"));
        obj.insert("view_id".to_string(), Value::String(view_id));
        obj.insert("node_id".to_string(), Value::String(node_id));
        obj.insert("props_patch".to_string(), Value::Object(props_patch));
        obj.remove("path");
        obj.remove("json_pointer");
        obj.remove("pointer");
        obj.remove("value");
        obj.remove("val");
        obj.remove("new_value");
    }
}

/// Parse `/views/<view>/nodes/<node>/<prop>[/<nested>...]` into `(view, node, props)`.
fn parse_view_node_pointer(pointer: &str) -> Option<(String, String, Vec<String>)> {
    let trimmed = pointer.trim().trim_start_matches('#');
    let segments: Vec<&str> = trimmed
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let view_pos = segments.iter().position(|s| *s == "views")?;
    let view_id = segments.get(view_pos + 1)?;
    let nodes_pos = segments.iter().position(|s| *s == "nodes")?;
    if nodes_pos < view_pos {
        return None;
    }
    let node_id = segments.get(nodes_pos + 1)?;
    if nodes_pos + 2 >= segments.len() {
        // A pointer ending at the node itself is a replace, not a property update.
        return None;
    }
    let props = segments[nodes_pos + 2..]
        .iter()
        .map(|segment| segment.replace("~1", "/").replace("~0", "~"))
        .collect();
    Some((view_id.to_string(), node_id.to_string(), props))
}

/// Insert `value` at a nested object path represented by `segments`.
fn insert_nested_value(map: &mut Map<String, Value>, segments: &[String], value: Value) {
    let Some((key, rest)) = segments.split_first() else {
        return;
    };
    if rest.is_empty() {
        map.insert(key.clone(), value);
        return;
    }
    let entry = map
        .entry(key.clone())
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(child) = entry.as_object_mut() {
        insert_nested_value(child, rest, value);
    }
}

fn normalize_root_view_node(
    view_id: &str,
    root_node: &mut Value,
    path: &str,
    used_ids: &mut BTreeSet<String>,
    counter: &mut usize,
    log: &mut RepairLog,
) {
    if let Some(obj) = root_node.as_object_mut() {
        if obj
            .get("id")
            .and_then(Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
            && log.apply(
                "fill_default_node_id",
                &join_key(path, "id"),
                "missing",
                "generated_id",
            )
        {
            let fallback = sanitize_identifier(&format!("{view_id}_page"), "page");
            let id = if used_ids.insert(fallback.clone()) {
                fallback
            } else {
                next_unique_json_id("page", used_ids, counter)
            };
            obj.insert("id".to_string(), Value::String(id));
        }
    }
    normalize_view_node_json(root_node, Some("page"), path, used_ids, counter, log);
}

fn canonical_primitive_type(
    raw: &str,
) -> Option<(&'static str, Option<(&'static str, &'static str)>)> {
    let collapsed = collapse(raw);
    if collapsed.is_empty() {
        return None;
    }
    if let Some(canon) = PRIMITIVE_TYPES
        .iter()
        .find(|cand| collapse(cand) == collapsed)
    {
        return Some((canon, None));
    }
    PRIMITIVE_ALIASES
        .iter()
        .find(|(alias, _, _)| *alias == collapsed)
        .map(|(_, canon, implied)| (*canon, *implied))
}

fn promote_segmented_options(map: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    let Some(Value::Array(options)) = map.get_mut("options") else {
        return;
    };
    for (idx, opt) in options.iter_mut().enumerate() {
        let Some(text) = opt.as_str().map(str::to_owned) else {
            continue;
        };
        if log.apply(
            "repair_envelope_fields",
            &join_idx(path, idx),
            "string_option",
            "option_object",
        ) {
            *opt = json!({ "value": text.clone(), "label": text });
        }
    }
}

fn rename_alias_key(
    obj: &mut Map<String, Value>,
    from: &str,
    to: &str,
    path: &str,
    log: &mut RepairLog,
) {
    if !obj.contains_key(to)
        && obj.contains_key(from)
        && log.apply(
            "alias_creative_primitive_field",
            &join_key(path, to),
            from,
            to,
        )
    {
        if let Some(val) = obj.remove(from) {
            obj.insert(to.to_string(), val);
        }
    }
}

fn normalize_creative_primitive_fields(
    obj: &mut Map<String, Value>,
    node_type: &str,
    path: &str,
    log: &mut RepairLog,
) {
    let aliases: &[(&str, &str)] = match node_type {
        "heatmap_grid" => &[
            ("date_key", "date_field"),
            ("timestamp_field", "date_field"),
            ("day_field", "date_field"),
            ("metric_field", "value_field"),
            ("count_field", "value_field"),
            ("range_days", "days"),
            ("max_value", "scale_max"),
        ],
        "live_timer" => &[
            ("duration_seconds", "default_seconds"),
            ("seconds", "default_seconds"),
            ("default_duration", "default_seconds"),
            ("presets", "preset_seconds"),
            ("preset_durations", "preset_seconds"),
        ],
        "timeline" => &[
            ("date_key", "date_field"),
            ("timestamp_field", "date_field"),
            ("image_field", "media_field"),
            ("photo_field", "media_field"),
        ],
        "cover_shelf" => &[
            ("image_field", "cover_field"),
            ("artwork_field", "cover_field"),
            ("cols", "columns"),
        ],
        "kanban_board" => &[
            ("column_field", "group_field"),
            ("lane_field", "group_field"),
            ("status_field", "group_field"),
        ],
        "quadrant_board" => &[("labels", "quadrant_labels"), ("title", "label")],
        "stamp_grid" => &[
            ("date_key", "date_field"),
            ("timestamp_field", "date_field"),
            ("target", "target_count"),
            ("goal", "target_count"),
            ("count", "target_count"),
            ("icon", "stamp_icon"),
        ],
        "random_picker" => &[
            ("choices", "options"),
            ("items", "options"),
            ("cta", "button_label"),
            ("action_label", "button_label"),
        ],
        "media_gallery" => &[
            ("image_field", "media_field"),
            ("photo_field", "media_field"),
            ("attachment_field", "media_field"),
            ("cols", "columns"),
        ],
        _ => &[],
    };
    for &(from, to) in aliases {
        rename_alias_key(obj, from, to, path, log);
    }
}

/// Lower the friendly text-node vocabulary seen in patch drafts.
///
/// The canonical `Text` node requires `content` and an optional `style`
/// (`headline`/`subheadline`/`body`/`caption`/`monospace`). Models instead
/// emit `text`/`title` carriers plus `level` or `variant:"title"`. Map those
/// losslessly onto the canonical fields; canonical nodes are untouched.
fn normalize_text_node_dialect(
    obj: &mut Map<String, Value>,
    node_type: &str,
    path: &str,
    log: &mut RepairLog,
) {
    if node_type != "text" {
        return;
    }

    if !obj.contains_key("content") {
        // `label` is a last-resort carrier: the captured G24 run3 round-7 retry
        // collapsed paragraph body text onto `label` after the missing-label
        // error. An explicitly typed `text` node has no label slot, so when no
        // earlier content carrier exists the string is the node body.
        for carrier in ["text", "copy", "message", "value", "title", "label"] {
            let Some(val) = obj.get(carrier).cloned() else {
                continue;
            };
            if !val.is_string() {
                continue;
            }
            // Identity-critical required-field move: record telemetry when the
            // cap allows, but always move the value so a saturated repair log
            // can never leave an explicitly typed `text` node without the
            // required `content` and reject the whole patch. Same contract as
            // alias_string_heading_key and the G14/G25 identity renames.
            log.apply(
                "normalize_text_content_alias",
                &join_key(path, carrier),
                carrier,
                "content",
            );
            obj.remove(carrier);
            obj.insert("content".to_string(), val);
            break;
        }
    }

    if obj.contains_key("style") {
        return;
    }

    let style_from_variant = obj
        .get("variant")
        .and_then(Value::as_str)
        .map(collapse)
        .and_then(|c| match c.as_str() {
            "title" | "heading" | "headline" | "h1" => Some("headline"),
            "subtitle" | "subheading" | "subheadline" | "h2" => Some("subheadline"),
            "caption" | "small" | "footnote" | "hint" => Some("caption"),
            "mono" | "monospace" | "code" => Some("monospace"),
            "body" | "paragraph" | "p" => Some("body"),
            _ => None,
        });

    let style_from_level = obj
        .get("level")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
        })
        .map(|level| match level {
            1 => "headline",
            2 => "subheadline",
            3 => "subheadline",
            _ => "body",
        });

    let style = style_from_variant.or(style_from_level);
    if let Some(style) = style {
        if log.apply(
            "normalize_text_style_alias",
            &join_key(path, "style"),
            "level_or_variant",
            style,
        ) {
            obj.insert("style".to_string(), Value::String(style.to_string()));
            // These were the consumed style carriers; drop them so the lowered
            // node contains only canonical fields plus the preserved content.
            obj.remove("variant");
            obj.remove("level");
        }
    }
}

/// Move a string carrier `from` onto canonical key `to` when `to` is absent.
/// Canonical values always win. The move is identity-critical (a missing
/// required field rejects the whole patch), so the repair is recorded for
/// telemetry but the value is moved even if the per-round log is saturated,
/// matching the G14/G25 identity-rename contract.
fn alias_string_heading_key(
    obj: &mut Map<String, Value>,
    from: &str,
    to: &str,
    path: &str,
    code: &str,
    log: &mut RepairLog,
) {
    if obj.contains_key(to) {
        return;
    }
    let Some(value) = obj.get(from) else {
        return;
    };
    if !value.is_string() {
        return;
    }
    log.apply(code, &join_key(path, to), from, to);
    if let Some(moved) = obj.remove(from) {
        obj.insert(to.to_string(), moved);
    }
}

/// Captured G24 run3 insert-tree dialect: nested `metric_card` children carried
/// their heading in the generic `title` carrier (canonical `MetricCard.label`
/// is required) and their secondary line in `caption` (canonical
/// `subtitle`). The update path already rewrites `title` -> `label` for
/// label-headed base nodes (G25), but insert/replace trees normalize through
/// [`normalize_view_node_json`] without a type-aware heading alias, so the exact
/// captured `ui.insert_node` failed with `missing field label`. Only the
/// metric-card shape is touched and canonical keys always win.
fn alias_metric_card_heading_dialect(
    obj: &mut Map<String, Value>,
    node_type: &str,
    path: &str,
    log: &mut RepairLog,
) {
    if node_type != "metric_card" {
        return;
    }
    alias_string_heading_key(
        obj,
        "title",
        "label",
        path,
        "normalize_metric_card_title_to_label",
        log,
    );
    alias_string_heading_key(
        obj,
        "caption",
        "subtitle",
        path,
        "normalize_metric_card_caption_to_subtitle",
        log,
    );
}

/// Lower the captured G24 `stat_row`/`items` metric dialect to a canonical
/// `metric_grid` of `metric_card` children.
///
/// The model emits either `{type:"stat_row", items:[{label,value,hint?}]}` or a
/// `metric_grid` whose entries live under `items` instead of `children`. Both are
/// the same metric-card row; map each entry to `{type:"metric_card",label,value,
/// subtitle:hint}`. Only the metric/stat shapes are touched and an existing
/// non-empty `children` slot wins, so canonical payloads are unchanged.
fn normalize_stat_row_items(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    let raw_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
    let collapsed_type = collapse(raw_type);
    let is_stat_row = collapsed_type == "statrow" || collapsed_type == "stat";
    let is_metric_grid = collapsed_type == "metricgrid";
    if !(is_stat_row || is_metric_grid) {
        return;
    }
    let Some(items) = obj.get("items").and_then(Value::as_array) else {
        return;
    };
    if items.is_empty() {
        return;
    }
    let has_children = obj
        .get("children")
        .and_then(Value::as_array)
        .is_some_and(|children| !children.is_empty());
    if has_children {
        return;
    }
    let mut children = Vec::with_capacity(items.len());
    for item in items {
        let Some(entry) = item.as_object() else {
            // A non-object entry is not a metric card; leave the payload for
            // the strict contract rather than inventing structure.
            return;
        };
        let (Some(label), Some(value)) = (
            entry.get("label").and_then(Value::as_str),
            entry.get("value").and_then(Value::as_str),
        ) else {
            return;
        };
        let mut card = Map::new();
        card.insert("type".to_string(), Value::String("metric_card".to_string()));
        card.insert("label".to_string(), Value::String(label.to_string()));
        card.insert("value".to_string(), Value::String(value.to_string()));
        if let Some(subtitle) = entry
            .get("hint")
            .or_else(|| entry.get("subtitle"))
            .and_then(Value::as_str)
        {
            card.insert("subtitle".to_string(), Value::String(subtitle.to_string()));
        }
        if let Some(tone) = entry.get("tone").cloned() {
            card.insert("tone".to_string(), tone);
        }
        children.push(Value::Object(card));
    }
    if log.apply(
        "normalize_stat_row_items_to_metric_grid",
        &join_key(path, "items"),
        if is_stat_row {
            "stat_row"
        } else {
            "metric_grid_items"
        },
        "metric_grid.children",
    ) {
        if is_stat_row {
            obj.insert("type".to_string(), Value::String("metric_grid".to_string()));
        }
        obj.remove("items");
        obj.insert("children".to_string(), Value::Array(children));
    }
}

/// Lower a **leaf** metric dialect `{type:"stat", label, value}` to the
/// canonical `metric_card`.
///
/// [`normalize_stat_row_items`] handles the row/grid container shapes that carry
/// non-empty `items`; the captured G24 first call instead emits individual
/// leaf `stat` nodes (one per metric) nested in a titled card. A leaf stat with
/// a scalar `value` is semantically exactly a metric card. Numeric and boolean
/// values are rendered as strings because [`holm_ir::MetricCard`] `value` is a
/// display `String`.
///
/// A non-scalar (object/array) value is not touched here: in the production
/// tool path `metric_bindings::resolve_aggregate_bindings` has already lowered
/// `{aggregate:{...}}` to a real numeric string. If such an object reaches this
/// point (direct normalization call), leaving it intact lets the strict contract
/// report the unsupported shape instead of us inventing a display value.
fn normalize_leaf_stat_to_metric_card(
    obj: &mut Map<String, Value>,
    path: &str,
    log: &mut RepairLog,
) {
    let raw_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
    if collapse(raw_type) != "stat" {
        return;
    }
    // A stat carrying a non-empty `items` array is a row container handled above.
    if obj
        .get("items")
        .and_then(Value::as_array)
        .is_some_and(|items| !items.is_empty())
    {
        return;
    }
    // MetricCard requires a label. Without one the strict contract should drive
    // the repair/error path; do not fabricate a label.
    let has_label = obj
        .get("label")
        .and_then(Value::as_str)
        .is_some_and(|label| !label.trim().is_empty());
    if !has_label {
        return;
    }

    // Coerce a scalar value to its canonical string form. Object/array values
    // (e.g. an unresolved aggregate binding) are left untouched.
    let scalar_value: Option<String> = match obj.get("value") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => n
            .as_f64()
            .map(crate::metric_bindings::format_metric_number)
            .or_else(|| Some(n.to_string())),
        Some(Value::Bool(b)) => Some(b.to_string()),
        Some(Value::Null) => Some(String::new()),
        _ => None,
    };
    let Some(value_str) = scalar_value else {
        return;
    };

    if log.apply(
        "normalize_leaf_stat_to_metric_card",
        &join_key(path, "type"),
        "stat",
        "metric_card",
    ) {
        obj.insert("type".to_string(), Value::String("metric_card".to_string()));
        obj.insert("value".to_string(), Value::String(value_str));
    }
}

fn normalize_view_node_json(
    node: &mut Value,
    _expected_type: Option<&str>,
    path: &str,
    used_ids: &mut BTreeSet<String>,
    counter: &mut usize,
    log: &mut RepairLog,
) {
    if let Value::String(text) = node {
        if log.apply("repair_envelope_fields", path, "string_node", "text_node") {
            let id = next_unique_json_id("text", used_ids, counter);
            *node = json!({
                "id": id,
                "type": "text",
                "content": text
            });
        }
        return;
    }

    let Some(obj) = node.as_object_mut() else {
        return;
    };

    // Captured G24 calls emit a generic container `"card"` carrying a heading
    // plus non-empty `children` but no metric `value`. The primitive alias table
    // maps bare `card` to `metric_card` (which requires label/value and has no
    // child slot), rejecting the payload with `missing field label` for a
    // `title` heading (run3 round 6) or `missing field value` for a `label`
    // heading (run3 round 7). A card whose body is a child stack and which has
    // no `value` is semantically a `section` regardless of whether its heading is
    // `title` or `label`; lower it before primitive aliasing so the children
    // survive slot recursion and the text dialect repair. A card that carries
    // `value` is a real metric card and keeps the metric_card mapping unchanged.
    let raw_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
    let is_container_card = collapse(raw_type) == "card"
        && !obj.contains_key("value")
        && obj
            .get("children")
            .and_then(Value::as_array)
            .is_some_and(|children| !children.is_empty());
    if is_container_card
        && log.apply(
            "normalize_card_container_to_section",
            &join_key(path, "type"),
            "card_with_children",
            "section",
        )
    {
        obj.insert("type".to_string(), Value::String("section".to_string()));
        // `Section` heads with `title`. A `label` heading on the lowered
        // container is the same text; an explicit `title` already wins.
        if !obj.contains_key("title") && obj.get("label").is_some_and(Value::is_string) {
            if let Some(label) = obj.remove("label") {
                log.apply(
                    "normalize_card_container_label_to_title",
                    &join_key(path, "title"),
                    "label",
                    "title",
                );
                obj.insert("title".to_string(), label);
            }
        }
    }

    // Captured G24 metric dialect: stat_row/items or metric_grid/items ->
    // metric_grid.children[metric_card] (hint -> subtitle). Runs before primitive
    // aliasing so `stat_row` is lowered to a canonical container type.
    normalize_stat_row_items(obj, path, log);

    // Captured G24 first-call leaf dialect: a single `{type:"stat",label,value}`
    // (no items) is a metric card. Lower it to `metric_card`; scalar values are
    // stringified because MetricCard.value is a display string. Aggregate
    // binding objects are resolved by the storage-aware tool layer first; a
    // residual object is intentionally left for the strict contract.
    normalize_leaf_stat_to_metric_card(obj, path, log);

    if let Some(type_str) = obj.get("type").and_then(Value::as_str).map(str::to_owned) {
        if let Some((canon, implied_field)) = canonical_primitive_type(&type_str) {
            if canon != type_str
                && log.apply(
                    "alias_primitive_type",
                    &join_key(path, "type"),
                    "primitive_alias",
                    "canonical_primitive",
                )
            {
                obj.insert("type".to_string(), Value::String(canon.to_string()));
                if let Some((field_key, field_val)) = implied_field {
                    if !obj.contains_key(field_key)
                        && log.apply(
                            "alias_primitive_type",
                            &join_key(path, field_key),
                            "missing",
                            "canonical_enum_variant",
                        )
                    {
                        obj.insert(field_key.to_string(), Value::String(field_val.to_string()));
                    }
                }
            }
        }
    }

    let node_type = obj
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("node")
        .to_string();

    normalize_creative_primitive_fields(obj, &node_type, path, log);
    normalize_text_node_dialect(obj, &node_type, path, log);
    alias_metric_card_heading_dialect(obj, &node_type, path, log);

    if obj
        .get("id")
        .and_then(Value::as_str)
        .is_none_or(|s| s.trim().is_empty())
        && log.apply(
            "fill_default_node_id",
            &join_key(path, "id"),
            "missing",
            "generated_id",
        )
    {
        let id = next_unique_json_id(&node_type, used_ids, counter);
        obj.insert("id".to_string(), Value::String(id));
    }

    // Promote shorthand string action bindings (`"action": "open_create"` -> `{"action": "open_create"}`).
    for binding_key in [
        "action",
        "on_tap",
        "on_delete",
        "on_day_tap",
        "on_complete",
        "on_move",
        "on_stamp",
        "on_pick",
        "on_add",
    ] {
        if let Some(Value::String(action_id)) = obj.get(binding_key).cloned() {
            if log.apply(
                "repair_envelope_fields",
                &join_key(path, binding_key),
                "string",
                "action_binding",
            ) {
                let mut binding = json!({ "action": action_id });
                if binding_key == "action"
                    && matches!(node_type.as_str(), "button" | "icon_button" | "chip_item")
                    && obj.get("params").is_some_and(Value::is_object)
                    && log.apply(
                        "fold_sibling_action_params",
                        &join_key(path, "params"),
                        "sibling_params",
                        "action_binding_params",
                    )
                {
                    if let Some(params) = obj.remove("params") {
                        if let Some(map) = binding.as_object_mut() {
                            map.insert("params".to_string(), params);
                        }
                    }
                }
                obj.insert(binding_key.to_string(), binding);
            }
        }
        if let Some(Value::Object(binding)) = obj.get_mut(binding_key) {
            let bpath = join_key(path, binding_key);
            if let Some(Value::Object(params)) = binding.get_mut("params") {
                let ppath = join_key(&bpath, "params");
                unwrap_string_wrapped_record_id_key(
                    params,
                    "record_id",
                    &join_key(&ppath, "record_id"),
                    log,
                );
                unwrap_string_wrapped_record_id_key(params, "id", &join_key(&ppath, "id"), log);
            }
            normalize_expr_punctuation_map(binding, "params", &join_key(&bpath, "params"), log);
        }
    }

    normalize_template_expr_fields(obj, &node_type, path, log);

    match node_type.as_str() {
        "chip_item" => {
            normalize_bare_expr_field(obj, "active", &join_key(path, "active"), log);
        }
        "button" | "icon_button" => {
            normalize_bare_expr_field(obj, "disabled", &join_key(path, "disabled"), log);
        }
        "list" => {
            if let Some(Value::String(ref_id)) = obj.get("item_template").cloned() {
                let matched_idx =
                    obj.get("children")
                        .and_then(Value::as_array)
                        .and_then(|children| {
                            children.iter().position(|child| {
                                child.is_object()
                                    && child.get("id").and_then(Value::as_str)
                                        == Some(ref_id.as_str())
                            })
                        });
                if let Some(idx) = matched_idx {
                    if log.apply(
                        "resolve_list_item_template_ref",
                        &join_key(path, "item_template"),
                        "string_ref",
                        "node_object",
                    ) {
                        let lifted = obj.get_mut("children").and_then(|val| {
                            let arr = val.as_array_mut()?;
                            let node = arr.remove(idx);
                            Some((node, arr.is_empty()))
                        });
                        if let Some((template_node, is_empty)) = lifted {
                            obj.insert("item_template".to_string(), template_node);
                            if is_empty {
                                obj.remove("children");
                            }
                        }
                    }
                }
            }
            if let Some(tmpl) = obj.get_mut("item_template") {
                if !tmpl.is_string() {
                    normalize_view_node_json(
                        tmpl,
                        Some("record_row"),
                        &join_key(path, "item_template"),
                        used_ids,
                        counter,
                        log,
                    );
                }
            }
            let empty_path = join_key(path, "empty_state");
            if let Some(empty) = obj.get_mut("empty_state") {
                normalize_view_node_json(
                    empty,
                    Some("empty_state"),
                    &empty_path,
                    used_ids,
                    counter,
                    log,
                );
            }
        }
        "page" => {
            promote_child_slot(obj, "toolbar", None, path, used_ids, counter, log);
            promote_child_slot(obj, "children", None, path, used_ids, counter, log);
        }
        "metric_grid" => {
            promote_child_slot(
                obj,
                "children",
                Some("metric_card"),
                path,
                used_ids,
                counter,
                log,
            );
        }
        "action_chips" => {
            promote_child_slot(
                obj,
                "children",
                Some("chip_item"),
                path,
                used_ids,
                counter,
                log,
            );
            let custom_form_path = join_key(path, "custom_form");
            if let Some(custom_form) = obj.get_mut("custom_form") {
                if !custom_form.is_null() {
                    normalize_view_node_json(
                        custom_form,
                        Some("form"),
                        &custom_form_path,
                        used_ids,
                        counter,
                        log,
                    );
                }
            }
        }
        "form" => {
            unwrap_string_wrapped_record_id(obj, &join_key(path, "record_id"), log);
            normalize_expr_punctuation_field(obj, "record_id", &join_key(path, "record_id"), log);
            let is_edit_mode = obj
                .get("mode")
                .and_then(Value::as_str)
                .map(str::trim)
                .is_some_and(|m| m.eq_ignore_ascii_case("edit"));
            let missing_record_id = obj
                .get("record_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .is_none_or(str::is_empty);
            if is_edit_mode
                && missing_record_id
                && log.apply(
                    "normalize_edit_form_missing_record_id",
                    &join_key(path, "record_id"),
                    "missing",
                    "{{params.record_id}}",
                )
            {
                obj.insert(
                    "record_id".to_string(),
                    Value::String("{{params.record_id}}".to_string()),
                );
            }
            if let Some(Value::Object(binding)) = obj.get("submit_action").cloned() {
                if let Some(Value::String(action_id)) = binding.get("action") {
                    let (can_unwrap, from_kind) = match binding.get("params") {
                        None | Some(Value::Null) => (true, "action_binding"),
                        Some(Value::Object(map)) if map.is_empty() => (true, "action_binding"),
                        // Preserve `params.record_id` so Gate diagnostics catch misbound edit forms
                        // instead of silently dropping identity params.
                        Some(Value::Object(map)) if !map.contains_key("record_id") => {
                            (true, "action_binding_non_id_params")
                        }
                        Some(_) => (false, "action_binding_with_record_id"),
                    };
                    if can_unwrap
                        && log.apply(
                            "repair_envelope_fields",
                            &join_key(path, "submit_action"),
                            from_kind,
                            "string",
                        )
                    {
                        obj.insert(
                            "submit_action".to_string(),
                            Value::String(action_id.clone()),
                        );
                    }
                }
            }
            promote_child_slot(
                obj,
                "children",
                Some("field_input"),
                path,
                used_ids,
                counter,
                log,
            );
        }
        "section" | "v_stack" | "h_stack" => {
            promote_child_slot(obj, "children", None, path, used_ids, counter, log);
        }
        "layout_frame" => {
            // Item109 P1-1 live run: `tabs` is aliased to `layout_frame` with
            // its panes in `children`, but this arm was missing, so the panes
            // were never recursed / id-filled and strict parse failed with
            // `missing field id`. Recurse the frame child slot like section.
            promote_child_slot(obj, "children", None, path, used_ids, counter, log);
        }
        "segmented_control" => {
            promote_segmented_options(obj, &join_key(path, "options"), log);
        }
        _ => {}
    }
}

fn promote_child_slot(
    parent: &mut Map<String, Value>,
    slot_key: &str,
    expected_child_type: Option<&str>,
    parent_path: &str,
    used_ids: &mut BTreeSet<String>,
    counter: &mut usize,
    log: &mut RepairLog,
) {
    let slot_path = join_key(parent_path, slot_key);
    if let Some(val) = parent.get_mut(slot_key) {
        if val.is_object() && log.apply("repair_envelope_fields", &slot_path, "object", "array") {
            let single = std::mem::replace(val, Value::Null);
            *val = Value::Array(vec![single]);
        }
        if let Value::Array(children) = val {
            for (idx, child) in children.iter_mut().enumerate() {
                normalize_view_node_json(
                    child,
                    expected_child_type,
                    &join_idx(&slot_path, idx),
                    used_ids,
                    counter,
                    log,
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// IR level (L1): minimal safe repair of the deserialized candidate
// ---------------------------------------------------------------------------------------------

/// Applies only the explicit §1.4.2 minimal repairs (exact icon aliases, duplicate
/// segmented options, and an out-of-range default for newly introduced segmented state).
///
/// Semantic edits that are not in the approved rule table (promoting views, inventing metadata,
/// adding form inputs/mappings, swapping bounds, filling visible copy, or sanitizing IDs) are
/// deliberately left to the unchanged Gates 1..=4 and model self-healing.
pub fn auto_repair_candidate_ir(
    base_ir: Option<&IslandIr>,
    ir: &mut IslandIr,
) -> Vec<AppliedRepair> {
    auto_repair_candidate_ir_with_budget(base_ir, ir, MAX_REPAIRS_PER_ROUND)
}

/// Same as [`auto_repair_candidate_ir`], but spends at most `max_repairs` from the enclosing
/// Step Loop round's shared repair budget.
pub fn auto_repair_candidate_ir_with_budget(
    base_ir: Option<&IslandIr>,
    ir: &mut IslandIr,
    max_repairs: usize,
) -> Vec<AppliedRepair> {
    let mut log = RepairLog::with_limit(max_repairs.min(MAX_REPAIRS_PER_ROUND));
    repair_candidate_ir(base_ir, ir, &mut log);
    log.into_repairs()
}

pub(crate) fn repair_candidate_ir(
    base_ir: Option<&IslandIr>,
    ir: &mut IslandIr,
    log: &mut RepairLog,
) {
    if !is_whitelisted_icon(&ir.meta.icon) {
        if let Some(alias) = alias_icon(&ir.meta.icon) {
            if log.apply(
                "alias_icon_name",
                "meta.icon",
                "unknown_icon",
                "whitelisted_icon",
            ) {
                ir.meta.icon = alias.to_string();
            }
        }
    }

    // When patching an existing island, never disturb views/actions/queries that this round left untouched.
    if let Some(base) = base_ir {
        if ir.views == base.views && ir.actions == base.actions && ir.queries == base.queries {
            return;
        }
    }

    let mut segmented_bindings: Vec<SegmentedBinding> = Vec::new();
    let view_ids: Vec<String> = ir.views.keys().cloned().collect();
    for view_id in view_ids {
        let is_untouched_view = base_ir
            .and_then(|b| b.views.get(&view_id))
            .is_some_and(|bv| ir.views.get(&view_id) == Some(bv));
        if is_untouched_view {
            continue;
        }
        if let Some(root) = ir.views.get_mut(&view_id) {
            let mut walker = IrRepairWalker {
                segmented_bindings: &mut segmented_bindings,
                log,
            };
            walker.repair_node(root, &join_key("views", &view_id));
        }
    }
    clamp_segmented_defaults(base_ir, ir, &segmented_bindings, log);
    sync_blank_segmented_filters(ir, &segmented_bindings, log);
    normalize_query_compute_refs_in_ir(ir, log);
    repair_action_data_literals(ir, log);
    repair_validate_field_ids(ir, log);
    repair_edit_flow_closure(base_ir, ir, log);
    repair_item_record_id_aliases_scoped(base_ir, ir, log);
    repair_action_bare_identifiers(ir, log);
}

/// Item129 A4: closes edit-form and list-tap navigation loops deterministically across
/// top-level and nested views:
/// 1. Fills missing/blank `record_id` on `FormMode::Edit` with `"{{params.record_id}}"`.
/// 2. Rewrites `form.record_id` on edit-form `submit_action` `UpdateRecord`/`DeleteRecord`
///    steps to `"form._id"` when the entity has no `record_id` field.
/// 3. Copies `params["id"]` -> `params["record_id"]` on `Navigate` steps targeting an edit view.
/// 4. Binds missing `on_tap` on nested or top-level `List` `RecordRow` templates when the island
///    declares an `edit` Form for that local entity, wiring `{"record_id": "{{item._id}}"}` (plus
///    `"id": "{{item._id}}"` if the target edit-nav action reads `args.id`).
fn repair_edit_flow_closure(base_ir: Option<&IslandIr>, ir: &mut IslandIr, log: &mut RepairLog) {
    let mut edit_views_by_view: BTreeMap<String, String> = BTreeMap::new();
    let mut edit_view_by_entity: BTreeMap<String, String> = BTreeMap::new();
    let mut edit_submit_actions: BTreeMap<String, String> = BTreeMap::new();

    let view_ids: Vec<String> = ir.views.keys().cloned().collect();
    for view_id in &view_ids {
        let is_untouched = base_ir
            .and_then(|b| b.views.get(view_id))
            .is_some_and(|bv| ir.views.get(view_id) == Some(bv));
        if let Some(root) = ir.views.get_mut(view_id) {
            collect_and_fill_edit_forms(
                root,
                view_id,
                &join_key("views", view_id),
                !is_untouched,
                &mut edit_views_by_view,
                &mut edit_view_by_entity,
                &mut edit_submit_actions,
                log,
            );
        }
    }

    if edit_views_by_view.is_empty() {
        return;
    }

    let entities_with_record_id: BTreeSet<String> = ir
        .schema
        .entities
        .iter()
        .filter(|(_, spec)| spec.fields.contains_key("record_id"))
        .map(|(eid, _)| eid.clone())
        .collect();

    // Close `form.record_id` -> `form._id` on edit-form submit actions, and copy
    // `params.id` -> `params.record_id` on Navigate steps targeting any edit view.
    let action_ids: Vec<String> = ir.actions.keys().cloned().collect();
    for aid in &action_ids {
        let is_untouched = base_ir
            .and_then(|b| b.actions.get(aid))
            .is_some_and(|ba| ir.actions.get(aid) == Some(ba));
        if is_untouched {
            continue;
        }
        let is_edit_submit = edit_submit_actions.contains_key(aid);
        if let Some(def) = ir.actions.get_mut(aid) {
            repair_edit_action_steps(
                &mut def.steps,
                &format!("actions.{aid}.steps"),
                is_edit_submit,
                &entities_with_record_id,
                &edit_views_by_view,
                log,
            );
        }
    }

    // Discover existing edit-nav actions by entity.
    let mut edit_nav_by_entity: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for (aid, def) in &ir.actions {
        if let Some((target_view, nav_arg_keys)) =
            find_navigate_to_edit_view(&def.steps, &edit_views_by_view)
        {
            if let Some(entity) = edit_views_by_view.get(&target_view) {
                edit_nav_by_entity
                    .entry(entity.clone())
                    .or_insert_with(|| (aid.clone(), nav_arg_keys));
            }
        }
    }

    // Collect local record-row queries' entity mapping (cross-island lists are read-only,
    // and grouped/aggregated summary lists do not expose row `_id`).
    let local_query_entities: BTreeMap<String, String> = ir
        .queries
        .iter()
        .filter(|(_, q)| {
            q.source_island_id.is_none() && q.group_by.is_none() && q.aggregate.is_empty()
        })
        .map(|(qid, q)| (qid.clone(), q.entity.clone()))
        .collect();

    // Identify which entities actually need a synthesized edit-nav action (only if a touched list
    // has a `record_row` missing `on_tap` for an entity with an edit view).
    let mut entities_needing_nav: BTreeSet<String> = BTreeSet::new();
    for view_id in &view_ids {
        let is_untouched = base_ir
            .and_then(|b| b.views.get(view_id))
            .is_some_and(|bv| ir.views.get(view_id) == Some(bv));
        if is_untouched {
            continue;
        }
        if let Some(root) = ir.views.get(view_id) {
            collect_list_entities_missing_on_tap(
                root,
                &local_query_entities,
                &edit_view_by_entity,
                &mut entities_needing_nav,
            );
        }
    }

    for entity in entities_needing_nav {
        if let Some((aid, ref mut arg_keys)) = edit_nav_by_entity.get_mut(&entity) {
            if arg_keys.is_empty() {
                let is_untouched = base_ir
                    .and_then(|b| b.actions.get(aid))
                    .is_some_and(|ba| ir.actions.get(aid) == Some(ba));
                if !is_untouched {
                    if let Some(def) = ir.actions.get_mut(aid) {
                        if ensure_edit_navigate_has_record_id_arg(
                            &mut def.steps,
                            &format!("actions.{aid}.steps"),
                            &edit_views_by_view,
                            log,
                        ) {
                            arg_keys.push("record_id".to_string());
                        }
                    }
                }
            }
            continue;
        }
        if let Some(edit_view_id) = edit_view_by_entity.get(&entity).cloned() {
            let mut candidate_aid = format!("open_{edit_view_id}");
            let mut suffix = 2usize;
            while ir.actions.contains_key(&candidate_aid) {
                candidate_aid = format!("open_{edit_view_id}_{suffix}");
                suffix += 1;
            }
            if log.apply(
                "repair_synthesize_edit_nav_action",
                &format!("actions.{candidate_aid}"),
                "missing_edit_nav_action",
                &edit_view_id,
            ) {
                let mut params = BTreeMap::new();
                params.insert("record_id".to_string(), "args.record_id".to_string());
                ir.actions.insert(
                    candidate_aid.clone(),
                    holm_ir::ActionDef {
                        confirm: None,
                        steps: vec![ActionStep::Navigate {
                            view_id: edit_view_id,
                            presentation: holm_ir::PresentationMode::Sheet,
                            params,
                        }],
                    },
                );
                edit_nav_by_entity.insert(entity, (candidate_aid, vec!["record_id".to_string()]));
            }
        }
    }

    if edit_nav_by_entity.is_empty() {
        return;
    }

    // Bind `on_tap` on any nested/top-level `List` `RecordRow` missing `on_tap`.
    for view_id in &view_ids {
        let is_untouched = base_ir
            .and_then(|b| b.views.get(view_id))
            .is_some_and(|bv| ir.views.get(view_id) == Some(bv));
        if is_untouched {
            continue;
        }
        if let Some(root) = ir.views.get_mut(view_id) {
            wire_missing_list_record_row_on_tap(
                root,
                &join_key("views", view_id),
                &local_query_entities,
                &edit_nav_by_entity,
                log,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_and_fill_edit_forms(
    node: &mut ViewNode,
    view_id: &str,
    path: &str,
    allow_mutate: bool,
    edit_views_by_view: &mut BTreeMap<String, String>,
    edit_view_by_entity: &mut BTreeMap<String, String>,
    edit_submit_actions: &mut BTreeMap<String, String>,
    log: &mut RepairLog,
) {
    if let ViewNodeKind::Form {
        entity,
        mode: holm_ir::FormMode::Edit,
        record_id,
        submit_action,
        ..
    } = &mut node.kind
    {
        edit_views_by_view
            .entry(view_id.to_string())
            .or_insert_with(|| entity.clone());
        edit_view_by_entity
            .entry(entity.clone())
            .or_insert_with(|| view_id.to_string());
        edit_submit_actions
            .entry(submit_action.clone())
            .or_insert_with(|| entity.clone());
        let missing = record_id
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty);
        if allow_mutate
            && missing
            && log.apply(
                "repair_edit_form_missing_record_id",
                &join_key(path, "record_id"),
                "missing",
                "{{params.record_id}}",
            )
        {
            *record_id = Some("{{params.record_id}}".to_string());
        }
    }
    for_each_child_node_mut(node, |slot, child| {
        collect_and_fill_edit_forms(
            child,
            view_id,
            &join_key(path, slot),
            allow_mutate,
            edit_views_by_view,
            edit_view_by_entity,
            edit_submit_actions,
            log,
        );
    });
}

fn for_each_child_node_mut<F>(node: &mut ViewNode, mut f: F)
where
    F: FnMut(&str, &mut ViewNode),
{
    match &mut node.kind {
        ViewNodeKind::Page {
            toolbar, children, ..
        } => {
            for (idx, child) in toolbar.iter_mut().enumerate() {
                f(&format!("toolbar[{idx}]"), child);
            }
            for (idx, child) in children.iter_mut().enumerate() {
                f(&format!("children[{idx}]"), child);
            }
        }
        ViewNodeKind::Section { children, .. }
        | ViewNodeKind::VStack { children, .. }
        | ViewNodeKind::HStack { children, .. }
        | ViewNodeKind::MetricGrid { children, .. }
        | ViewNodeKind::Form { children, .. }
        | ViewNodeKind::LayoutFrame { children, .. } => {
            for (idx, child) in children.iter_mut().enumerate() {
                f(&format!("children[{idx}]"), child);
            }
        }
        ViewNodeKind::ActionChips {
            children,
            custom_form,
            ..
        } => {
            for (idx, child) in children.iter_mut().enumerate() {
                f(&format!("children[{idx}]"), child);
            }
            if let Some(form) = custom_form.as_deref_mut() {
                f("custom_form", form);
            }
        }
        ViewNodeKind::List {
            item_template,
            empty_state,
            ..
        } => {
            f("item_template", item_template.as_mut());
            f("empty_state", empty_state.as_mut());
        }
        ViewNodeKind::Timeline {
            empty_state: Some(empty),
            ..
        }
        | ViewNodeKind::CoverShelf {
            empty_state: Some(empty),
            ..
        }
        | ViewNodeKind::MediaGallery {
            empty_state: Some(empty),
            ..
        } => {
            f("empty_state", empty.as_mut());
        }
        _ => {}
    }
}

fn repair_edit_action_steps(
    steps: &mut [ActionStep],
    path: &str,
    is_edit_submit: bool,
    entities_with_record_id: &BTreeSet<String>,
    edit_views_by_view: &BTreeMap<String, String>,
    log: &mut RepairLog,
) {
    for (idx, step) in steps.iter_mut().enumerate() {
        let step_path = join_idx(path, idx);
        match step {
            ActionStep::Navigate {
                view_id, params, ..
            } => {
                if edit_views_by_view.contains_key(view_id) && !params.contains_key("record_id") {
                    if let Some(id_expr) = params.get("id").cloned() {
                        if log.apply(
                            "repair_edit_navigate_record_id",
                            &join_key(&step_path, "params.record_id"),
                            "params.id_only",
                            "params.record_id",
                        ) {
                            params.insert("record_id".to_string(), id_expr);
                        }
                    }
                }
            }
            ActionStep::UpdateRecord {
                entity, record_id, ..
            }
            | ActionStep::DeleteRecord {
                entity, record_id, ..
            } => {
                if is_edit_submit && !entities_with_record_id.contains(entity.as_str()) {
                    let trimmed = record_id.trim();
                    let unwrapped = trimmed
                        .strip_prefix("{{")
                        .and_then(|s| s.strip_suffix("}}"))
                        .map(str::trim)
                        .unwrap_or(trimmed);
                    if unwrapped == "form.record_id"
                        && log.apply(
                            "repair_edit_submit_form_record_id",
                            &join_key(&step_path, "record_id"),
                            "form.record_id",
                            "form._id",
                        )
                    {
                        *record_id = "form._id".to_string();
                    }
                }
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                repair_edit_action_steps(
                    then,
                    &join_key(&step_path, "then"),
                    is_edit_submit,
                    entities_with_record_id,
                    edit_views_by_view,
                    log,
                );
                repair_edit_action_steps(
                    else_steps,
                    &join_key(&step_path, "else_steps"),
                    is_edit_submit,
                    entities_with_record_id,
                    edit_views_by_view,
                    log,
                );
            }
            _ => {}
        }
    }
}

fn find_navigate_to_edit_view(
    steps: &[ActionStep],
    edit_views_by_view: &BTreeMap<String, String>,
) -> Option<(String, Vec<String>)> {
    for step in steps {
        match step {
            ActionStep::Navigate {
                view_id, params, ..
            } if edit_views_by_view.contains_key(view_id) => {
                let mut arg_keys: Vec<String> = Vec::new();
                for expr in params.values() {
                    let trimmed = expr.trim();
                    let unwrapped = trimmed
                        .strip_prefix("{{")
                        .and_then(|s| s.strip_suffix("}}"))
                        .map(str::trim)
                        .unwrap_or(trimmed);
                    if let Some(k) = unwrapped.strip_prefix("args.") {
                        if !k.is_empty() && !k.contains('.') && !arg_keys.iter().any(|x| x == k) {
                            arg_keys.push(k.to_string());
                        }
                    }
                }
                return Some((view_id.clone(), arg_keys));
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                if let Some(found) = find_navigate_to_edit_view(then, edit_views_by_view)
                    .or_else(|| find_navigate_to_edit_view(else_steps, edit_views_by_view))
                {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn ensure_edit_navigate_has_record_id_arg(
    steps: &mut [ActionStep],
    path: &str,
    edit_views_by_view: &BTreeMap<String, String>,
    log: &mut RepairLog,
) -> bool {
    for (idx, step) in steps.iter_mut().enumerate() {
        let step_path = join_idx(path, idx);
        match step {
            ActionStep::Navigate {
                view_id, params, ..
            } if edit_views_by_view.contains_key(view_id) && !params.contains_key("record_id") => {
                if log.apply(
                    "repair_edit_navigate_record_id",
                    &join_key(&step_path, "params.record_id"),
                    "missing",
                    "args.record_id",
                ) {
                    params.insert("record_id".to_string(), "args.record_id".to_string());
                    return true;
                }
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                if ensure_edit_navigate_has_record_id_arg(
                    then,
                    &join_key(&step_path, "then"),
                    edit_views_by_view,
                    log,
                ) || ensure_edit_navigate_has_record_id_arg(
                    else_steps,
                    &join_key(&step_path, "else_steps"),
                    edit_views_by_view,
                    log,
                ) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn collect_list_entities_missing_on_tap(
    node: &ViewNode,
    local_query_entities: &BTreeMap<String, String>,
    edit_view_by_entity: &BTreeMap<String, String>,
    out: &mut BTreeSet<String>,
) {
    if let ViewNodeKind::List {
        data,
        item_template,
        ..
    } = &node.kind
    {
        if let Some(entity) = data
            .strip_prefix("queries.")
            .and_then(|qid| local_query_entities.get(qid))
        {
            if edit_view_by_entity.contains_key(entity) {
                if let ViewNodeKind::RecordRow { on_tap: None, .. } = &item_template.kind {
                    out.insert(entity.clone());
                }
            }
        }
    }
    for (_, child) in node.all_child_nodes() {
        collect_list_entities_missing_on_tap(child, local_query_entities, edit_view_by_entity, out);
    }
}

fn wire_missing_list_record_row_on_tap(
    node: &mut ViewNode,
    path: &str,
    local_query_entities: &BTreeMap<String, String>,
    edit_nav_by_entity: &BTreeMap<String, (String, Vec<String>)>,
    log: &mut RepairLog,
) {
    if let ViewNodeKind::List {
        data,
        item_template,
        ..
    } = &mut node.kind
    {
        if let Some(entity) = data
            .strip_prefix("queries.")
            .and_then(|qid| local_query_entities.get(qid))
        {
            if let Some((action_id, arg_keys)) = edit_nav_by_entity.get(entity) {
                if let ViewNodeKind::RecordRow { on_tap, .. } = &mut item_template.kind {
                    if on_tap.is_none()
                        && log.apply(
                            "repair_list_record_row_edit_on_tap",
                            &join_key(path, "item_template.on_tap"),
                            "missing",
                            action_id,
                        )
                    {
                        let mut params = BTreeMap::new();
                        params.insert("record_id".to_string(), "{{item._id}}".to_string());
                        for key in arg_keys {
                            params.insert(key.clone(), "{{item._id}}".to_string());
                        }
                        *on_tap = Some(holm_ir::ActionBinding {
                            action: action_id.clone(),
                            params,
                        });
                    }
                }
            }
        }
    }
    for_each_child_node_mut(node, |slot, child| {
        wire_missing_list_record_row_on_tap(
            child,
            &join_key(path, slot),
            local_query_entities,
            edit_nav_by_entity,
            log,
        );
    });
}

/// Deterministically qualifies bare identifiers inside `actions.*.steps` expressions with
/// `form.<field>` (when referenced by a Form's `submit_action`) or `args.<param>` (when supplied
/// by a caller's `ActionBinding.params`), without modifying string literals, function names,
/// keywords, or already-prefixed paths.
fn repair_action_bare_identifiers(ir: &mut IslandIr, log: &mut RepairLog) {
    let mut form_fields_by_action: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut call_params_by_action: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for root in ir.views.values() {
        collect_action_scopes_from_node(
            root,
            &ir.schema.entities,
            &mut form_fields_by_action,
            &mut call_params_by_action,
        );
    }

    let action_ids: Vec<String> = ir.actions.keys().cloned().collect();
    for action_id in action_ids {
        let form_fields = form_fields_by_action
            .get(&action_id)
            .cloned()
            .unwrap_or_default();
        let call_params = call_params_by_action
            .get(&action_id)
            .cloned()
            .unwrap_or_default();
        if form_fields.is_empty() && call_params.is_empty() {
            continue;
        }
        if let Some(action_def) = ir.actions.get_mut(&action_id) {
            rewrite_action_steps_idents(
                &mut action_def.steps,
                &format!("actions.{action_id}.steps"),
                &form_fields,
                &call_params,
                log,
            );
        }
    }
}

fn collect_action_scopes_from_node(
    node: &ViewNode,
    entities: &BTreeMap<String, holm_ir::EntitySpec>,
    form_fields_by_action: &mut BTreeMap<String, BTreeSet<String>>,
    call_params_by_action: &mut BTreeMap<String, BTreeSet<String>>,
) {
    match &node.kind {
        ViewNodeKind::Form {
            entity,
            submit_action,
            children,
            ..
        } => {
            let entry = form_fields_by_action
                .entry(submit_action.clone())
                .or_default();
            if let Some(spec) = entities.get(entity) {
                for field_name in spec.fields.keys() {
                    entry.insert(field_name.clone());
                }
            }
            for child in children {
                collect_form_input_fields(child, entry);
            }
        }
        ViewNodeKind::RecordRow {
            on_tap: Some(b), ..
        }
        | ViewNodeKind::EmptyState {
            action: Some(b), ..
        }
        | ViewNodeKind::List {
            on_delete: Some(b), ..
        } => {
            record_binding_params(b, call_params_by_action);
        }
        ViewNodeKind::ChipItem { action, .. }
        | ViewNodeKind::Button { action, .. }
        | ViewNodeKind::IconButton { action, .. } => {
            record_binding_params(action, call_params_by_action);
        }
        _ => {}
    }

    for (_, child) in node.all_child_nodes() {
        collect_action_scopes_from_node(
            child,
            entities,
            form_fields_by_action,
            call_params_by_action,
        );
    }
}

fn collect_form_input_fields(node: &ViewNode, out: &mut BTreeSet<String>) {
    if let ViewNodeKind::FieldInput { field, .. } = &node.kind {
        out.insert(field.clone());
    }
    for (_, child) in node.all_child_nodes() {
        collect_form_input_fields(child, out);
    }
}

fn record_binding_params(
    binding: &holm_ir::ActionBinding,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) {
    if !binding.params.is_empty() {
        let entry = out.entry(binding.action.clone()).or_default();
        for key in binding.params.keys() {
            entry.insert(key.clone());
        }
    }
}

fn rewrite_action_steps_idents(
    steps: &mut [holm_ir::ActionStep],
    path: &str,
    form_fields: &BTreeSet<String>,
    call_params: &BTreeSet<String>,
    log: &mut RepairLog,
) {
    for (idx, step) in steps.iter_mut().enumerate() {
        let spath = join_idx(path, idx);
        match step {
            holm_ir::ActionStep::Validate { condition, .. } => {
                rewrite_expr_field_in_place(
                    condition,
                    &join_key(&spath, "condition"),
                    form_fields,
                    call_params,
                    false,
                    log,
                );
            }
            holm_ir::ActionStep::SetState { value, .. } => {
                rewrite_expr_field_in_place(
                    value,
                    &join_key(&spath, "value"),
                    form_fields,
                    call_params,
                    false,
                    log,
                );
            }
            holm_ir::ActionStep::Branch {
                when,
                then,
                else_steps,
            } => {
                rewrite_expr_field_in_place(
                    when,
                    &join_key(&spath, "when"),
                    form_fields,
                    call_params,
                    false,
                    log,
                );
                rewrite_action_steps_idents(
                    then,
                    &join_key(&spath, "then"),
                    form_fields,
                    call_params,
                    log,
                );
                rewrite_action_steps_idents(
                    else_steps,
                    &join_key(&spath, "else_steps"),
                    form_fields,
                    call_params,
                    log,
                );
            }
            holm_ir::ActionStep::InsertRecord { data, .. } => {
                let keys: Vec<String> = data.keys().cloned().collect();
                for k in keys {
                    if let Some(expr) = data.get_mut(&k) {
                        rewrite_expr_field_in_place(
                            expr,
                            &format!("{spath}.data.{k}"),
                            form_fields,
                            call_params,
                            false,
                            log,
                        );
                    }
                }
            }
            holm_ir::ActionStep::UpdateRecord {
                record_id, data, ..
            } => {
                rewrite_expr_field_in_place(
                    record_id,
                    &join_key(&spath, "record_id"),
                    form_fields,
                    call_params,
                    true,
                    log,
                );
                let keys: Vec<String> = data.keys().cloned().collect();
                for k in keys {
                    if let Some(expr) = data.get_mut(&k) {
                        rewrite_expr_field_in_place(
                            expr,
                            &format!("{spath}.data.{k}"),
                            form_fields,
                            call_params,
                            false,
                            log,
                        );
                    }
                }
            }
            holm_ir::ActionStep::DeleteRecord { record_id, .. } => {
                rewrite_expr_field_in_place(
                    record_id,
                    &join_key(&spath, "record_id"),
                    form_fields,
                    call_params,
                    true,
                    log,
                );
            }
            holm_ir::ActionStep::Navigate { params, .. } => {
                let keys: Vec<String> = params.keys().cloned().collect();
                for k in keys {
                    if let Some(expr) = params.get_mut(&k) {
                        rewrite_expr_field_in_place(
                            expr,
                            &format!("{spath}.params.{k}"),
                            form_fields,
                            call_params,
                            true,
                            log,
                        );
                    }
                }
            }
            holm_ir::ActionStep::Dismiss
            | holm_ir::ActionStep::Toast { .. }
            | holm_ir::ActionStep::Haptic { .. }
            | holm_ir::ActionStep::NavigateIsland { .. }
            | holm_ir::ActionStep::DispatchIslandAction { .. }
            | holm_ir::ActionStep::InsertCrossIslandRecord { .. } => {}
        }
    }
}

fn rewrite_expr_field_in_place(
    raw: &mut String,
    path: &str,
    form_fields: &BTreeSet<String>,
    call_params: &BTreeSet<String>,
    prefer_args: bool,
    log: &mut RepairLog,
) {
    let rewritten = if raw.contains("{{") {
        rewrite_template_expr_idents(raw, form_fields, call_params, prefer_args)
    } else {
        rewrite_bare_expr_idents(raw, form_fields, call_params, prefer_args)
    };
    if let Some(next) = rewritten {
        if next != *raw
            && log.apply(
                "qualify_action_ident",
                path,
                "bare_ident",
                "namespaced_ident",
            )
        {
            *raw = next;
        }
    }
}

fn rewrite_template_expr_idents(
    raw: &str,
    form_fields: &BTreeSet<String>,
    call_params: &BTreeSet<String>,
    prefer_args: bool,
) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut changed = false;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open + 2]);
        let after_open = &rest[open + 2..];
        let close = after_open.find("}}")?;
        let inner = &after_open[..close];
        if let Some(fixed) = rewrite_bare_expr_idents(inner, form_fields, call_params, prefer_args)
        {
            out.push_str(&fixed);
            changed = true;
        } else {
            out.push_str(inner);
        }
        out.push_str("}}");
        rest = &after_open[close + 2..];
    }
    out.push_str(rest);
    changed.then_some(out)
}

fn rewrite_bare_expr_idents(
    expr: &str,
    form_fields: &BTreeSet<String>,
    call_params: &BTreeSet<String>,
    prefer_args: bool,
) -> Option<String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = expr.as_bytes();
    let mut out = String::with_capacity(expr.len() + 16);
    let mut i = 0usize;
    let mut changed = false;

    while i < bytes.len() {
        let ch = bytes[i];
        // Copy string literals verbatim (slice-based so multi-byte UTF-8 is preserved byte-for-byte).
        if ch == b'\'' || ch == b'"' {
            let quote = ch;
            let q_start = i;
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                i += 1;
                if c == b'\\' && i < bytes.len() {
                    i += 1;
                    continue;
                }
                if c == quote {
                    break;
                }
            }
            out.push_str(&expr[q_start..i]);
            continue;
        }

        if ch.is_ascii_alphabetic() || ch == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &expr[start..i];
            let preceded_by_dot = start > 0 && bytes[start - 1] == b'.';
            let mut look = i;
            while look < bytes.len() && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            let followed_by_dot = look < bytes.len() && bytes[look] == b'.';
            let followed_by_paren = look < bytes.len() && bytes[look] == b'(';
            let is_reserved = matches!(
                ident,
                "true"
                    | "false"
                    | "null"
                    | "and"
                    | "or"
                    | "not"
                    | "form"
                    | "args"
                    | "state"
                    | "queries"
                    | "item"
                    | "params"
                    | "route"
                    | "expr"
            );

            if !preceded_by_dot && !followed_by_dot && !followed_by_paren && !is_reserved {
                let in_form = form_fields.contains(ident);
                let in_args = call_params.contains(ident);
                let prefix = if prefer_args {
                    if in_args {
                        Some("args.")
                    } else if in_form {
                        Some("form.")
                    } else {
                        None
                    }
                } else if in_form {
                    Some("form.")
                } else if in_args {
                    Some("args.")
                } else {
                    None
                };

                if let Some(p) = prefix {
                    out.push_str(p);
                    out.push_str(ident);
                    changed = true;
                    continue;
                }
            }

            out.push_str(ident);
            continue;
        }

        // Preserve UTF-8 multi-byte characters accurately.
        let ch_str = &expr[i..];
        let next_ch = ch_str.chars().next()?;
        out.push(next_ch);
        i += next_ch.len_utf8();
    }

    if !changed {
        return None;
    }

    let check_trimmed = out.trim();
    let parses = holm_expr::parse_prefixed_expr(check_trimmed)
        .and_then(|opt| match opt {
            Some(ast) => Ok(ast),
            None => holm_expr::parse_expr(check_trimmed),
        })
        .is_ok();
    parses.then_some(out)
}

struct SegmentedBinding {
    state_key: String,
    first_value: Option<String>,
    values: Vec<String>,
    replaced_blank_with_all: bool,
    path: String,
}

/// `clamp_segmented_default`: only for state introduced / changed by this very output; never invents
/// state and never rewrites pre-existing state defaults of the base island.
fn clamp_segmented_defaults(
    base_ir: Option<&IslandIr>,
    ir: &mut IslandIr,
    bindings: &[SegmentedBinding],
    log: &mut RepairLog,
) {
    for binding in bindings {
        let Some(first) = binding.first_value.as_ref() else {
            continue;
        };
        let Some(spec) = ir.state.get(&binding.state_key) else {
            continue;
        };
        if !matches!(spec.field_type, FieldType::Text | FieldType::Enum) {
            continue;
        }
        let HolmValue::Text(default) = &spec.default else {
            continue;
        };
        if binding.values.iter().any(|v| v == default) {
            continue;
        }
        let introduced_or_changed =
            base_ir.is_none_or(|base| base.state.get(&binding.state_key) != Some(spec));
        if !introduced_or_changed {
            continue;
        }
        if log.apply(
            "clamp_segmented_default",
            &format!("state.{}.default", binding.state_key),
            "default_not_in_options",
            "first_option_value",
        ) {
            if let Some(spec) = ir.state.get_mut(&binding.state_key) {
                spec.default = HolmValue::Text(first.clone());
            }
        }
        let _ = &binding.path;
    }
}

struct IrRepairWalker<'a> {
    segmented_bindings: &'a mut Vec<SegmentedBinding>,
    log: &'a mut RepairLog,
}

impl IrRepairWalker<'_> {
    fn repair_node(&mut self, node: &mut ViewNode, path: &str) {
        match &mut node.kind {
            ViewNodeKind::Page {
                title, subtitle, ..
            } => {
                self.wrap_template_in_place(title, &join_key(path, "title"));
                if let Some(sub) = subtitle {
                    self.wrap_template_in_place(sub, &join_key(path, "subtitle"));
                }
            }
            ViewNodeKind::Section {
                title, subtitle, ..
            } => {
                if let Some(t) = title {
                    self.wrap_template_in_place(t, &join_key(path, "title"));
                }
                if let Some(sub) = subtitle {
                    self.wrap_template_in_place(sub, &join_key(path, "subtitle"));
                }
            }
            ViewNodeKind::MetricCard {
                label,
                value,
                subtitle,
                ..
            } => {
                self.wrap_template_in_place(label, &join_key(path, "label"));
                self.wrap_template_in_place(value, &join_key(path, "value"));
                if let Some(sub) = subtitle {
                    self.wrap_template_in_place(sub, &join_key(path, "subtitle"));
                }
            }
            ViewNodeKind::Chart { title, y_label, .. } => {
                if let Some(t) = title {
                    self.wrap_template_in_place(t, &join_key(path, "title"));
                }
                if let Some(yl) = y_label {
                    self.wrap_template_in_place(yl, &join_key(path, "y_label"));
                }
            }
            ViewNodeKind::RecordRow {
                title,
                subtitle,
                trailing,
                badge,
                progress,
                ..
            } => {
                self.wrap_template_in_place(title, &join_key(path, "title"));
                if let Some(sub) = subtitle {
                    self.wrap_template_in_place(sub, &join_key(path, "subtitle"));
                }
                if let Some(tr) = trailing {
                    self.wrap_template_in_place(tr, &join_key(path, "trailing"));
                }
                if let Some(b) = badge {
                    self.wrap_template_in_place(b, &join_key(path, "badge"));
                }
                if let Some(p) = progress {
                    self.wrap_template_in_place(p, &join_key(path, "progress"));
                }
            }
            ViewNodeKind::EmptyState {
                icon: Some(ic),
                title,
                subtitle,
                action_label,
                ..
            } => {
                self.alias_icon_in_place(ic, &join_key(path, "icon"));
                self.wrap_template_in_place(title, &join_key(path, "title"));
                if let Some(sub) = subtitle {
                    self.wrap_template_in_place(sub, &join_key(path, "subtitle"));
                }
                if let Some(al) = action_label {
                    self.wrap_template_in_place(al, &join_key(path, "action_label"));
                }
            }
            ViewNodeKind::EmptyState {
                icon: None,
                title,
                subtitle,
                action_label,
                ..
            } => {
                self.wrap_template_in_place(title, &join_key(path, "title"));
                if let Some(sub) = subtitle {
                    self.wrap_template_in_place(sub, &join_key(path, "subtitle"));
                }
                if let Some(al) = action_label {
                    self.wrap_template_in_place(al, &join_key(path, "action_label"));
                }
            }
            ViewNodeKind::Text { content, .. } => {
                self.wrap_template_in_place(content, &join_key(path, "content"));
            }
            ViewNodeKind::ChipItem {
                icon: Some(ic),
                label,
                ..
            } => {
                self.alias_icon_in_place(ic, &join_key(path, "icon"));
                self.wrap_template_in_place(label, &join_key(path, "label"));
            }
            ViewNodeKind::ChipItem {
                icon: None, label, ..
            } => {
                self.wrap_template_in_place(label, &join_key(path, "label"));
            }
            ViewNodeKind::Button {
                icon: Some(ic),
                label,
                ..
            } => {
                self.alias_icon_in_place(ic, &join_key(path, "icon"));
                self.wrap_template_in_place(label, &join_key(path, "label"));
            }
            ViewNodeKind::Button {
                icon: None, label, ..
            } => {
                self.wrap_template_in_place(label, &join_key(path, "label"));
            }
            ViewNodeKind::IconButton { icon, label, .. } => {
                self.alias_icon_in_place(icon, &join_key(path, "icon"));
                self.wrap_template_in_place(label, &join_key(path, "label"));
            }
            ViewNodeKind::SearchBar {
                placeholder: Some(ph),
                ..
            } => {
                self.wrap_template_in_place(ph, &join_key(path, "placeholder"));
            }
            ViewNodeKind::ProgressBar {
                label, subtitle, ..
            } => {
                if let Some(l) = label {
                    self.wrap_template_in_place(l, &join_key(path, "label"));
                }
                if let Some(sub) = subtitle {
                    self.wrap_template_in_place(sub, &join_key(path, "subtitle"));
                }
            }
            ViewNodeKind::SegmentedControl {
                state_key,
                label,
                options,
            } => {
                if let Some(l) = label {
                    self.wrap_template_in_place(l, &join_key(path, "label"));
                }
                self.repair_segmented(state_key, options, path);
            }
            ViewNodeKind::Form {
                submit_label: Some(sl),
                ..
            } => {
                self.wrap_template_in_place(sl, &join_key(path, "submit_label"));
            }
            ViewNodeKind::FieldInput {
                label, placeholder, ..
            } => {
                self.wrap_template_in_place(label, &join_key(path, "label"));
                if let Some(ph) = placeholder {
                    self.wrap_template_in_place(ph, &join_key(path, "placeholder"));
                }
            }
            _ => {}
        }

        for (suffix, child) in child_nodes_mut(node) {
            self.repair_node(child, &format!("{path}.{suffix}"));
        }
    }

    fn wrap_template_in_place(&mut self, value: &mut String, path: &str) {
        if let Some(wrapped) = wrap_bare_template_expr_str(value) {
            if self.log.apply(
                "wrap_bare_template_expr",
                path,
                "bare_expr",
                "template_expr",
            ) {
                *value = wrapped;
            }
        }
    }

    fn alias_icon_in_place(&mut self, icon: &mut String, path: &str) {
        if is_whitelisted_icon(icon) {
            return;
        }
        if let Some(alias) = alias_icon(icon) {
            if self
                .log
                .apply("alias_icon_name", path, "unknown_icon", "whitelisted_icon")
            {
                *icon = alias.to_string();
            }
        }
    }

    fn repair_segmented(
        &mut self,
        state_key: &str,
        options: &mut Vec<SegmentedOption>,
        path: &str,
    ) {
        // dedupe_option_value: drop an option only when both `value` and `label` repeat.
        let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
        let mut idx = 0usize;
        while idx < options.len() {
            let key = (options[idx].value.clone(), options[idx].label.clone());
            if seen.insert(key) {
                idx += 1;
            } else if self.log.apply(
                "dedupe_option_value",
                &join_idx(&join_key(path, "options"), idx),
                "duplicate_option",
                "absent",
            ) {
                options.remove(idx);
            } else {
                idx += 1;
            }
        }
        let mut replaced_blank_with_all = false;
        let has_all = options
            .iter()
            .any(|o| o.value.trim().eq_ignore_ascii_case("all"));
        for (idx, opt) in options.iter_mut().enumerate() {
            if opt.value.trim().is_empty()
                && !has_all
                && !replaced_blank_with_all
                && self.log.apply(
                    "normalize_enum_value",
                    &join_idx(&join_key(path, "options"), idx),
                    "blank_option_value",
                    "all_option_value",
                )
            {
                opt.value = "all".to_string();
                replaced_blank_with_all = true;
            }
        }
        self.segmented_bindings.push(SegmentedBinding {
            state_key: state_key.to_string(),
            first_value: options.first().map(|o| o.value.clone()),
            values: options.iter().map(|o| o.value.clone()).collect(),
            replaced_blank_with_all,
            path: path.to_string(),
        });
    }
}

fn child_nodes_mut(node: &mut ViewNode) -> Vec<(String, &mut ViewNode)> {
    match &mut node.kind {
        ViewNodeKind::Page {
            toolbar, children, ..
        } => toolbar
            .iter_mut()
            .enumerate()
            .map(|(i, n)| (format!("toolbar[{i}]"), n))
            .chain(
                children
                    .iter_mut()
                    .enumerate()
                    .map(|(i, n)| (format!("children[{i}]"), n)),
            )
            .collect(),
        ViewNodeKind::Section { children, .. }
        | ViewNodeKind::VStack { children, .. }
        | ViewNodeKind::HStack { children, .. }
        | ViewNodeKind::MetricGrid { children, .. }
        | ViewNodeKind::Form { children, .. } => children
            .iter_mut()
            .enumerate()
            .map(|(i, n)| (format!("children[{i}]"), n))
            .collect(),
        ViewNodeKind::ActionChips {
            children,
            custom_form,
            ..
        } => {
            let mut out: Vec<(String, &mut ViewNode)> = children
                .iter_mut()
                .enumerate()
                .map(|(i, n)| (format!("children[{i}]"), n))
                .collect();
            if let Some(form) = custom_form.as_deref_mut() {
                out.push(("custom_form".to_string(), form));
            }
            out
        }
        ViewNodeKind::List {
            item_template,
            empty_state,
            ..
        } => vec![
            ("item_template".to_string(), item_template.as_mut()),
            ("empty_state".to_string(), empty_state.as_mut()),
        ],
        _ => Vec::new(),
    }
}

/// Converts arbitrary text into a valid `^[a-z][a-z0-9_]{1,47}$` identifier.
pub(crate) fn sanitize_identifier(raw: &str, fallback_prefix: &str) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if !out.bytes().next().is_some_and(|b| b.is_ascii_lowercase()) {
        let safe_prefix = if fallback_prefix
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase())
        {
            fallback_prefix
        } else {
            "node"
        };
        if out.is_empty() {
            out = format!("{safe_prefix}_item");
        } else {
            out = format!("{safe_prefix}_{out}");
        }
    }
    if out.len() < 2 {
        out.push_str("_1");
    }
    if out.len() > 48 {
        out.truncate(48);
        while out.ends_with('_') {
            out.pop();
        }
        if out.len() < 2 {
            out = "node_item".to_string();
        }
    }
    out
}

/// Exact, auditable icon aliases. A substring of an arbitrary model-chosen name is not a synonym.
fn alias_icon(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "plus-circle" | "plus_circle" => "plus.circle",
        "plus.square" | "add" => "plus",
        "trash-can" | "trash_can" | "delete" => "trash.fill",
        "repeat" | "refresh" | "arrow-repeat" | "arrow.circlepath" => "arrow.clockwise",
        "wallet" | "banknote" => "creditcard.fill",
        "yen" => "yensign.circle.fill",
        "dollar" => "dollarsign.circle.fill",
        "timer" => "clock.fill",
        "alarm" => "bell.fill",
        "edit" => "pencil",
        "check" => "checkmark.circle.fill",
        "bar-chart" | "bar_chart" => "chart.bar.fill",
        "list" => "list.bullet",
        "settings" | "setting" => "gearshape.fill",
        "tram" | "tram.fill" | "bus" | "bus.fill" | "car" | "car.fill" | "train" | "subway"
        | "metro" | "bicycle" | "ferry" => "figure.walk",
        // Item109: airplane is a first-class whitelisted semantic icon; keep
        // it rather than collapsing travel vocabulary onto the walking figure.
        "airplane" | "airplane.fill" | "flight" | "plane" => "airplane",
        _ => return None,
    };
    debug_assert!(is_whitelisted_icon(mapped));
    Some(mapped)
}

// ---------------------------------------------------------------------------------------------
// v0.2.0 deterministic patch-key, record_id, expression punctuation & L1 IR repairs
// ---------------------------------------------------------------------------------------------

fn fold_object_key_alias(
    obj: &mut Map<String, Value>,
    target: &str,
    aliases: &[&str],
    path: &str,
    log: &mut RepairLog,
) {
    if obj.contains_key(target) {
        return;
    }
    for alias in aliases {
        if obj.get(*alias).is_some_and(Value::is_object)
            && log.apply(
                "normalize_patch_op_key_alias",
                &join_key(path, alias),
                "alias_key",
                target,
            )
        {
            if let Some(val) = obj.remove(*alias) {
                obj.insert(target.to_string(), val);
            }
            return;
        }
    }
}

fn fold_string_key_alias(
    obj: &mut Map<String, Value>,
    target: &str,
    aliases: &[&str],
    path: &str,
    log: &mut RepairLog,
) {
    if obj.contains_key(target) {
        return;
    }
    for alias in aliases {
        if obj.get(*alias).is_some_and(Value::is_string)
            && log.apply(
                "normalize_patch_op_key_alias",
                &join_key(path, alias),
                "alias_key",
                target,
            )
        {
            if let Some(val) = obj.remove(*alias) {
                obj.insert(target.to_string(), val);
            }
            return;
        }
    }
}

/// Unwraps a single-key `{"value": "..."}`, `{"expr": "..."}`, or `{"$expr": "..."}` wrapper
/// on `record_id` / `id` slots. Multi-key objects are left untouched for Gate 1 to diagnose.
fn unwrap_string_wrapped_record_id(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    unwrap_string_wrapped_record_id_key(obj, "record_id", path, log);
}

fn unwrap_string_wrapped_record_id_key(
    obj: &mut Map<String, Value>,
    key: &str,
    path: &str,
    log: &mut RepairLog,
) {
    let unwrapped = match obj.get(key) {
        Some(Value::Object(inner)) if inner.len() == 1 => inner
            .get("value")
            .or_else(|| inner.get("expr"))
            .or_else(|| inner.get("$expr"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        _ => None,
    };
    if let Some(text) = unwrapped {
        if log.apply(
            "normalize_string_wrapped_record_id",
            path,
            "object_wrapper",
            "string",
        ) {
            obj.insert(key.to_string(), Value::String(text));
        }
    }
}

/// Strips one pair of outer `{{...}}`, `${...}`, or `{...}` delimiters when the inner text is
/// non-empty and contains no nested braces.
fn strip_outer_expr_braces(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix("{{")
        .and_then(|rest| rest.strip_suffix("}}"))
        .or_else(|| {
            trimmed
                .strip_prefix("${")
                .and_then(|rest| rest.strip_suffix('}'))
        })
        .or_else(|| {
            trimmed
                .strip_prefix('{')
                .and_then(|rest| rest.strip_suffix('}'))
        })?;
    if inner.is_empty() || inner.contains('{') || inner.contains('}') {
        return None;
    }
    Some(inner.trim().to_string())
}

/// Folds full-width punctuation, smart quotes, JS/Python operator aliases (`===`->`==`,
/// `!==`->`!=`, standalone `=`->`==`, keyword `and`->`&&`, keyword `or`->`||`), and trivial
/// `count(*)`/`count(1)`/`count(_id)`/`count(id)`->`count()` strictly **outside** string literals.
/// Optionally strips accidental outer `{{ ... }}`, `${ ... }`, or `{ ... }` wrappers in strictly
/// bare-expression slots.
fn normalize_expr_punctuation_str(raw: &str, strip_outer_braces: bool) -> Option<String> {
    let mut source = raw.to_string();
    if strip_outer_braces {
        if let Some(inner) = strip_outer_expr_braces(&source) {
            source = inner;
        }
    }

    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len() + 8);
    let mut i = 0usize;
    let mut in_quote: Option<char> = None;

    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = in_quote {
            // Preserve string literal contents verbatim, only closing on matching quote.
            out.push(ch);
            if ch == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if ch == q
                || (q == '\'' && matches!(ch, '\u{2018}' | '\u{2019}'))
                || (q == '"' && matches!(ch, '\u{201c}' | '\u{201d}'))
            {
                if out.ends_with('\u{2018}') || out.ends_with('\u{2019}') {
                    out.pop();
                    out.push('\'');
                } else if out.ends_with('\u{201c}') || out.ends_with('\u{201d}') {
                    out.pop();
                    out.push('"');
                }
                in_quote = None;
            }
            i += 1;
            continue;
        }

        // Opening smart/ASCII quote.
        match ch {
            '"' | '\u{201c}' | '\u{201d}' => {
                out.push('"');
                in_quote = Some('"');
                i += 1;
                continue;
            }
            '\'' | '\u{2018}' | '\u{2019}' => {
                out.push('\'');
                in_quote = Some('\'');
                i += 1;
                continue;
            }
            '\u{ff08}' => {
                out.push('(');
                i += 1;
                continue;
            }
            '\u{ff09}' => {
                out.push(')');
                i += 1;
                continue;
            }
            '\u{ff0c}' => {
                out.push(',');
                i += 1;
                continue;
            }
            '\u{ff01}' => {
                out.push('!');
                i += 1;
                continue;
            }
            '\u{ff1d}' => {
                out.push('=');
                i += 1;
                continue;
            }
            '\u{ff06}' => {
                out.push('&');
                i += 1;
                continue;
            }
            '\u{ff5c}' => {
                out.push('|');
                i += 1;
                continue;
            }
            '\u{ff1c}' => {
                out.push('<');
                i += 1;
                continue;
            }
            '\u{ff1e}' => {
                out.push('>');
                i += 1;
                continue;
            }
            '=' if chars.get(i + 1) == Some(&'=') && chars.get(i + 2) == Some(&'=') => {
                out.push_str("==");
                i += 3;
                continue;
            }
            '=' if chars.get(i + 1) == Some(&'=') => {
                out.push_str("==");
                i += 2;
                continue;
            }
            '=' => {
                let prev = out.chars().next_back();
                if matches!(prev, Some('!' | '<' | '>' | '=')) {
                    out.push('=');
                } else {
                    out.push_str("==");
                }
                i += 1;
                continue;
            }
            '!' if chars.get(i + 1) == Some(&'=') && chars.get(i + 2) == Some(&'=') => {
                out.push_str("!=");
                i += 3;
                continue;
            }
            _ => {}
        }

        // Keyword `and` -> `&&`, `or` -> `||`, and `count(*)`/`count(1)`/`count(_id)`/`count(id)` -> `count()`.
        if is_expr_ident_start(ch) {
            let prev_is_ident_or_dot = i > 0
                && (chars[i - 1].is_ascii_alphanumeric()
                    || chars[i - 1] == '_'
                    || chars[i - 1] == '.');
            if !prev_is_ident_or_dot {
                let start = i;
                let mut end = i + 1;
                while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_')
                {
                    end += 1;
                }
                let word: String = chars[start..end].iter().collect();
                if word == "and" {
                    out.push_str("&&");
                    i = end;
                    continue;
                }
                if word == "or" {
                    out.push_str("||");
                    i = end;
                    continue;
                }
                if word == "count" {
                    if let Some(after_close) = match_trivial_count_arg(&chars, end) {
                        out.push_str("count()");
                        i = after_close;
                        continue;
                    }
                }
                out.push_str(&word);
                i = end;
                continue;
            }
        }

        out.push(ch);
        i += 1;
    }

    if out != raw {
        Some(out)
    } else {
        None
    }
}

fn is_expr_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

/// Matches `count(*)` / `count(1)` / `count(_id)` / `count(id)` (with optional whitespace) and
/// returns the index right after `)`. Arbitrary business fields like `count(done_at)` are left
/// untouched so Gate 2 reports `expr_invalid_arity` with the exact signature hint.
fn match_trivial_count_arg(chars: &[char], after_ident: usize) -> Option<usize> {
    let mut j = after_ident;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    if chars.get(j) != Some(&'(') {
        return None;
    }
    j += 1;
    let arg_start = j;
    while j < chars.len() && chars[j] != ')' {
        if chars[j] == '(' || chars[j] == ',' {
            return None;
        }
        j += 1;
    }
    if chars.get(j) != Some(&')') {
        return None;
    }
    let mut count_arg_end = j;
    while count_arg_end > arg_start && chars[count_arg_end - 1].is_whitespace() {
        count_arg_end -= 1;
    }
    let mut count_arg_start = arg_start;
    while count_arg_start < count_arg_end && chars[count_arg_start].is_whitespace() {
        count_arg_start += 1;
    }
    if count_arg_start >= count_arg_end {
        return None;
    }
    let arg: String = chars[count_arg_start..count_arg_end].iter().collect();
    if matches!(arg.as_str(), "*" | "1" | "_id" | "id") {
        Some(j + 1)
    } else {
        None
    }
}

fn normalize_expr_punctuation_field(
    obj: &mut Map<String, Value>,
    key: &str,
    path: &str,
    log: &mut RepairLog,
) {
    let updated = obj
        .get(key)
        .and_then(Value::as_str)
        .and_then(|s| normalize_expr_punctuation_str(s, false));
    if let Some(fixed) = updated {
        if log.apply("normalize_expr_punctuation", path, "raw_expr", "clean_expr") {
            obj.insert(key.to_string(), Value::String(fixed));
        }
    }
}

fn normalize_expr_punctuation_map(
    obj: &mut Map<String, Value>,
    map_key: &str,
    path: &str,
    log: &mut RepairLog,
) {
    let Some(Value::Object(map)) = obj.get_mut(map_key) else {
        return;
    };
    let keys: Vec<String> = map.keys().cloned().collect();
    for k in keys {
        normalize_expr_punctuation_field(map, &k, &join_key(path, &k), log);
    }
}

fn normalize_bare_expr_field(
    obj: &mut Map<String, Value>,
    key: &str,
    path: &str,
    log: &mut RepairLog,
) {
    let updated = obj
        .get(key)
        .and_then(Value::as_str)
        .and_then(|s| normalize_expr_punctuation_str(s, true));
    if let Some(fixed) = updated {
        if log.apply("normalize_expr_punctuation", path, "raw_expr", "clean_expr") {
            obj.insert(key.to_string(), Value::String(fixed));
        }
    }
}

fn template_expr_fields_for_node(node_type: &str) -> &'static [&'static str] {
    match node_type {
        "page" => &["title", "subtitle"],
        "section" => &["title", "subtitle"],
        "metric_card" => &["label", "value", "subtitle"],
        "chart" => &["title", "y_label"],
        "record_row" => &["title", "subtitle", "trailing", "badge", "progress"],
        "cover_shelf" => &["title", "subtitle", "badge", "progress"],
        "kanban_board" => &["title", "subtitle", "trailing"],
        "quadrant_board" => &["label"],
        "timeline" => &["title", "subtitle", "badge"],
        "media_gallery" => &["caption"],
        "empty_state" => &["title", "subtitle", "action_label"],
        "text" => &["content"],
        "chip_item" => &["label"],
        "button" | "icon_button" => &["label"],
        "search_bar" => &["placeholder"],
        "progress_bar" => &["label", "subtitle"],
        "segmented_control" => &["label"],
        "form" => &["submit_label"],
        "field_input" => &["label", "placeholder"],
        _ => &[],
    }
}

fn normalize_template_expr_fields(
    obj: &mut Map<String, Value>,
    node_type: &str,
    path: &str,
    log: &mut RepairLog,
) {
    for &field in template_expr_fields_for_node(node_type) {
        let wrapped = obj
            .get(field)
            .and_then(Value::as_str)
            .and_then(wrap_bare_template_expr_str);
        if let Some(fixed) = wrapped {
            if log.apply(
                "wrap_bare_template_expr",
                &join_key(path, field),
                "bare_expr",
                "template_expr",
            ) {
                obj.insert(field.to_string(), Value::String(fixed));
            }
        }
    }
}

fn contains_format_builtin_call(trimmed: &str) -> bool {
    let bytes = trimmed.as_bytes();
    let needle = b"format_";
    let mut i = 0usize;
    while i + needle.len() < bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let before_ok =
                i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if before_ok {
                let mut j = i + needle.len();
                let start_ident = j;
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                if j > start_ident && j < bytes.len() && bytes[j] == b'(' {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// Deterministically detects bare `holm-expr` formulas mistakenly placed inside a
/// `TemplateString` view field without `{{...}}` delimiters, and wraps them in `{{...}}`.
/// Ordinary prose (e.g. `"Total (queries)"`, `"Sum of expenses"`, `"Round 1"`) is untouched.
pub(crate) fn wrap_bare_template_expr_str(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains("{{") || trimmed.contains("}}") {
        return None;
    }
    if trimmed.starts_with("expr(") && trimmed.ends_with(')') {
        if let Ok(Some(ast)) = holm_expr::parse_prefixed_expr(trimmed) {
            if !matches!(ast, holm_expr::Expr::Literal(_)) {
                let inner = trimmed[5..trimmed.len() - 1].trim();
                if !inner.is_empty() {
                    return Some(format!("{{{{{inner}}}}}"));
                }
            }
        }
        return None;
    }

    const SCOPE_PREFIXES: &[&str] = &["queries.", "state.", "item.", "form.", "route.", "params."];
    const BUILTIN_CALLS: &[&str] = &[
        "round(",
        "coalesce(",
        "sum(",
        "avg(",
        "count(",
        "min(",
        "max(",
        "abs(",
        "floor(",
        "ceil(",
        "pow(",
        "clamp(",
        "if(",
        "len(",
        "lower(",
        "concat(",
        "contains(",
        "now(",
        "streak(",
        "hours_since(",
        "is_today(",
        "days_since(",
        "day(",
        "in_month(",
        "year(",
        "month(",
    ];

    let looks_like_formula = SCOPE_PREFIXES
        .iter()
        .any(|p| contains_expr_token_with_boundary(trimmed, p))
        || BUILTIN_CALLS
            .iter()
            .any(|f| contains_expr_token_with_boundary(trimmed, f))
        || contains_format_builtin_call(trimmed);

    if !looks_like_formula {
        return None;
    }

    let ast = holm_expr::parse_expr(trimmed).ok()?;
    if matches!(ast, holm_expr::Expr::Literal(_)) {
        return None;
    }

    Some(format!("{{{{{trimmed}}}}}"))
}

fn normalize_bare_expr_map(
    obj: &mut Map<String, Value>,
    map_key: &str,
    path: &str,
    log: &mut RepairLog,
) {
    let Some(Value::Object(map)) = obj.get_mut(map_key) else {
        return;
    };
    let keys: Vec<String> = map.keys().cloned().collect();
    for k in keys {
        normalize_bare_expr_field(map, &k, &join_key(path, &k), log);
    }
}

fn normalize_query_spec_exprs(spec: &mut Value, path: &str, log: &mut RepairLog) {
    normalize_query_spec_exprs_with_col(spec, path, None, log);
}

fn normalize_query_spec_exprs_with_col(
    spec: &mut Value,
    path: &str,
    preferred_single_agg_col: Option<&str>,
    log: &mut RepairLog,
) {
    let Some(obj) = spec.as_object_mut() else {
        return;
    };
    lower_structured_query_filter(obj, path, log);
    lower_aggregate_metric_dialect(obj, path, preferred_single_agg_col, log);
    lower_structured_aggregate_slot(obj, path, preferred_single_agg_col, log);
    normalize_bare_expr_field(obj, "filter", &join_key(path, "filter"), log);
    normalize_bare_expr_field(obj, "group_by", &join_key(path, "group_by"), log);
    normalize_bare_expr_map(obj, "aggregate", &join_key(path, "aggregate"), log);
    normalize_bare_expr_map(obj, "compute", &join_key(path, "compute"), log);
    if let Some(Value::Object(order)) = obj.get_mut("order_by") {
        normalize_bare_expr_field(
            order,
            "expr",
            &join_key(&join_key(path, "order_by"), "expr"),
            log,
        );
    }
}

/// Item109 P1-1 live run (monthly expense): models describe filters as a
/// structured equality map (`filter: { spent_at: "this_month" }`) rather than
/// a holm-expr boolean string. Lower every supported scalar pair losslessly
/// into a conjunction of row expressions, mapping common relative-time tokens
/// to the built-in `in_month` / `is_today` predicates. If any value is a
/// nested/unsupported shape, leave the map untouched so the strict parse
/// reports a bounded, actionable error instead of inventing semantics.
fn lower_structured_query_filter(obj: &mut Map<String, Value>, path: &str, log: &mut RepairLog) {
    let Some(filter) = obj.get("filter") else {
        return;
    };
    if filter.is_string() || filter.is_null() {
        return;
    }
    let Some(map) = filter.as_object() else {
        return;
    };
    // Canonicalize predicate order so normalized IR is stable regardless of
    // serde_json map ordering / the preserve_order feature flag.
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    let mut predicates: Vec<String> = Vec::with_capacity(map.len());
    for raw_key in keys {
        let raw_val = &map[raw_key];
        let key = raw_key.trim();
        if key.is_empty() {
            return;
        }
        let predicate = match raw_val {
            Value::String(s) => {
                let token = s.trim().to_ascii_lowercase();
                match token.as_str() {
                    "this_month" | "current_month" | "month_to_date" => {
                        format!("in_month({key}, 0)")
                    }
                    "last_month" => format!("in_month({key}, -1)"),
                    "next_month" => format!("in_month({key}, 1)"),
                    "today" => format!("is_today({key})"),
                    other => format!("{key} == {}", quote_expr_string(other)),
                }
            }
            Value::Number(n) => format!("{key} == {n}"),
            Value::Bool(b) => format!("{key} == {b}"),
            _ => return,
        };
        predicates.push(predicate);
    }
    if predicates.is_empty() {
        return;
    }
    let expr = predicates.join(" && ");
    obj.insert("filter".to_string(), Value::String(expr));
    log.apply(
        "normalize_query_filter_map_to_expr",
        &join_key(path, "filter"),
        "filter{...}",
        "filter_expr",
    );
}

/// Quote a text literal for the holm-expr grammar (double-quoted strings).
fn quote_expr_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Item109 P1-1 live run: aggregate queries are sometimes written as
/// `{ type: "aggregate", metric: "sum", field: "amount" }` instead of the
/// canonical `aggregate: { value: "sum(amount)" }` expression map. Compile the
/// single metric into the canonical map (output column `value`, matching the
/// `{{queries.<id>.value}}` metric-card binding convention).
fn lower_aggregate_metric_dialect(
    obj: &mut Map<String, Value>,
    path: &str,
    preferred_single_agg_col: Option<&str>,
    log: &mut RepairLog,
) {
    if obj.contains_key("aggregate") {
        return;
    }
    let Some(metric) = obj.get("metric").and_then(Value::as_str) else {
        return;
    };
    let op = metric.trim().to_ascii_lowercase();
    let expr = match op.as_str() {
        "sum" | "total" | "sum_total" => {
            let Some(field) = obj.get("field").and_then(Value::as_str).map(str::trim) else {
                return;
            };
            if field.is_empty() {
                return;
            }
            format!("sum({field})")
        }
        "count" | "count_all" => "count()".to_string(),
        "avg" | "average" | "mean" => {
            let Some(field) = obj.get("field").and_then(Value::as_str).map(str::trim) else {
                return;
            };
            if field.is_empty() {
                return;
            }
            format!("avg({field})")
        }
        "min" => {
            let Some(field) = obj.get("field").and_then(Value::as_str).map(str::trim) else {
                return;
            };
            format!("min({field})")
        }
        "max" => {
            let Some(field) = obj.get("field").and_then(Value::as_str).map(str::trim) else {
                return;
            };
            format!("max({field})")
        }
        _ => return,
    };
    let col_name = preferred_single_agg_col.unwrap_or("value");
    let mut aggregate = Map::new();
    aggregate.insert(col_name.to_string(), Value::String(expr));
    obj.insert("aggregate".to_string(), Value::Object(aggregate));
    log.apply(
        "normalize_query_metric_dialect_to_aggregate",
        path,
        "metric+field",
        &format!("aggregate.{col_name}"),
    );
}

/// Item118 N8/B-AGENT-02 + Item129 A3: lower the structured aggregate dialect captured in
/// R3-94 (`aggregate: {op|fn|metric, field?}` itself, or a column map whose
/// values are such descriptors) into the canonical
/// `aggregate: {<column>: "op(field)"}` string-expression map. A bare
/// descriptor without a column name inherits `preferred_single_agg_col` (when
/// updating an existing single-aggregate query via `query.upsert`) or defaults
/// to `value`, matching the metric-card convention `{{queries.<qid>.value}}`.
/// Unknown ops are left untouched so Gate 2 keeps rejecting them instead of inventing semantics.
fn lower_structured_aggregate_slot(
    spec: &mut Map<String, Value>,
    path: &str,
    preferred_single_agg_col: Option<&str>,
    log: &mut RepairLog,
) {
    let Some(agg) = spec.get_mut("aggregate") else {
        return;
    };
    let Some(agg_obj) = agg.as_object_mut() else {
        return;
    };
    // Shape 1: the aggregate slot itself is one metric descriptor.
    if is_aggregate_descriptor(agg_obj) {
        if let Some(expr) = compile_structured_aggregate(agg_obj) {
            let col_name = preferred_single_agg_col.unwrap_or("value");
            let mut canonical = Map::new();
            canonical.insert(col_name.to_string(), Value::String(expr));
            if log.apply(
                "normalize_query_aggregate_descriptor",
                &join_key(path, "aggregate"),
                "aggregate{op,field}",
                &format!("aggregate.{col_name}=expr"),
            ) {
                *agg = Value::Object(canonical);
            }
        }
        return;
    }
    // Shape 2: column -> descriptor map.
    let columns: Vec<String> = agg_obj.keys().cloned().collect();
    for col in columns {
        let Some(desc) = agg_obj.get(&col).and_then(Value::as_object) else {
            continue;
        };
        if !is_aggregate_descriptor(desc) {
            continue;
        }
        if let Some(expr) = compile_structured_aggregate(desc) {
            let col_path = join_key(&join_key(path, "aggregate"), &col);
            if log.apply(
                "normalize_query_aggregate_descriptor",
                &col_path,
                "aggregate.<col>{op,field}",
                "aggregate.<col>=expr",
            ) {
                agg_obj.insert(col, Value::String(expr));
            }
        }
    }
}

fn is_aggregate_descriptor(obj: &Map<String, Value>) -> bool {
    ["op", "fn", "metric"]
        .iter()
        .any(|k| obj.get(*k).and_then(Value::as_str).is_some())
}

/// Window/bound keys whose semantics are resolved against a request clock and
/// the record timestamp index by the storage-aware aggregate core. The pure
/// IR lift does not invent a date-field mapping, so such descriptors are left
/// for the strict contract rather than silently widened to all-time.
fn aggregate_descriptor_has_window(obj: &Map<String, Value>) -> bool {
    ["range", "window", "ts_min", "ts_max"]
        .iter()
        .any(|k| obj.contains_key(*k))
}

/// Compile one `{op|fn|metric, field?}` descriptor into a holm-expr aggregate
/// call. Returns `None` for unknown ops or missing fields (callers leave the
/// dialect untouched so Gate reports a bounded error).
fn compile_structured_aggregate(desc: &Map<String, Value>) -> Option<String> {
    let op = ["op", "fn", "metric"]
        .iter()
        .find_map(|k| desc.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_ascii_lowercase();
    let field = desc
        .get("field")
        .or_else(|| desc.get("value_field"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match op.as_str() {
        "sum" | "total" | "sum_total" => Some(format!("sum({})", field?)),
        "count" | "count_all" => Some("count()".to_string()),
        "avg" | "average" | "mean" => Some(format!("avg({})", field?)),
        "min" => Some(format!("min({})", field?)),
        "max" => Some(format!("max({})", field?)),
        _ => None,
    }
}

/// Sanitize a model-authored id into the Gate 1 identifier pattern
/// `^[a-z][a-z0-9_]{1,47}$`.
fn sanitize_query_identifier(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' {
            out.push(ch);
        } else if ch.is_ascii_uppercase() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('_');
        }
    }
    while out.contains("__") {
        out = out.replace("__", "_");
    }
    let mut out = out.trim_matches('_').to_string();
    if out.is_empty() {
        out = "metric".to_string();
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out = format!("q_{out}");
    }
    if out.len() < 2 {
        out = format!("q{out}");
    }
    if out.len() > 48 {
        out.truncate(48);
    }
    out
}

/// Reserve a unique valid query id against existing/synthesized ids.
fn reserve_query_id(base: &str, used: &mut BTreeSet<String>, counter: &mut u32) -> String {
    if !used.contains(base) {
        used.insert(base.to_string());
        return base.to_string();
    }
    loop {
        *counter += 1;
        let suffix = format!("_{counter}");
        let mut truncated = base.to_string();
        let max_base = 48usize.saturating_sub(suffix.len());
        if truncated.len() > max_base {
            truncated.truncate(max_base);
        }
        let candidate = format!("{truncated}{suffix}");
        if !used.contains(&candidate) {
            used.insert(candidate.clone());
            return candidate;
        }
    }
}

/// Item118 N8/B-AGENT-02 full-IR metric dialect lift (see module-level design
/// contract). Detaches `queries` while rewriting `views` so synthesized query
/// specs can be inserted without overlapping mutable borrows.
fn normalize_r3_metric_dialects(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let island_id = root
        .get("meta")
        .and_then(|m| m.get("island_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut queries = match root.remove("queries") {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    };
    let mut used_qids: BTreeSet<String> = queries.keys().cloned().collect();
    let mut agg_counter = 0u32;

    if let Some(views) = root.get_mut("views").and_then(Value::as_object_mut) {
        for (view_id, node) in views.iter_mut() {
            let root_path = join_key("views", view_id);
            if let Some((qid, query, card)) = metric_root_dialect(
                view_id,
                node,
                island_id.as_deref(),
                &mut used_qids,
                &mut agg_counter,
            ) {
                if log.apply(
                    "normalize_r3_metric_root_to_card_query",
                    &root_path,
                    "views.<id>.type=metric",
                    "metric_card+queries.<qid>",
                ) {
                    queries.insert(qid, query);
                    *node = card;
                }
            }
            lift_inline_aggregate_values(
                node,
                &root_path,
                &mut queries,
                &mut used_qids,
                &mut agg_counter,
                island_id.as_deref(),
                log,
            );
        }
    }

    root.insert("queries".to_string(), Value::Object(queries));
}

/// Lower a view-root `{type:"metric", title|label, entity, aggregate:{...}}`
/// into `(query_id, query_spec, metric_card_node)`. Returns `None` for shapes
/// that must remain for the strict contract (missing entity/compile failure /
/// windowed bindings).
#[allow(clippy::too_many_arguments)]
fn metric_root_dialect(
    view_id: &str,
    node: &Value,
    island_id: Option<&str>,
    used_qids: &mut BTreeSet<String>,
    counter: &mut u32,
) -> Option<(String, Value, Value)> {
    let obj = node.as_object()?;
    let raw_type = obj.get("type").and_then(Value::as_str)?;
    if collapse(raw_type) != "metric" {
        return None;
    }
    let agg = obj.get("aggregate").and_then(Value::as_object)?;
    if aggregate_descriptor_has_window(agg) {
        return None;
    }
    let expr = compile_structured_aggregate(agg)?;
    let entity = obj
        .get("entity")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let qid = reserve_query_id(&sanitize_query_identifier(view_id), used_qids, counter);

    let mut query = Map::new();
    query.insert("entity".to_string(), Value::String(entity.to_string()));
    let source_island = agg
        .get("island_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            obj.get("island_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    // Gate 2 rejects source_island_id equal to the current island; omit it
    // for the self reference (the common R3-94 case).
    if let Some(source) = source_island {
        if island_id != Some(source) {
            query.insert(
                "source_island_id".to_string(),
                Value::String(source.to_string()),
            );
        }
    }
    let mut aggregate = Map::new();
    aggregate.insert("value".to_string(), Value::String(expr));
    query.insert("aggregate".to_string(), Value::Object(aggregate));

    let label = obj
        .get("label")
        .or_else(|| obj.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(view_id);
    let mut card = Map::new();
    card.insert("type".to_string(), Value::String("metric_card".to_string()));
    let id = obj
        .get("id")
        .cloned()
        .unwrap_or_else(|| Value::String(view_id.to_string()));
    card.insert("id".to_string(), id);
    card.insert("label".to_string(), Value::String(label.to_string()));
    card.insert(
        "value".to_string(),
        Value::String(format!("{{{{queries.{qid}.value}}}}")),
    );
    if let Some(subtitle) = obj
        .get("subtitle")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        card.insert("subtitle".to_string(), Value::String(subtitle.to_string()));
    }
    Some((qid, Value::Object(query), Value::Object(card)))
}

/// Recursively lower `value: {aggregate: {op|fn,field,...}}` metric leaves
/// (the R3-94 seq33 shape) into synthesized queries plus
/// `{{queries.<qid>.value}}` string templates.
#[allow(clippy::too_many_arguments)]
fn lift_inline_aggregate_values(
    node: &mut Value,
    path: &str,
    queries: &mut Map<String, Value>,
    used_qids: &mut BTreeSet<String>,
    counter: &mut u32,
    island_id: Option<&str>,
    log: &mut RepairLog,
) {
    let Value::Object(obj) = node else {
        if let Value::Array(items) = node {
            for (idx, child) in items.iter_mut().enumerate() {
                lift_inline_aggregate_values(
                    child,
                    &join_idx(path, idx),
                    queries,
                    used_qids,
                    counter,
                    island_id,
                    log,
                );
            }
        }
        return;
    };

    // Extract an owned descriptor plan so the mutable rewrite below cannot
    // alias the immutable borrow.
    let plan = obj
        .get("value")
        .and_then(Value::as_object)
        .and_then(|wrapper| wrapper.get("aggregate"))
        .and_then(Value::as_object)
        .and_then(|agg| {
            if aggregate_descriptor_has_window(agg) {
                return None;
            }
            let expr = compile_structured_aggregate(agg)?;
            let entity = agg
                .get("entity")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            let source = agg
                .get("island_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            Some((expr, entity, source))
        });

    if let Some((expr, entity, source)) = plan {
        let base = obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("metric_value");
        let qid = reserve_query_id(&sanitize_query_identifier(base), used_qids, counter);
        let mut query = Map::new();
        query.insert("entity".to_string(), Value::String(entity));
        if let Some(src) = source.as_deref() {
            if island_id != Some(src) {
                query.insert(
                    "source_island_id".to_string(),
                    Value::String(src.to_string()),
                );
            }
        }
        let mut aggregate = Map::new();
        aggregate.insert("value".to_string(), Value::String(expr));
        query.insert("aggregate".to_string(), Value::Object(aggregate));
        let template = format!("{{{{queries.{qid}.value}}}}");
        let value_path = join_key(path, "value");
        if log.apply(
            "normalize_r3_inline_aggregate_to_query",
            &value_path,
            "value.aggregate",
            "queries.<qid>.value",
        ) {
            queries.insert(qid, Value::Object(query));
            obj.insert("value".to_string(), Value::String(template));
        }
    }

    for (key, child) in obj.iter_mut() {
        let child_path = join_key(path, key);
        lift_inline_aggregate_values(
            child,
            &child_path,
            queries,
            used_qids,
            counter,
            island_id,
            log,
        );
    }
}

/// Item118 N8/B-AGENT-02: complete a bare `{{queries.<qid>}}` reference to
/// the sole output column when the query exposes exactly one aggregate/compute
/// column. Row-set queries (zero columns) and multi-column queries are left
/// untouched so Gate 2 keeps rejecting ambiguous references.
fn complete_single_column_query_refs(root: &mut Map<String, Value>, log: &mut RepairLog) {
    let Some(queries) = root.get("queries").and_then(Value::as_object) else {
        return;
    };
    let mut sole_column: BTreeMap<String, String> = BTreeMap::new();
    for (qid, spec) in queries {
        let Some(spec_obj) = spec.as_object() else {
            continue;
        };
        let mut columns: BTreeSet<&String> = BTreeSet::new();
        for slot in ["aggregate", "compute"] {
            if let Some(map) = spec_obj.get(slot).and_then(Value::as_object) {
                columns.extend(map.keys());
            }
        }
        if columns.len() == 1 {
            if let Some(col) = columns.into_iter().next() {
                sole_column.insert(qid.clone(), col.clone());
            }
        }
    }
    if sole_column.is_empty() {
        return;
    }
    if let Some(views) = root.get_mut("views") {
        rewrite_bare_query_refs_tree(views, "views", &sole_column, log);
    }
    if let Some(actions) = root.get_mut("actions") {
        rewrite_bare_query_refs_tree(actions, "actions", &sole_column, log);
    }
}

fn rewrite_bare_query_refs_tree(
    node: &mut Value,
    path: &str,
    sole_column: &BTreeMap<String, String>,
    log: &mut RepairLog,
) {
    match node {
        Value::String(text) => {
            let (rewritten, changed) = complete_bare_query_refs(text, sole_column);
            if changed
                && log.apply(
                    "normalize_query_bare_ref_to_column",
                    path,
                    "queries.<qid>",
                    "queries.<qid>.<column>",
                )
            {
                *text = rewritten;
            }
        }
        Value::Object(obj) => {
            for (key, child) in obj.iter_mut() {
                rewrite_bare_query_refs_tree(child, &join_key(path, key), sole_column, log);
            }
        }
        Value::Array(items) => {
            for (idx, child) in items.iter_mut().enumerate() {
                rewrite_bare_query_refs_tree(child, &join_idx(path, idx), sole_column, log);
            }
        }
        _ => {}
    }
}

/// Rewrite every mustache template in `input` whose inner expression is
/// exactly a bare `queries.<qid>` with a known sole output column.
fn complete_bare_query_refs(input: &str, sole_column: &BTreeMap<String, String>) -> (String, bool) {
    let mut out = String::with_capacity(input.len() + 16);
    let mut changed = false;
    let mut rest = input;
    while let Some(pos) = rest.find("{{") {
        out.push_str(&rest[..pos]);
        let after_open = &rest[pos + 2..];
        if let Some(rel_end) = after_open.find("}}") {
            let inner = &after_open[..rel_end];
            let tail = &after_open[rel_end + 2..];
            match bare_query_ref_column(inner.trim(), sole_column) {
                Some(completed) => {
                    out.push_str("{{");
                    out.push_str(&completed);
                    out.push_str("}}");
                    changed = true;
                }
                None => {
                    out.push_str("{{");
                    out.push_str(inner);
                    out.push_str("}}");
                }
            }
            rest = tail;
        } else {
            out.push_str(&rest[pos..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    (out, changed)
}

fn bare_query_ref_column(inner: &str, sole_column: &BTreeMap<String, String>) -> Option<String> {
    let qid = inner.strip_prefix("queries.")?;
    if qid.is_empty() || !qid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let column = sole_column.get(qid)?;
    Some(format!("queries.{qid}.{column}"))
}

fn sync_blank_segmented_filters(
    ir: &mut IslandIr,
    bindings: &[SegmentedBinding],
    log: &mut RepairLog,
) {
    let keys: BTreeSet<String> = bindings
        .iter()
        .filter(|b| b.replaced_blank_with_all)
        .map(|b| b.state_key.clone())
        .collect();
    if keys.is_empty() {
        return;
    }
    for key in &keys {
        if let Some(spec) = ir.state.get(key) {
            if matches!(&spec.default, HolmValue::Text(s) if s.trim().is_empty())
                && log.apply(
                    "clamp_segmented_default",
                    &format!("state.{key}.default"),
                    "blank_default",
                    "all_default",
                )
            {
                if let Some(spec) = ir.state.get_mut(key) {
                    spec.default = HolmValue::Text("all".to_string());
                }
            }
        }
    }
    let query_ids: Vec<String> = ir.queries.keys().cloned().collect();
    for qid in query_ids {
        if let Some(qspec) = ir.queries.get_mut(&qid) {
            if let Some(filter) = qspec.filter.as_mut() {
                rewrite_blank_state_eq_all(filter, &keys, &format!("queries.{qid}.filter"), log);
            }
            for (ak, expr) in &mut qspec.aggregate {
                rewrite_blank_state_eq_all(
                    expr,
                    &keys,
                    &format!("queries.{qid}.aggregate.{ak}"),
                    log,
                );
            }
            for (ck, expr) in &mut qspec.compute {
                rewrite_blank_state_eq_all(
                    expr,
                    &keys,
                    &format!("queries.{qid}.compute.{ck}"),
                    log,
                );
            }
        }
    }
    let view_ids: Vec<String> = ir.views.keys().cloned().collect();
    for vid in view_ids {
        if let Some(root) = ir.views.get_mut(&vid) {
            rewrite_blank_state_eq_all_in_node(root, &keys, &join_key("views", &vid), log);
        }
    }
}

fn rewrite_query_compute_to_value(input: &str) -> Option<String> {
    if !input.contains("queries.") || !input.contains(".compute") {
        return None;
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut idx = 0usize;
    let mut changed = false;

    while idx < bytes.len() {
        if input[idx..].starts_with("queries.") {
            let prefix_end = idx + "queries.".len();
            let mut id_end = prefix_end;
            while id_end < bytes.len()
                && (bytes[id_end].is_ascii_alphanumeric() || bytes[id_end] == b'_')
            {
                id_end += 1;
            }
            if id_end > prefix_end {
                let tail = &input[id_end..];
                let matched_suffix = if tail.starts_with(".computed") {
                    Some(".computed")
                } else if tail.starts_with(".compute") {
                    Some(".compute")
                } else {
                    None
                };
                if let Some(suffix) = matched_suffix {
                    let after = id_end + suffix.len();
                    let boundary = after == bytes.len()
                        || (!bytes[after].is_ascii_alphanumeric()
                            && bytes[after] != b'_'
                            && bytes[after] != b'.');
                    if boundary {
                        out.push_str(&input[idx..id_end]);
                        out.push_str(".value");
                        idx = after;
                        changed = true;
                        continue;
                    }
                }
            }
        }
        let ch = input[idx..].chars().next()?;
        out.push(ch);
        idx += ch.len_utf8();
    }

    changed.then_some(out)
}

fn normalize_query_compute_refs_in_ir(ir: &mut IslandIr, log: &mut RepairLog) {
    let view_ids: Vec<String> = ir.views.keys().cloned().collect();
    for vid in view_ids {
        if let Some(root) = ir.views.get_mut(&vid) {
            normalize_query_compute_refs_in_node(root, &join_key("views", &vid), log);
        }
    }
}

fn normalize_query_compute_refs_in_node(node: &mut ViewNode, path: &str, log: &mut RepairLog) {
    let mut rewrite_field = |field: &mut String, name: &str| {
        if let Some(updated) = rewrite_query_compute_to_value(field) {
            if log.apply(
                "normalize_query_compute_ref",
                &join_key(path, name),
                "compute_ref",
                "value_ref",
            ) {
                *field = updated;
            }
        }
    };
    match &mut node.kind {
        ViewNodeKind::MetricCard {
            label,
            value,
            subtitle,
            ..
        } => {
            rewrite_field(label, "label");
            rewrite_field(value, "value");
            if let Some(s) = subtitle {
                rewrite_field(s, "subtitle");
            }
        }
        ViewNodeKind::Text { content, .. } => {
            rewrite_field(content, "content");
        }
        ViewNodeKind::ProgressBar {
            current,
            target,
            label,
            subtitle,
            ..
        } => {
            rewrite_field(current, "current");
            rewrite_field(target, "target");
            if let Some(s) = label {
                rewrite_field(s, "label");
            }
            if let Some(s) = subtitle {
                rewrite_field(s, "subtitle");
            }
        }
        ViewNodeKind::RecordRow {
            title,
            subtitle,
            trailing,
            badge,
            progress,
            ..
        } => {
            rewrite_field(title, "title");
            if let Some(s) = subtitle {
                rewrite_field(s, "subtitle");
            }
            if let Some(s) = trailing {
                rewrite_field(s, "trailing");
            }
            if let Some(s) = badge {
                rewrite_field(s, "badge");
            }
            if let Some(s) = progress {
                rewrite_field(s, "progress");
            }
        }
        ViewNodeKind::Page {
            title, subtitle, ..
        } => {
            rewrite_field(title, "title");
            if let Some(s) = subtitle {
                rewrite_field(s, "subtitle");
            }
        }
        ViewNodeKind::Section {
            title, subtitle, ..
        } => {
            if let Some(s) = title {
                rewrite_field(s, "title");
            }
            if let Some(s) = subtitle {
                rewrite_field(s, "subtitle");
            }
        }
        _ => {}
    }
    for (suffix, child) in child_nodes_mut(node) {
        normalize_query_compute_refs_in_node(child, &format!("{path}.{suffix}"), log);
    }
}

fn rewrite_blank_state_eq_all_in_node(
    node: &mut ViewNode,
    keys: &BTreeSet<String>,
    path: &str,
    log: &mut RepairLog,
) {
    match &mut node.kind {
        ViewNodeKind::ChipItem {
            active: Some(expr), ..
        } => {
            rewrite_blank_state_eq_all(expr, keys, &join_key(path, "active"), log);
        }
        ViewNodeKind::Button {
            disabled: Some(expr),
            ..
        }
        | ViewNodeKind::IconButton {
            disabled: Some(expr),
            ..
        } => {
            rewrite_blank_state_eq_all(expr, keys, &join_key(path, "disabled"), log);
        }
        _ => {}
    }
    for (suffix, child) in child_nodes_mut(node) {
        rewrite_blank_state_eq_all_in_node(child, keys, &format!("{path}.{suffix}"), log);
    }
}

fn rewrite_blank_state_eq_all(
    expr: &mut String,
    keys: &BTreeSet<String>,
    path: &str,
    log: &mut RepairLog,
) {
    let mut updated = expr.clone();
    let mut changed = false;
    for key in keys {
        let target = format!("state.{key}");
        for op in ["==", "!="] {
            for empty_lit in ["''", "\"\""] {
                if let Some(replaced) =
                    replace_state_blank_comparison(&updated, &target, op, empty_lit)
                {
                    updated = replaced;
                    changed = true;
                }
            }
        }
    }
    if changed
        && log.apply(
            "normalize_expr_punctuation",
            path,
            "blank_state_cmp",
            "all_state_cmp",
        )
    {
        *expr = updated;
    }
}

fn replace_state_blank_comparison(
    src: &str,
    state_ref: &str,
    op: &str,
    empty_lit: &str,
) -> Option<String> {
    if !src.contains(state_ref) || !src.contains(empty_lit) {
        return None;
    }
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len() + 6);
    let mut i = 0usize;
    let mut changed = false;
    while i < bytes.len() {
        if src[i..].starts_with(state_ref) {
            let before_ok = i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'_'
                    || bytes[i - 1] == b'.');
            let after_ref = i + state_ref.len();
            let after_ref_ok = after_ref == bytes.len()
                || !(bytes[after_ref].is_ascii_alphanumeric() || bytes[after_ref] == b'_');
            if before_ok && after_ref_ok {
                let mut j = after_ref;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if src[j..].starts_with(op) {
                    let after_op = j + op.len();
                    let mut k = after_op;
                    while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                        k += 1;
                    }
                    if src[k..].starts_with(empty_lit) {
                        let end = k + empty_lit.len();
                        out.push_str(&src[i..k]);
                        out.push_str("'all'");
                        i = end;
                        changed = true;
                        continue;
                    }
                }
            }
        }
        let ch = src[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    changed.then_some(out)
}

fn contains_expr_token_with_boundary(s: &str, token: &str) -> bool {
    let bytes = s.as_bytes();
    let mut start = 0;
    while let Some(rel) = s[start..].find(token) {
        let pos = start + rel;
        let boundary_ok =
            pos == 0 || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_');
        if boundary_ok {
            return true;
        }
        start = pos + token.len();
    }
    false
}

/// Returns `true` when `trimmed` is already quoted or contains obvious `holm-expr` syntax,
/// built-in function calls, or context references. Such values must never be wrapped as bare
/// string literals; malformed ones are left for Gate 2 to emit exact diagnostics.
fn looks_like_expr_or_context_ref(trimmed: &str) -> bool {
    if trimmed.starts_with('\'') || trimmed.starts_with('"') {
        return true;
    }
    const EXPR_SYNTAX: &[&str] = &["{{", "}}", "${", "==", "!=", "&&", "||", ">=", "<="];
    if EXPR_SYNTAX.iter().any(|op| trimmed.contains(op)) {
        return true;
    }
    const CONTEXT_REFS: &[&str] = &[
        "form.", "args.", "state.", "item.", "queries.", "route.", "params.",
    ];
    if CONTEXT_REFS
        .iter()
        .any(|p| contains_expr_token_with_boundary(trimmed, p))
    {
        return true;
    }
    const BUILTIN_CALLS: &[&str] = &[
        "now(",
        "len(",
        "lower(",
        "coalesce(",
        "concat(",
        "contains(",
        "round(",
        "floor(",
        "ceil(",
        "abs(",
        "pow(",
        "clamp(",
        "min(",
        "max(",
        "sum(",
        "avg(",
        "count(",
        "streak(",
        "hours_since(",
        "is_today(",
        "days_since(",
        "day(",
        "format_month(",
        "in_month(",
        "year(",
        "month(",
    ];
    BUILTIN_CALLS
        .iter()
        .any(|f| contains_expr_token_with_boundary(trimmed, f))
}

fn is_text_or_enum_field_spec_json(spec: &Value) -> bool {
    let Some(ft) = spec
        .get("field_type")
        .or_else(|| spec.get("type"))
        .and_then(Value::as_str)
    else {
        return false;
    };
    matches!(
        ft.trim().to_ascii_lowercase().as_str(),
        "text" | "enum" | "string" | "str" | "varchar"
    )
}

fn collect_entity_text_fields_json(
    root: &Map<String, Value>,
    base_ir: Option<&IslandIr>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if let Some(base) = base_ir {
        for (eid, spec) in &base.schema.entities {
            let entry = map.entry(eid.clone()).or_default();
            for (fname, fspec) in &spec.fields {
                if matches!(fspec.field_type, FieldType::Text | FieldType::Enum) {
                    entry.insert(fname.clone());
                }
            }
        }
    }
    if let Some(Value::Object(entities)) = root.get("schema").and_then(|s| s.get("entities")) {
        for (eid, espec) in entities {
            let Some(Value::Object(fields)) = espec.get("fields") else {
                continue;
            };
            let entry = map.entry(eid.clone()).or_default();
            for (fname, fspec) in fields {
                if is_text_or_enum_field_spec_json(fspec) {
                    entry.insert(fname.clone());
                }
            }
        }
    }
    if let Some(Value::Array(ops)) = root.get("ops") {
        for op in ops {
            let Some(op_name) = op.get("op").and_then(Value::as_str) else {
                continue;
            };
            match op_name {
                "schema.add_entity" => {
                    let Some(eid) = op.get("entity").and_then(Value::as_str) else {
                        continue;
                    };
                    let Some(Value::Object(fields)) = op.get("spec").and_then(|s| s.get("fields"))
                    else {
                        continue;
                    };
                    let entry = map.entry(eid.to_string()).or_default();
                    for (fname, fspec) in fields {
                        if is_text_or_enum_field_spec_json(fspec) {
                            entry.insert(fname.clone());
                        }
                    }
                }
                "schema.add_field" => {
                    let (Some(eid), Some(fname), Some(fspec)) = (
                        op.get("entity").and_then(Value::as_str),
                        op.get("field")
                            .or_else(|| op.get("field_name"))
                            .or_else(|| op.get("name"))
                            .and_then(Value::as_str),
                        op.get("spec").or_else(|| op.get("value")),
                    ) else {
                        continue;
                    };
                    if is_text_or_enum_field_spec_json(fspec) {
                        map.entry(eid.to_string())
                            .or_default()
                            .insert(fname.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    map
}

/// Repairs a single text/enum action `data` value by quoting bare plain-text literals BEFORE
/// expression punctuation normalization runs. Returns `true` when the value was quoted as a
/// string literal.
fn repair_action_data_literal_entry(
    expr_str: &mut String,
    field_path: &str,
    log: &mut RepairLog,
) -> bool {
    // Strip outer template braces without rewriting `and`/`or` so `"Coffee and tea"` stays intact.
    if let Some(stripped) = strip_outer_expr_braces(expr_str) {
        if log.apply(
            "normalize_expr_punctuation",
            field_path,
            "raw_expr",
            "clean_expr",
        ) {
            *expr_str = stripped;
        }
    }
    let trimmed = expr_str.trim();
    if trimmed.is_empty() {
        if log.apply(
            "normalize_expr_punctuation",
            field_path,
            "empty_string_literal",
            "quoted_string_literal",
        ) {
            *expr_str = "''".to_string();
            return true;
        }
        return false;
    }
    if looks_like_expr_or_context_ref(trimmed) {
        return false;
    }
    let parses = holm_expr::parse_prefixed_expr(trimmed)
        .and_then(|opt| match opt {
            Some(ast) => Ok(ast),
            None => holm_expr::parse_expr(trimmed),
        })
        .is_ok();
    if !parses
        && log.apply(
            "normalize_expr_punctuation",
            field_path,
            "bare_string_literal",
            "quoted_string_literal",
        )
    {
        *expr_str = escape_single_quoted_expr_literal(trimmed);
        return true;
    }
    false
}

fn repair_action_data_literals_in_json(
    obj: &mut Map<String, Value>,
    entity_text_fields: &BTreeMap<String, BTreeSet<String>>,
    data_path: &str,
    log: &mut RepairLog,
) {
    let Some(entity) = obj.get("entity").and_then(Value::as_str) else {
        return;
    };
    let Some(text_fields) = entity_text_fields.get(entity) else {
        return;
    };
    let Some(Value::Object(map)) = obj.get_mut("data") else {
        return;
    };
    let keys: Vec<String> = map.keys().cloned().collect();
    for field_name in keys {
        if !text_fields.contains(field_name.as_str()) {
            continue;
        }
        let Some(Value::String(expr_str)) = map.get_mut(&field_name) else {
            continue;
        };
        let field_path = join_key(data_path, &field_name);
        repair_action_data_literal_entry(expr_str, &field_path, log);
    }
}

fn escape_single_quoted_expr_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    out.push('\'');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\0' => out.push_str("\\0"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

fn repair_action_data_literals(ir: &mut IslandIr, log: &mut RepairLog) {
    let entity_text_fields: BTreeMap<String, BTreeSet<String>> = ir
        .schema
        .entities
        .iter()
        .map(|(eid, spec)| {
            let fields = spec
                .fields
                .iter()
                .filter(|(_, fs)| matches!(fs.field_type, FieldType::Text | FieldType::Enum))
                .map(|(fname, _)| fname.clone())
                .collect();
            (eid.clone(), fields)
        })
        .collect();

    let action_ids: Vec<String> = ir.actions.keys().cloned().collect();
    for aid in action_ids {
        if let Some(def) = ir.actions.get_mut(&aid) {
            repair_action_data_literals_in_steps(
                &mut def.steps,
                &format!("actions.{aid}.steps"),
                &entity_text_fields,
                log,
            );
        }
    }
}

fn repair_action_data_literals_in_steps(
    steps: &mut [ActionStep],
    path: &str,
    entity_text_fields: &BTreeMap<String, BTreeSet<String>>,
    log: &mut RepairLog,
) {
    for (idx, step) in steps.iter_mut().enumerate() {
        let step_path = join_idx(path, idx);
        match step {
            ActionStep::InsertRecord { entity, data }
            | ActionStep::UpdateRecord { entity, data, .. } => {
                let Some(text_fields) = entity_text_fields.get(entity.as_str()) else {
                    continue;
                };
                for (field_name, expr_str) in data.iter_mut() {
                    if !text_fields.contains(field_name.as_str()) {
                        continue;
                    }
                    let field_path = format!("{step_path}.data.{field_name}");
                    if repair_action_data_literal_entry(expr_str, &field_path, log) {
                        continue;
                    }
                    // Safety net for real expressions if auto_repair_candidate_ir is called directly.
                    if let Some(cleaned) = normalize_expr_punctuation_str(expr_str, true) {
                        if log.apply(
                            "normalize_expr_punctuation",
                            &field_path,
                            "raw_expr",
                            "clean_expr",
                        ) {
                            *expr_str = cleaned;
                        }
                    }
                }
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                repair_action_data_literals_in_steps(
                    then,
                    &join_key(&step_path, "then"),
                    entity_text_fields,
                    log,
                );
                repair_action_data_literals_in_steps(
                    else_steps,
                    &join_key(&step_path, "else_steps"),
                    entity_text_fields,
                    log,
                );
            }
            _ => {}
        }
    }
}

fn collect_view_ids_and_field_inputs(
    node: &ViewNode,
    all_field_input_ids: &mut BTreeSet<String>,
    island_field_inputs: &mut BTreeMap<String, Vec<String>>,
    view_field_inputs: &mut BTreeMap<String, Vec<String>>,
    form_field_inputs_by_action: &mut BTreeMap<String, BTreeMap<String, Vec<String>>>,
    view_actions: &mut BTreeSet<String>,
) {
    match &node.kind {
        ViewNodeKind::FieldInput { field, .. } => {
            all_field_input_ids.insert(node.id.clone());
            island_field_inputs
                .entry(field.clone())
                .or_default()
                .push(node.id.clone());
            view_field_inputs
                .entry(field.clone())
                .or_default()
                .push(node.id.clone());
        }
        ViewNodeKind::Form {
            submit_action,
            children,
            ..
        } => {
            view_actions.insert(submit_action.clone());
            let entry = form_field_inputs_by_action
                .entry(submit_action.clone())
                .or_default();
            for child in children {
                collect_form_field_inputs(child, entry);
            }
        }
        ViewNodeKind::Button { action, .. }
        | ViewNodeKind::IconButton { action, .. }
        | ViewNodeKind::ChipItem { action, .. } => {
            view_actions.insert(action.action.clone());
        }
        ViewNodeKind::RecordRow {
            on_tap: Some(binding),
            ..
        }
        | ViewNodeKind::EmptyState {
            action: Some(binding),
            ..
        } => {
            view_actions.insert(binding.action.clone());
        }
        ViewNodeKind::List {
            on_delete: Some(binding),
            ..
        } => {
            view_actions.insert(binding.action.clone());
        }
        _ => {}
    }
    for (_, child) in node.all_child_nodes() {
        collect_view_ids_and_field_inputs(
            child,
            all_field_input_ids,
            island_field_inputs,
            view_field_inputs,
            form_field_inputs_by_action,
            view_actions,
        );
    }
}

fn collect_form_field_inputs(node: &ViewNode, out: &mut BTreeMap<String, Vec<String>>) {
    if let ViewNodeKind::FieldInput { field, .. } = &node.kind {
        out.entry(field.clone()).or_default().push(node.id.clone());
    }
    for (_, child) in node.all_child_nodes() {
        collect_form_field_inputs(child, out);
    }
}

/// L1 reversible repair: if `validate.field_id` is not an existing `FieldInput` node id,
/// rewrite it to the uniquely matching `field_input.id`, preferring the invoking Form's scope,
/// then the invoking View's scope, then the whole island.
fn repair_validate_field_ids(ir: &mut IslandIr, log: &mut RepairLog) {
    let mut all_field_input_ids = BTreeSet::new();
    let mut island_field_inputs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut form_field_inputs_by_action: BTreeMap<String, BTreeMap<String, Vec<String>>> =
        BTreeMap::new();
    let mut view_field_inputs_by_action: BTreeMap<String, BTreeMap<String, Vec<String>>> =
        BTreeMap::new();

    for root in ir.views.values() {
        let mut view_field_inputs: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut view_actions: BTreeSet<String> = BTreeSet::new();
        collect_view_ids_and_field_inputs(
            root,
            &mut all_field_input_ids,
            &mut island_field_inputs,
            &mut view_field_inputs,
            &mut form_field_inputs_by_action,
            &mut view_actions,
        );
        for aid in view_actions {
            let target = view_field_inputs_by_action.entry(aid).or_default();
            for (field, ids) in &view_field_inputs {
                let entry = target.entry(field.clone()).or_default();
                for id in ids {
                    if !entry.contains(id) {
                        entry.push(id.clone());
                    }
                }
            }
        }
    }

    let action_ids: Vec<String> = ir.actions.keys().cloned().collect();
    for aid in action_ids {
        if let Some(def) = ir.actions.get_mut(&aid) {
            let form_map = form_field_inputs_by_action.get(&aid);
            let view_map = view_field_inputs_by_action.get(&aid);
            repair_validate_steps(
                &mut def.steps,
                &format!("actions.{aid}.steps"),
                &all_field_input_ids,
                form_map,
                view_map,
                &island_field_inputs,
                log,
            );
        }
    }
}

fn repair_validate_steps(
    steps: &mut [ActionStep],
    path: &str,
    all_field_input_ids: &BTreeSet<String>,
    form_field_inputs: Option<&BTreeMap<String, Vec<String>>>,
    view_field_inputs: Option<&BTreeMap<String, Vec<String>>>,
    island_field_inputs: &BTreeMap<String, Vec<String>>,
    log: &mut RepairLog,
) {
    for (idx, step) in steps.iter_mut().enumerate() {
        let step_path = join_idx(path, idx);
        match step {
            ActionStep::Validate {
                field_id: Some(fid),
                ..
            } => {
                if !all_field_input_ids.contains(fid.as_str()) {
                    let unique_match = form_field_inputs
                        .and_then(|m| m.get(fid.as_str()))
                        .filter(|v| v.len() == 1)
                        .or_else(|| {
                            view_field_inputs
                                .and_then(|m| m.get(fid.as_str()))
                                .filter(|v| v.len() == 1)
                        })
                        .or_else(|| {
                            island_field_inputs
                                .get(fid.as_str())
                                .filter(|v| v.len() == 1)
                        })
                        .map(|v| &v[0]);
                    if let Some(target_id) = unique_match {
                        if log.apply(
                            "repair_validate_field_id_alias",
                            &join_key(&step_path, "field_id"),
                            "schema_field_name",
                            "field_input_id",
                        ) {
                            *fid = target_id.clone();
                        }
                    }
                }
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                repair_validate_steps(
                    then,
                    &join_key(&step_path, "then"),
                    all_field_input_ids,
                    form_field_inputs,
                    view_field_inputs,
                    island_field_inputs,
                    log,
                );
                repair_validate_steps(
                    else_steps,
                    &join_key(&step_path, "else_steps"),
                    all_field_input_ids,
                    form_field_inputs,
                    view_field_inputs,
                    island_field_inputs,
                    log,
                );
            }
            _ => {}
        }
    }
}

fn replace_item_record_id_token(input: &str) -> Option<String> {
    const NEEDLE: &str = "item.record_id";
    if !input.contains(NEEDLE) {
        return None;
    }

    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut changed = false;

    while let Some(idx) = rest.find(NEEDLE) {
        let before_ok = rest[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'));
        let after_idx = idx + NEEDLE.len();
        let after_ok = rest[after_idx..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));

        out.push_str(&rest[..idx]);
        if before_ok && after_ok {
            out.push_str("item._id");
            changed = true;
        } else {
            out.push_str(NEEDLE);
        }
        rest = &rest[after_idx..];
    }
    out.push_str(rest);

    if changed {
        Some(out)
    } else {
        None
    }
}

fn apply_item_record_id_repair(target: &mut String, path: &str, log: &mut RepairLog) {
    if let Some(fixed) = replace_item_record_id_token(target) {
        if log.apply(
            "repair_item_record_id_alias",
            path,
            "item_record_id",
            "item_id",
        ) {
            *target = fixed;
        }
    }
}

fn apply_list_row_id_param_repair(
    target: &mut String,
    path: &str,
    entity_has_record_id: bool,
    entity_has_id: bool,
    log: &mut RepairLog,
) {
    let trimmed = target.trim();
    // Canonical forms are untouched.
    if trimmed == "item._id" || trimmed == "{{item._id}}" {
        return;
    }

    let is_alias = match trimmed {
        "_id" | "row.id" | "row._id" | "$item.id" | "$item._id" | "{{row.id}}" | "{{row._id}}"
        | "{{$item.id}}" | "{{$item._id}}" => true,
        "record_id" | "item.record_id" | "{{record_id}}" | "{{item.record_id}}" => {
            !entity_has_record_id
        }
        "id" | "item.id" | "{{id}}" | "{{item.id}}" => !entity_has_id,
        _ => false,
    };

    if is_alias {
        if log.apply(
            "repair_item_record_id_alias",
            path,
            "list_row_id_alias",
            "item_id",
        ) {
            *target = "item._id".to_string();
        }
        return;
    }

    if !entity_has_record_id {
        apply_item_record_id_repair(target, path, log);
    }
}

fn repair_row_action_id_params(
    binding: &mut holm_ir::ActionBinding,
    binding_path: &str,
    entity_has_record_id: bool,
    entity_has_id: bool,
    log: &mut RepairLog,
) {
    for (k, v) in &mut binding.params {
        let param_path = format!("{binding_path}.params.{k}");
        if k == "id" || k.ends_with("_id") {
            apply_list_row_id_param_repair(
                v,
                &param_path,
                entity_has_record_id,
                entity_has_id,
                log,
            );
        } else if !entity_has_record_id {
            apply_item_record_id_repair(v, &param_path, log);
        }
    }
}

fn collect_nav_params_by_view(steps: &[ActionStep], out: &mut BTreeMap<String, BTreeSet<String>>) {
    for step in steps {
        match step {
            ActionStep::Navigate {
                view_id, params, ..
            } => {
                let entry = out.entry(view_id.clone()).or_default();
                for k in params.keys() {
                    entry.insert(k.clone());
                }
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                collect_nav_params_by_view(then, out);
                collect_nav_params_by_view(else_steps, out);
            }
            _ => {}
        }
    }
}

fn preferred_view_record_param<'a>(
    nav_params: Option<&'a BTreeSet<String>>,
    param_key: Option<&str>,
) -> &'a str {
    if let Some(params) = nav_params {
        if let Some(pk) = param_key {
            if let Some(found) = params.get(pk) {
                return found.as_str();
            }
        }
        if params.contains("record_id") {
            return "record_id";
        }
        let id_like: Vec<&String> = params
            .iter()
            .filter(|k| k.as_str() == "id" || k.ends_with("_id"))
            .collect();
        if id_like.len() == 1 {
            return id_like[0].as_str();
        }
    }
    "record_id"
}

fn is_bare_ns_key(raw: &str, ns: &str) -> Option<String> {
    let rest = raw.strip_prefix(ns)?.strip_prefix('.')?;
    if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        Some(rest.to_string())
    } else {
        None
    }
}

fn repair_edit_form_record_id(
    target: &mut String,
    path: &str,
    nav_params: Option<&BTreeSet<String>>,
    log: &mut RepairLog,
) {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return;
    }
    // Wrap bare `params.<k>` or `state.<k>` into `{{...}}` so runtime eval_tmpl resolves it.
    if !trimmed.contains("{{") {
        if let Some(key) = is_bare_ns_key(trimmed, "params") {
            if log.apply(
                "repair_item_record_id_alias",
                path,
                "bare_param_ref",
                "template_param_ref",
            ) {
                *target = format!("{{{{params.{key}}}}}");
            }
            return;
        }
        if let Some(key) = is_bare_ns_key(trimmed, "state") {
            if log.apply(
                "repair_item_record_id_alias",
                path,
                "bare_state_ref",
                "template_state_ref",
            ) {
                *target = format!("{{{{state.{key}}}}}");
            }
            return;
        }
    }
    let unwrapped = trimmed
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))
        .map(str::trim)
        .unwrap_or(trimmed);
    let target_param = match unwrapped {
        "record_id" | "id" | "_id" | "route.record_id" | "args.record_id" => {
            Some(preferred_view_record_param(nav_params, None).to_string())
        }
        other => is_bare_ns_key(other, "route")
            .or_else(|| is_bare_ns_key(other, "args"))
            .map(|k| {
                if nav_params.is_some_and(|p| p.contains(&k)) {
                    k
                } else {
                    preferred_view_record_param(nav_params, Some(&k)).to_string()
                }
            }),
    };
    if let Some(pk) = target_param {
        let canonical = format!("{{{{params.{pk}}}}}");
        if *target != canonical
            && log.apply(
                "repair_item_record_id_alias",
                path,
                "edit_view_record_id_alias",
                "template_param_ref",
            )
        {
            *target = canonical;
        }
    }
}

fn repair_secondary_view_action_id_params(
    binding: &mut holm_ir::ActionBinding,
    binding_path: &str,
    nav_params: Option<&BTreeSet<String>>,
    log: &mut RepairLog,
) {
    for (k, v) in &mut binding.params {
        if !(k == "id" || k.ends_with("_id")) {
            continue;
        }
        let trimmed = v.trim();
        let unwrapped = trimmed
            .strip_prefix("{{")
            .and_then(|s| s.strip_suffix("}}"))
            .map(str::trim)
            .unwrap_or(trimmed);
        let mapped_key = match unwrapped {
            "record_id" | "id" | "_id" | "route.record_id" | "args.record_id" => {
                Some(preferred_view_record_param(nav_params, Some(k)).to_string())
            }
            other => is_bare_ns_key(other, "route").or_else(|| is_bare_ns_key(other, "args")),
        };
        if let Some(pk) = mapped_key {
            let param_path = format!("{binding_path}.params.{k}");
            let canonical = format!("params.{pk}");
            if *v != canonical
                && log.apply(
                    "repair_item_record_id_alias",
                    &param_path,
                    "edit_view_record_id_alias",
                    "param_ref",
                )
            {
                *v = canonical;
            }
        }
    }
}

/// L1 reversible repair: rewrites `item.record_id` (and common list-row ID aliases inside
/// `on_delete` / `on_tap` / row action `params.record_id` / `params.id` / `params.*_id`) to `item._id`
/// only when the target entity does NOT declare the corresponding persistent field.
/// Also normalizes edit-view `form.record_id` and secondary-view button `params.*_id` aliases to `params.<key>`.
#[cfg(test)]
fn repair_item_record_id_aliases(ir: &mut IslandIr, log: &mut RepairLog) {
    repair_item_record_id_aliases_scoped(None, ir, log);
}

fn repair_item_record_id_aliases_scoped(
    base_ir: Option<&IslandIr>,
    ir: &mut IslandIr,
    log: &mut RepairLog,
) {
    let entities_with_record_id: BTreeSet<String> = ir
        .schema
        .entities
        .iter()
        .filter(|(_, spec)| spec.fields.contains_key("record_id"))
        .map(|(eid, _)| eid.clone())
        .collect();
    let entities_with_id: BTreeSet<String> = ir
        .schema
        .entities
        .iter()
        .filter(|(_, spec)| spec.fields.contains_key("id"))
        .map(|(eid, _)| eid.clone())
        .collect();

    let query_entities: BTreeMap<String, String> = ir
        .queries
        .iter()
        .map(|(qid, spec)| (qid.clone(), spec.entity.clone()))
        .collect();
    let entity_fields: BTreeMap<String, BTreeSet<String>> = ir
        .schema
        .entities
        .iter()
        .map(|(eid, spec)| (eid.clone(), spec.fields.keys().cloned().collect()))
        .collect();

    let mut nav_params_by_view: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for def in ir.actions.values() {
        collect_nav_params_by_view(&def.steps, &mut nav_params_by_view);
    }

    let action_ids: Vec<String> = ir.actions.keys().cloned().collect();
    for aid in action_ids {
        let is_untouched_action = base_ir
            .and_then(|b| b.actions.get(&aid))
            .is_some_and(|ba| ir.actions.get(&aid) == Some(ba));
        if is_untouched_action {
            continue;
        }
        if let Some(def) = ir.actions.get_mut(&aid) {
            repair_item_record_id_in_steps(
                &mut def.steps,
                &format!("actions.{aid}.steps"),
                &entities_with_record_id,
                log,
            );
        }
    }

    let view_ids: Vec<String> = ir.views.keys().cloned().collect();
    for view_id in view_ids {
        let is_untouched_view = base_ir
            .and_then(|b| b.views.get(&view_id))
            .is_some_and(|bv| ir.views.get(&view_id) == Some(bv));
        if is_untouched_view {
            continue;
        }
        let nav_params = nav_params_by_view.get(&view_id);
        if let Some(root) = ir.views.get_mut(&view_id) {
            repair_item_record_id_in_node(
                root,
                &join_key("views", &view_id),
                None,
                nav_params,
                &entities_with_record_id,
                &entities_with_id,
                &query_entities,
                &entity_fields,
                log,
            );
        }
    }
}

fn repair_item_record_id_in_steps(
    steps: &mut [ActionStep],
    path: &str,
    entities_with_record_id: &BTreeSet<String>,
    log: &mut RepairLog,
) {
    for (idx, step) in steps.iter_mut().enumerate() {
        let step_path = join_idx(path, idx);
        match step {
            ActionStep::UpdateRecord {
                entity, record_id, ..
            }
            | ActionStep::DeleteRecord {
                entity, record_id, ..
            } => {
                if !entities_with_record_id.contains(entity.as_str()) {
                    apply_item_record_id_repair(record_id, &join_key(&step_path, "record_id"), log);
                }
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                repair_item_record_id_in_steps(
                    then,
                    &join_key(&step_path, "then"),
                    entities_with_record_id,
                    log,
                );
                repair_item_record_id_in_steps(
                    else_steps,
                    &join_key(&step_path, "else_steps"),
                    entities_with_record_id,
                    log,
                );
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn repair_item_record_id_in_node(
    node: &mut ViewNode,
    path: &str,
    row_entity: Option<&str>,
    nav_params: Option<&BTreeSet<String>>,
    entities_with_record_id: &BTreeSet<String>,
    entities_with_id: &BTreeSet<String>,
    query_entities: &BTreeMap<String, String>,
    entity_fields: &BTreeMap<String, BTreeSet<String>>,
    log: &mut RepairLog,
) {
    let entity_has_record_id =
        row_entity.is_some_and(|entity| entities_with_record_id.contains(entity));
    let entity_has_id = row_entity.is_some_and(|entity| entities_with_id.contains(entity));
    let allow_in_row = row_entity.is_some() && !entity_has_record_id;

    match &mut node.kind {
        ViewNodeKind::Form {
            entity,
            mode,
            record_id: Some(record_id),
            ..
        } => {
            if !entities_with_record_id.contains(entity.as_str()) {
                apply_item_record_id_repair(record_id, &join_key(path, "record_id"), log);
            }
            if *mode == holm_ir::FormMode::Edit && row_entity.is_none() {
                repair_edit_form_record_id(
                    record_id,
                    &join_key(path, "record_id"),
                    nav_params,
                    log,
                );
            }
        }
        ViewNodeKind::List {
            data,
            item_template,
            empty_state,
            on_delete,
            ..
        } => {
            let list_entity = data
                .strip_prefix("queries.")
                .and_then(|qid| query_entities.get(qid))
                .map(String::as_str);
            if let Some(binding) = on_delete {
                let list_has_record_id =
                    list_entity.is_some_and(|e| entities_with_record_id.contains(e));
                let list_has_id = list_entity.is_some_and(|e| entities_with_id.contains(e));
                repair_row_action_id_params(
                    binding,
                    &join_key(path, "on_delete"),
                    list_has_record_id,
                    list_has_id,
                    log,
                );
            }
            repair_item_record_id_in_node(
                item_template,
                &join_key(path, "item_template"),
                list_entity,
                nav_params,
                entities_with_record_id,
                entities_with_id,
                query_entities,
                entity_fields,
                log,
            );
            repair_item_record_id_in_node(
                empty_state,
                &join_key(path, "empty_state"),
                row_entity,
                nav_params,
                entities_with_record_id,
                entities_with_id,
                query_entities,
                entity_fields,
                log,
            );
            return;
        }
        ViewNodeKind::CoverShelf {
            data,
            title,
            subtitle,
            badge,
            progress,
            empty_state,
            ..
        } => {
            if let Some(fields) = data
                .strip_prefix("queries.")
                .and_then(|qid| query_entities.get(qid))
                .and_then(|eid| entity_fields.get(eid))
            {
                wrap_bare_row_field(title, fields, &join_key(path, "title"), log);
                if let Some(s) = subtitle {
                    wrap_bare_row_field(s, fields, &join_key(path, "subtitle"), log);
                }
                if let Some(b) = badge {
                    wrap_bare_row_field(b, fields, &join_key(path, "badge"), log);
                }
                if let Some(p) = progress {
                    wrap_bare_row_field(p, fields, &join_key(path, "progress"), log);
                }
            }
            if let Some(empty) = empty_state {
                repair_item_record_id_in_node(
                    empty,
                    &join_key(path, "empty_state"),
                    row_entity,
                    nav_params,
                    entities_with_record_id,
                    entities_with_id,
                    query_entities,
                    entity_fields,
                    log,
                );
            }
            return;
        }
        ViewNodeKind::KanbanBoard {
            data,
            title,
            subtitle,
            trailing,
            ..
        } => {
            if let Some(fields) = data
                .strip_prefix("queries.")
                .and_then(|qid| query_entities.get(qid))
                .and_then(|eid| entity_fields.get(eid))
            {
                wrap_bare_row_field(title, fields, &join_key(path, "title"), log);
                if let Some(s) = subtitle {
                    wrap_bare_row_field(s, fields, &join_key(path, "subtitle"), log);
                }
                if let Some(t) = trailing {
                    wrap_bare_row_field(t, fields, &join_key(path, "trailing"), log);
                }
            }
            return;
        }
        ViewNodeKind::QuadrantBoard { data, label, .. } => {
            if let Some(fields) = data
                .strip_prefix("queries.")
                .and_then(|qid| query_entities.get(qid))
                .and_then(|eid| entity_fields.get(eid))
            {
                wrap_bare_row_field(label, fields, &join_key(path, "label"), log);
            }
            return;
        }
        ViewNodeKind::Timeline {
            data,
            title,
            subtitle,
            badge,
            empty_state,
            ..
        } => {
            if let Some(fields) = data
                .strip_prefix("queries.")
                .and_then(|qid| query_entities.get(qid))
                .and_then(|eid| entity_fields.get(eid))
            {
                wrap_bare_row_field(title, fields, &join_key(path, "title"), log);
                if let Some(s) = subtitle {
                    wrap_bare_row_field(s, fields, &join_key(path, "subtitle"), log);
                }
                if let Some(b) = badge {
                    wrap_bare_row_field(b, fields, &join_key(path, "badge"), log);
                }
            }
            if let Some(empty) = empty_state {
                repair_item_record_id_in_node(
                    empty,
                    &join_key(path, "empty_state"),
                    row_entity,
                    nav_params,
                    entities_with_record_id,
                    entities_with_id,
                    query_entities,
                    entity_fields,
                    log,
                );
            }
            return;
        }
        ViewNodeKind::ImagePinboard {
            data,
            label,
            note_field,
            ..
        } => {
            if let Some(fields) = data
                .strip_prefix("queries.")
                .and_then(|qid| query_entities.get(qid))
                .and_then(|eid| entity_fields.get(eid))
            {
                wrap_bare_row_field(label, fields, &join_key(path, "label"), log);
                if let Some(note) = note_field {
                    wrap_bare_row_field(note, fields, &join_key(path, "note_field"), log);
                }
            }
            return;
        }
        ViewNodeKind::Filmstrip { data, caption, .. } => {
            if let Some(fields) = data
                .strip_prefix("queries.")
                .and_then(|qid| query_entities.get(qid))
                .and_then(|eid| entity_fields.get(eid))
            {
                if let Some(cap) = caption {
                    wrap_bare_row_field(cap, fields, &join_key(path, "caption"), log);
                }
            }
            return;
        }
        ViewNodeKind::MediaGallery {
            data,
            caption,
            empty_state,
            ..
        } => {
            if let Some(fields) = data
                .strip_prefix("queries.")
                .and_then(|qid| query_entities.get(qid))
                .and_then(|eid| entity_fields.get(eid))
            {
                if let Some(cap) = caption {
                    wrap_bare_row_field(cap, fields, &join_key(path, "caption"), log);
                }
            }
            if let Some(empty) = empty_state {
                repair_item_record_id_in_node(
                    empty,
                    &join_key(path, "empty_state"),
                    row_entity,
                    nav_params,
                    entities_with_record_id,
                    entities_with_id,
                    query_entities,
                    entity_fields,
                    log,
                );
            }
            return;
        }
        ViewNodeKind::RecordRow {
            title,
            subtitle,
            trailing,
            badge,
            progress,
            on_tap,
            ..
        } => {
            if let Some(eid) = row_entity {
                if let Some(fields) = entity_fields.get(eid) {
                    wrap_bare_row_field(title, fields, &join_key(path, "title"), log);
                    if let Some(s) = subtitle {
                        wrap_bare_row_field(s, fields, &join_key(path, "subtitle"), log);
                    }
                    if let Some(t) = trailing {
                        wrap_bare_row_field(t, fields, &join_key(path, "trailing"), log);
                    }
                    if let Some(b) = badge {
                        wrap_bare_row_field(b, fields, &join_key(path, "badge"), log);
                    }
                    if let Some(p) = progress {
                        wrap_bare_row_field(p, fields, &join_key(path, "progress"), log);
                    }
                }
            }
            if allow_in_row {
                apply_item_record_id_repair(title, &join_key(path, "title"), log);
                if let Some(s) = subtitle {
                    apply_item_record_id_repair(s, &join_key(path, "subtitle"), log);
                }
                if let Some(t) = trailing {
                    apply_item_record_id_repair(t, &join_key(path, "trailing"), log);
                }
                if let Some(b) = badge {
                    apply_item_record_id_repair(b, &join_key(path, "badge"), log);
                }
                if let Some(p) = progress {
                    apply_item_record_id_repair(p, &join_key(path, "progress"), log);
                }
            }
            if row_entity.is_some() {
                if let Some(binding) = on_tap {
                    repair_row_action_id_params(
                        binding,
                        &join_key(path, "on_tap"),
                        entity_has_record_id,
                        entity_has_id,
                        log,
                    );
                }
            }
        }
        ViewNodeKind::Button { action, .. }
        | ViewNodeKind::IconButton { action, .. }
        | ViewNodeKind::ChipItem { action, .. } => {
            if row_entity.is_some() {
                repair_row_action_id_params(
                    action,
                    &join_key(path, "action"),
                    entity_has_record_id,
                    entity_has_id,
                    log,
                );
            } else {
                repair_secondary_view_action_id_params(
                    action,
                    &join_key(path, "action"),
                    nav_params,
                    log,
                );
            }
        }
        ViewNodeKind::Text { content, .. } if allow_in_row => {
            apply_item_record_id_repair(content, &join_key(path, "content"), log);
        }
        _ => {}
    }

    for (suffix, child) in child_nodes_mut(node) {
        repair_item_record_id_in_node(
            child,
            &format!("{path}.{suffix}"),
            row_entity,
            nav_params,
            entities_with_record_id,
            entities_with_id,
            query_entities,
            entity_fields,
            log,
        );
    }
}

fn wrap_bare_row_field(
    value: &mut String,
    entity_fields: &BTreeSet<String>,
    path: &str,
    log: &mut RepairLog,
) {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains("{{") || trimmed.starts_with("expr(") {
        return;
    }
    if entity_fields.contains(trimmed)
        && log.apply(
            "wrap_bare_row_field",
            path,
            trimmed,
            &format!("{{{{{trimmed}}}}}"),
        )
    {
        *value = format!("{{{{{trimmed}}}}}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_item_template_string_ref_lifts_matching_sibling_child() {
        let raw = json!({
            "kind": "create_island",
            "views": {
                "home": {
                    "id": "home",
                    "type": "page",
                    "children": [
                        {
                            "id": "tx_list",
                            "type": "list",
                            "data": "queries.recent_tx",
                            "item_template": "tx_row",
                            "children": [
                                {
                                    "id": "tx_row",
                                    "type": "record_row",
                                    "title": "{{item.title}}"
                                }
                            ],
                            "empty_state": {
                                "id": "tx_empty",
                                "type": "empty_state",
                                "title": "Empty"
                            }
                        }
                    ]
                }
            }
        });

        let first = normalize_value(raw, &NormalizeContext::default());
        let list = &first.value["views"]["home"]["children"][0];
        assert_eq!(list["item_template"]["id"], "tx_row");
        assert_eq!(list["item_template"]["type"], "record_row");
        assert_eq!(list["item_template"]["title"], "{{item.title}}");
        assert!(list.get("children").is_none());
        assert!(first
            .repairs
            .iter()
            .any(|r| r.code == "resolve_list_item_template_ref"));

        // Idempotent on second pass.
        let second = normalize_value(first.value.clone(), &NormalizeContext::default());
        assert_eq!(second.value, first.value);
        assert!(!second
            .repairs
            .iter()
            .any(|r| r.code == "resolve_list_item_template_ref"));
    }

    #[test]
    fn text_content_carrier_move_survives_saturated_repair_log() {
        // Required-field identity move: with the per-round cap already
        // exhausted (limit 0), a `label` body on an explicitly typed text node
        // must still be moved to `content`; telemetry saturation must never
        // drop a required field and reject the whole patch.
        let mut log = RepairLog::with_limit(0);
        let mut obj = serde_json::Map::new();
        obj.insert(
            "type".to_string(),
            serde_json::Value::String("text".to_string()),
        );
        obj.insert(
            "label".to_string(),
            serde_json::Value::String("r7 body".to_string()),
        );
        normalize_text_node_dialect(&mut obj, "text", "node", &mut log);
        assert_eq!(
            obj["content"],
            serde_json::Value::String("r7 body".to_string())
        );
        assert!(!obj.contains_key("label"));

        // Canonical `content` always wins and no carrier is consulted.
        let mut log2 = RepairLog::with_limit(0);
        let mut obj2 = serde_json::Map::new();
        obj2.insert(
            "type".to_string(),
            serde_json::Value::String("text".to_string()),
        );
        obj2.insert(
            "content".to_string(),
            serde_json::Value::String("real".to_string()),
        );
        obj2.insert(
            "label".to_string(),
            serde_json::Value::String("other".to_string()),
        );
        normalize_text_node_dialect(&mut obj2, "text", "node", &mut log2);
        assert_eq!(
            obj2["content"],
            serde_json::Value::String("real".to_string())
        );
        assert_eq!(
            obj2["label"],
            serde_json::Value::String("other".to_string())
        );
    }

    #[test]
    fn list_item_template_keeps_unmatched_string_ref_and_other_children() {
        let raw = json!({
            "kind": "create_island",
            "views": {
                "home": {
                    "id": "home",
                    "type": "page",
                    "children": [
                        {
                            "id": "tx_list",
                            "type": "list",
                            "data": "queries.recent_tx",
                            "item_template": "missing_row",
                            "children": [
                                {
                                    "id": "other_row",
                                    "type": "record_row",
                                    "title": "{{item.title}}"
                                }
                            ]
                        }
                    ]
                }
            }
        });

        let out = normalize_value(raw, &NormalizeContext::default());
        let list = &out.value["views"]["home"]["children"][0];
        assert_eq!(list["item_template"], "missing_row");
        assert_eq!(list["children"].as_array().unwrap().len(), 1);
        assert!(!out
            .repairs
            .iter()
            .any(|r| r.code == "resolve_list_item_template_ref"));
    }

    #[test]
    fn list_item_template_lift_removes_only_matching_child_and_normalizes_it() {
        let raw = json!({
            "kind": "create_island",
            "views": {
                "home": {
                    "id": "home",
                    "type": "page",
                    "children": [
                        {
                            "id": "tx_list",
                            "type": "list",
                            "data": "queries.recent_tx",
                            "item_template": "tx_row",
                            "children": [
                                {
                                    "id": "extra_note",
                                    "type": "text",
                                    "content": "keep me"
                                },
                                {
                                    "id": "tx_row",
                                    "type": "record_row",
                                    "title": "{{item.title}}",
                                    "on_tap": "open_detail"
                                }
                            ]
                        }
                    ]
                }
            }
        });

        let out = normalize_value(raw, &NormalizeContext::default());
        let list = &out.value["views"]["home"]["children"][0];
        assert_eq!(list["item_template"]["id"], "tx_row");
        assert_eq!(list["item_template"]["on_tap"]["action"], "open_detail");
        assert_eq!(list["children"].as_array().unwrap().len(), 1);
        assert_eq!(list["children"][0]["id"], "extra_note");
    }

    #[test]
    fn button_sibling_params_folds_into_string_action_and_normalizes_record_id() {
        let raw = json!({
            "kind": "create_island",
            "views": {
                "home": {
                    "id": "home",
                    "type": "page",
                    "children": [
                        {
                            "id": "del_btn",
                            "type": "button",
                            "label": "Delete",
                            "action": "delete_tx",
                            "params": {
                                "record_id": {"expr": "{{item.id}}"},
                                "source": "detail"
                            }
                        }
                    ]
                }
            }
        });

        let first = normalize_value(raw, &NormalizeContext::default());
        let btn = &first.value["views"]["home"]["children"][0];
        assert_eq!(btn["action"]["action"], "delete_tx");
        assert_eq!(btn["action"]["params"]["record_id"], "{{item.id}}");
        assert_eq!(btn["action"]["params"]["source"], "detail");
        assert!(btn.get("params").is_none());
        assert!(first
            .repairs
            .iter()
            .any(|r| r.code == "fold_sibling_action_params"));
        assert!(first
            .repairs
            .iter()
            .any(|r| r.code == "normalize_string_wrapped_record_id"));

        // Idempotent on second pass.
        let second = normalize_value(first.value.clone(), &NormalizeContext::default());
        assert_eq!(second.value, first.value);
        assert!(!second
            .repairs
            .iter()
            .any(|r| r.code == "fold_sibling_action_params"));
    }

    #[test]
    fn button_sibling_params_counterexample_non_object_or_already_object_action() {
        let non_object_params = json!({
            "kind": "create_island",
            "views": {
                "home": {
                    "id": "home",
                    "type": "page",
                    "children": [
                        {
                            "id": "b1",
                            "type": "button",
                            "label": "Run",
                            "action": "run_cmd",
                            "params": "not_an_object"
                        }
                    ]
                }
            }
        });
        let out = normalize_value(non_object_params, &NormalizeContext::default());
        let btn = &out.value["views"]["home"]["children"][0];
        assert_eq!(btn["action"]["action"], "run_cmd");
        assert!(btn["action"].get("params").is_none());
        assert_eq!(btn["params"], "not_an_object");
        assert!(!out
            .repairs
            .iter()
            .any(|r| r.code == "fold_sibling_action_params"));
    }

    #[test]
    fn creative_primitives_normalize_type_and_field_aliases() {
        let raw = json!({
            "kind": "create_island",
            "views": {
                "home": {
                    "id": "home",
                    "type": "page",
                    "title": "Demo",
                    "children": [
                        { "id": "hm", "type": "heatmap", "data": "queries.logs", "date_key": "ts", "range_days": 90, "on_day_tap": "open_day" },
                        { "id": "tm", "type": "pomodoro", "duration_seconds": 1500, "presets": [300, 1500], "on_complete": "log_focus" },
                        { "id": "kb", "type": "kanban", "data": "queries.tasks", "status_field": "stage", "title": "{{item.title}}", "on_move": "move_task" },
                        { "id": "st", "type": "stamp_wall", "data": "queries.logs", "timestamp_field": "ts", "goal": 30, "on_stamp": "add_stamp" },
                        { "id": "pk", "type": "blind_box", "choices": ["A", "B"], "cta": "Go", "on_pick": "pick_one" },
                        { "id": "mg", "type": "photos", "data": "queries.pics", "photo_field": "img", "cols": 3, "on_add": "add_pic" }
                    ]
                }
            }
        });
        let out = normalize_value(raw, &NormalizeContext::default());
        let ch = out.value["views"]["home"]["children"]
            .as_array()
            .expect("children");
        assert_eq!(ch[0]["type"], "heatmap_grid");
        assert_eq!(ch[0]["date_field"], "ts");
        assert_eq!(ch[0]["days"], 90);
        assert_eq!(ch[0]["on_day_tap"]["action"], "open_day");
        assert_eq!(ch[1]["type"], "live_timer");
        assert_eq!(ch[1]["default_seconds"], 1500);
        assert_eq!(ch[1]["preset_seconds"], json!([300, 1500]));
        assert_eq!(ch[1]["on_complete"]["action"], "log_focus");
        assert_eq!(ch[2]["type"], "kanban_board");
        assert_eq!(ch[2]["group_field"], "stage");
        assert_eq!(ch[2]["on_move"]["action"], "move_task");
        assert_eq!(ch[3]["type"], "stamp_grid");
        assert_eq!(ch[3]["date_field"], "ts");
        assert_eq!(ch[3]["target_count"], 30);
        assert_eq!(ch[3]["on_stamp"]["action"], "add_stamp");
        assert_eq!(ch[4]["type"], "random_picker");
        assert_eq!(ch[4]["options"], json!(["A", "B"]));
        assert_eq!(ch[4]["button_label"], "Go");
        assert_eq!(ch[4]["on_pick"]["action"], "pick_one");
        assert_eq!(ch[5]["type"], "media_gallery");
        assert_eq!(ch[5]["media_field"], "img");
        assert_eq!(ch[5]["columns"], 3);
        assert_eq!(ch[5]["on_add"]["action"], "add_pic");
    }

    #[test]
    fn wraps_bare_record_row_field_names_in_list_item_template() {
        let mut ir: IslandIr = serde_json::from_value(json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "creative_studio",
                "name": "全能创意工作室",
                "icon": "sparkles",
                "accent": "indigo"
            },
            "schema": {
                "entities": {
                    "projects": {
                        "fields": {
                            "title": { "field_type": "text", "required": true },
                            "status": { "field_type": "text", "required": true },
                            "note": { "field_type": "text", "required": false }
                        }
                    }
                }
            },
            "queries": {
                "all_projects": { "entity": "projects" }
            },
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "工作室",
                    "children": [
                        {
                            "id": "proj_list",
                            "type": "list",
                            "data": "queries.all_projects",
                            "item_template": {
                                "id": "proj_row",
                                "type": "record_row",
                                "title": "title",
                                "badge": "status",
                                "subtitle": "note",
                                "trailing": "固定后缀"
                            },
                            "empty_state": {
                                "id": "proj_empty",
                                "type": "empty_state",
                                "title": "暂无项目"
                            }
                        }
                    ]
                }
            },
            "actions": {}
        }))
        .expect("parse ir");

        let mut log = RepairLog::default();
        repair_item_record_id_aliases(&mut ir, &mut log);
        let ViewNodeKind::Page { children, .. } = &ir.views["home"].kind else {
            panic!("expected page");
        };
        let ViewNodeKind::List { item_template, .. } = &children[0].kind else {
            panic!("expected list");
        };
        let ViewNodeKind::RecordRow {
            title,
            badge,
            subtitle,
            trailing,
            ..
        } = &item_template.kind
        else {
            panic!("expected record_row");
        };
        assert_eq!(title, "{{title}}");
        assert_eq!(badge.as_deref(), Some("{{status}}"));
        assert_eq!(subtitle.as_deref(), Some("{{note}}"));
        assert_eq!(trailing.as_deref(), Some("固定后缀"));
        assert!(log.repairs.iter().any(|r| r.code == "wrap_bare_row_field"));
    }

    #[test]
    fn wraps_bare_field_names_across_all_creative_primitives() {
        let mut ir: IslandIr = serde_json::from_value(json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "creative_norm",
                "name": "Creative Norm",
                "icon": "sparkles",
                "accent": "amber"
            },
            "schema": {
                "entities": {
                    "items": {
                        "fields": {
                            "title": { "field_type": "text", "required": true },
                            "notes": { "field_type": "text" },
                            "status": { "field_type": "enum", "enum_values": ["todo", "done"] },
                            "effort": { "field_type": "number" },
                            "impact": { "field_type": "number" },
                            "logged_at": { "field_type": "text" },
                            "photo": { "field_type": "text" }
                        }
                    }
                }
            },
            "queries": {
                "all_items": { "entity": "items" }
            },
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "Home",
                    "children": [
                        { "id": "cs1", "type": "cover_shelf", "data": "queries.all_items", "title": "title", "subtitle": "notes", "badge": "status", "cover_field": "photo" },
                        { "id": "kb1", "type": "kanban_board", "data": "queries.all_items", "group_field": "status", "title": "title", "subtitle": "notes", "trailing": "status", "on_move": { "action": "noop" } },
                        { "id": "qb1", "type": "quadrant_board", "data": "queries.all_items", "x_field": "effort", "y_field": "impact", "label": "title" },
                        { "id": "tl1", "type": "timeline", "data": "queries.all_items", "date_field": "logged_at", "title": "title", "subtitle": "notes", "badge": "status" },
                        { "id": "mg1", "type": "media_gallery", "data": "queries.all_items", "media_field": "photo", "caption": "title" }
                    ]
                }
            },
            "actions": { "noop": { "steps": [] } }
        }))
        .expect("parse ir");

        let mut log = RepairLog::default();
        repair_item_record_id_aliases(&mut ir, &mut log);
        let ViewNodeKind::Page { children, .. } = &ir.views["home"].kind else {
            panic!("expected page");
        };
        assert!(
            matches!(&children[0].kind, ViewNodeKind::CoverShelf { title, subtitle, badge, .. } if title == "{{title}}" && subtitle.as_deref() == Some("{{notes}}") && badge.as_deref() == Some("{{status}}"))
        );
        assert!(
            matches!(&children[1].kind, ViewNodeKind::KanbanBoard { title, subtitle, trailing, .. } if title == "{{title}}" && subtitle.as_deref() == Some("{{notes}}") && trailing.as_deref() == Some("{{status}}"))
        );
        assert!(
            matches!(&children[2].kind, ViewNodeKind::QuadrantBoard { label, .. } if label == "{{title}}")
        );
        assert!(
            matches!(&children[3].kind, ViewNodeKind::Timeline { title, subtitle, badge, .. } if title == "{{title}}" && subtitle.as_deref() == Some("{{notes}}") && badge.as_deref() == Some("{{status}}"))
        );
        assert!(
            matches!(&children[4].kind, ViewNodeKind::MediaGallery { caption, .. } if caption.as_deref() == Some("{{title}}"))
        );
    }
}
