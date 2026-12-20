use serde_json::{Map, Value};

/// Maximum serialized bytes allowed for inline responses and HTML inline return (256 KiB).
pub const MAX_INLINE_BYTES: usize = 256 * 1024;
/// Maximum byte length of any single string field in `query_records` responses (2 KiB).
pub const MAX_FIELD_BYTES: usize = 2 * 1024;
/// Maximum character length of a sanitized error message.
pub const MAX_ERROR_CHARS: usize = 512;

pub const REDACTED_MARKER: &str = "[REDACTED]";
const TRUNCATED_SUFFIX: &str = "…[truncated]";

const INTERNAL_SYNC_KEYS: &[&str] = &[
    "field_hlcs_json",
    "field_hlcs",
    "hlc_ts",
    "deleted_hlc",
    "deleted_at",
    "device_id",
    "sync_meta",
];

const SENSITIVE_KEY_SUBSTRINGS: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "api_key",
    "apikey",
    "private_key",
    "access_key",
    "credential",
    "authorization",
    "bearer",
    "cookie",
    "session_id",
    "master_key",
    "recovery_code",
];

const SECRET_VALUE_PREFIXES: &[&str] = &[
    "sk-", "ghp_", "gho_", "glpat-", "AKIA", "ASIA", "HLMK1-", "Bearer ", "xoxb-", "xoxp-",
];

const SENSITIVE_QUERY_KEYS: &[&str] = &[
    "token",
    "api_key",
    "apikey",
    "access_token",
    "secret",
    "key",
    "sig",
    "signature",
    "password",
];

/// Returns `true` if `key` is internal SQLite/sync metadata that must never leave `query_records`.
#[must_use]
pub fn is_internal_sync_key(key: &str) -> bool {
    INTERNAL_SYNC_KEYS.contains(&key)
}

/// Returns `true` if `key` looks like a secret/credential field name.
#[must_use]
pub fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SENSITIVE_KEY_SUBSTRINGS
        .iter()
        .any(|needle| lower.contains(needle))
}

/// Returns `true` if `text` starts with a known secret/API-key prefix.
#[must_use]
pub fn looks_like_secret_value(text: &str) -> bool {
    let trimmed = text.trim_start();
    SECRET_VALUE_PREFIXES
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
}

/// Truncates a string to at most `max_bytes` UTF-8 bytes without splitting a scalar value.
#[must_use]
pub fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> String {
    if input.len() <= max_bytes {
        return input.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(end + TRUNCATED_SUFFIX.len());
    out.push_str(&input[..end]);
    out.push_str(TRUNCATED_SUFFIX);
    out
}

/// Redacts sensitive field values and truncates oversized strings inside a record row map.
#[must_use]
pub fn redact_and_strip_row(row: Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::with_capacity(row.len());
    for (key, value) in row {
        if is_internal_sync_key(&key) {
            continue;
        }
        let cleaned = if is_sensitive_key(&key) {
            Value::String(REDACTED_MARKER.to_string())
        } else {
            sanitize_field_value(value)
        };
        out.insert(key, cleaned);
    }
    out
}

fn sanitize_field_value(value: Value) -> Value {
    match value {
        Value::String(s) => {
            if looks_like_secret_value(&s) {
                Value::String(REDACTED_MARKER.to_string())
            } else {
                Value::String(truncate_utf8_bytes(&s, MAX_FIELD_BYTES))
            }
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sanitize_field_value).collect()),
        Value::Object(map) => Value::Object(redact_and_strip_row(map)),
        other => other,
    }
}

/// Sanitizes diagnostic/error strings before returning to callers or writing to `stderr`.
/// Scrubs secret tokens, `Bearer` credentials, URL query secrets, email addresses, and
/// long digit sequences (>= 8 consecutive digits), then caps length to `MAX_ERROR_CHARS`.
#[must_use]
pub fn sanitize_error_message(raw: &str) -> String {
    let single_line: String = raw
        .chars()
        .map(|c| match c {
            '\n' | '\r' | '\t' => ' ',
            other => other,
        })
        .collect();

    let s = redact_bearer_tokens(&single_line);
    let s = redact_secret_prefixes(&s);
    let s = redact_query_secrets(&s);
    let s = redact_emails(&s);
    let s = redact_long_digit_runs(&s, 8);

    if s.chars().count() <= MAX_ERROR_CHARS {
        s
    } else {
        let mut out: String = s.chars().take(MAX_ERROR_CHARS).collect();
        out.push_str("...");
        out
    }
}

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | '/' | '=')
}

