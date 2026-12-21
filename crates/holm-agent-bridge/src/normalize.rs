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
    ("progressview", "progress_bar", None),
    ("segmented", "segmented_control", None),
    ("segmentedpicker", "segmented_control", None),
    ("segmentedtabs", "segmented_control", None),
    ("segment", "segmented_control", None),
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

    lift_misnested_top_sections_out_of_schema(root, log);

    normalize_top_level_shape_output(root, log);

    let mut lifted_theme_ops: Vec<Value> = Vec::new();
    let is_patch_kind = root.get("kind").and_then(Value::as_str) == Some("patch");
    if is_patch_kind {
        if let Some(mut theme_val) = root.remove("theme") {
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
    if let Some(actions_val) = root.get_mut("actions") {
        normalize_actions_map(actions_val, "actions", &entity_text_fields, log);
    }

    let mut used_ids = collect_existing_json_ids(root);
    if let Some(base) = ctx.base_ir {
        for view in base.views.values() {
            for id in view.collect_subtree_ids() {
                used_ids.insert(id);
            }
        }
    }
    let mut auto_counter = 1usize;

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
            let is_threshold_line = path.ends_with(".threshold_line") || path == "threshold_line";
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
        "warn" | "caution" | "yellow" | "amber" | "orange" => Some("warning"),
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
    if !is_create {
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
        let mapped = match ft_str.as_str() {
            "string" | "str" | "varchar" => "text",
            "int" | "integer" | "float" | "double" | "decimal" | "numeric" => "number",
            "boolean" => "bool",
            "date" | "datetime" | "time" | "ts" => "timestamp",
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
            if !obj.contains_key("steps") && obj.contains_key("op") {
                if !log.apply("repair_envelope_fields", path, "bare_step", "action_def") {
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

    let op_name = obj.get("op").and_then(Value::as_str).map(str::to_owned);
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

const PROPS_PATCH_ALIASES: &[&str] = &["props", "properties", "changes", "updates", "set", "patch"];

fn normalize_patch_op(
    op: &mut Value,
    path: &str,
    entity_text_fields: &BTreeMap<String, BTreeSet<String>>,
    used_ids: &mut BTreeSet<String>,
    auto_counter: &mut usize,
    log: &mut RepairLog,
) {
    let Some(obj) = op.as_object_mut() else {
        return;
    };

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
            if let Some(Value::Object(patch)) = obj.get_mut("props_patch") {
                promote_segmented_options(
                    patch,
                    &join_key(&join_key(path, "props_patch"), "options"),
                    log,
                );
                let patch_path = join_key(path, "props_patch");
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
            fold_object_key_alias(obj, "spec", &["query", "value"], path, log);
            if let Some(spec) = obj.get_mut("spec") {
                normalize_query_spec_exprs(spec, &join_key(path, "spec"), log);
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
        }
        "form" => {
            unwrap_string_wrapped_record_id(obj, &join_key(path, "record_id"), log);
            normalize_expr_punctuation_field(obj, "record_id", &join_key(path, "record_id"), log);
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
    repair_item_record_id_aliases_scoped(base_ir, ir, log);
    repair_action_bare_identifiers(ir, log);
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
        | ViewNodeKind::ActionChips { children }
        | ViewNodeKind::Form { children, .. } => children
            .iter_mut()
            .enumerate()
            .map(|(i, n)| (format!("children[{i}]"), n))
            .collect(),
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
        | "metro" | "bicycle" | "airplane" | "ferry" => "figure.walk",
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
    let Some(obj) = spec.as_object_mut() else {
        return;
    };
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