fn redact_bearer_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if lower[i..].starts_with("bearer ") {
            out.push_str(&input[i..i + 7]);
            i += 7;
            while i < input.len() && input.as_bytes()[i].is_ascii_whitespace() {
                out.push(input.as_bytes()[i] as char);
                i += 1;
            }
            let start = i;
            while i < input.len() {
                let ch = input[i..].chars().next().unwrap_or(' ');
                if is_token_char(ch) {
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            if i > start {
                out.push_str(REDACTED_MARKER);
            }
        } else {
            let ch = input[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_secret_prefixes(input: &str) -> String {
    const PREFIXES: &[&str] = &[
        "sk-", "ghp_", "gho_", "glpat-", "AKIA", "ASIA", "HLMK1-", "xoxb-", "xoxp-",
    ];
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let matched = PREFIXES.iter().find(|p| input[i..].starts_with(**p));
        if let Some(prefix) = matched {
            let prev_is_word = i > 0
                && input[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if !prev_is_word {
                let mut end = i + prefix.len();
                while end < input.len() {
                    let ch = input[end..].chars().next().unwrap_or(' ');
                    if is_token_char(ch) {
                        end += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if end > i + prefix.len() {
                    out.push_str(REDACTED_MARKER);
                    i = end;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_query_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let ch = input[i..].chars().next().unwrap_or(' ');
        if ch == '?' || ch == '&' {
            out.push(ch);
            i += ch.len_utf8();
            let rest_lower = input[i..].to_ascii_lowercase();
            if let Some(eq_pos) = rest_lower.find('=') {
                let key = &rest_lower[..eq_pos];
                let delim_before_eq = key.chars().any(|c| !c.is_ascii_alphanumeric() && c != '_');
                if !delim_before_eq && SENSITIVE_QUERY_KEYS.contains(&key) {
                    out.push_str(&input[i..i + eq_pos + 1]);
                    i += eq_pos + 1;
                    while i < input.len() {
                        let vch = input[i..].chars().next().unwrap_or(' ');
                        if vch == '&'
                            || vch == '#'
                            || vch.is_whitespace()
                            || vch == '"'
                            || vch == '\''
                        {
                            break;
                        }
                        i += vch.len_utf8();
                    }
                    out.push_str(REDACTED_MARKER);
                    continue;
                }
            }
        } else {
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_emails(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut word_start = true;
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let mut idx = 0;
    while idx < chars.len() {
        let (byte_pos, ch) = chars[idx];
        if word_start && (ch.is_ascii_alphanumeric() || ch == '_') {
            let mut end_idx = idx;
            let mut saw_at = false;
            let mut saw_dot_after_at = false;
            let mut valid = true;
            while end_idx < chars.len() {
                let c = chars[end_idx].1;
                if c == '@' {
                    if saw_at || end_idx == idx {
                        valid = false;
                        break;
                    }
                    saw_at = true;
                } else if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+') {
                    if saw_at && c == '.' {
                        saw_dot_after_at = true;
                    }
                } else {
                    break;
                }
                end_idx += 1;
            }
            if valid && saw_at && saw_dot_after_at && end_idx > idx + 3 {
                let candidate = if end_idx < chars.len() {
                    &input[byte_pos..chars[end_idx].0]
                } else {
                    &input[byte_pos..]
                };
                if !candidate.ends_with('.') && !candidate.ends_with('@') {
                    out.push_str(REDACTED_MARKER);
                    idx = end_idx;
                    word_start = true;
                    continue;
                }
            }
        }
        out.push(ch);
        word_start = !ch.is_ascii_alphanumeric() && !matches!(ch, '.' | '-' | '_' | '+' | '@');
        idx += 1;
    }
    out
}

fn redact_long_digit_runs(input: &str, min_len: usize) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let mut end = i;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            if end - i >= min_len {
                out.push_str(REDACTED_MARKER);
            } else {
                for &c in &chars[i..end] {
                    out.push(c);
                }
            }
            i = end;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}
