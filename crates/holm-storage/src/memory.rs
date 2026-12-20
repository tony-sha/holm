//! Local-first Shaper Memory CRUD, strict privacy guard, sync metadata helpers,
//! and atomic transaction support for `memory_upsert` / `memory_delete` E2EE replication.

use std::collections::BTreeMap;

use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::{Result, StorageError};
use crate::hlc::{compare_hlc, HlcClock};
use crate::sync::blob_status;
use crate::types::op_kind;
use crate::{HolmStorage, StorageInner};

/// Reserved global preference scope ID used for Shaper Memory E2EE replication.
/// Intentionally outside the business island regex `^[a-z][a-z0-9_]{1,47}$` so it never collides
/// with user islands.
pub const GLOBAL_PREFS_ISLAND_ID: &str = "__holm_global_prefs__";

/// Maximum Unicode character length of `shaper_memories.content`.
pub const MAX_MEMORY_CONTENT_CHARS: usize = 240;

/// Maximum Unicode character length of `shaper_memories.key_slug`.
pub const MAX_MEMORY_KEY_SLUG_CHARS: usize = 64;

/// `sync_meta` key marking that the one-time v0.2.0 rescan of `corrupt_quarantined` blobs ran.
pub const META_MEMORY_SYNC_V2_RESCAN_DONE: &str = "memory_sync_v2_rescan_done";

/// Allowed explicit preference categories for Shaper Memory (Design v2 §3.2 B.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryCategory {
    StyleLayout,
    UnitThreshold,
    FavoriteInstruction,
}

impl MemoryCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StyleLayout => "style_layout",
            Self::UnitThreshold => "unit_threshold",
            Self::FavoriteInstruction => "favorite_instruction",
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        match raw {
            "style_layout" => Ok(Self::StyleLayout),
            "unit_threshold" => Ok(Self::UnitThreshold),
            "favorite_instruction" => Ok(Self::FavoriteInstruction),
            other => Err(StorageError::InvalidArgument(format!(
                "invalid memory category: {other}"
            ))),
        }
    }
}

/// Persisted row in `shaper_memories` including field-level HLC metadata and soft-delete fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShaperMemory {
    pub memory_id: String,
    pub category: MemoryCategory,
    pub key_slug: String,
    pub content: String,
    pub enabled: bool,
    pub hlc_ts: String,
    pub field_hlcs: BTreeMap<String, String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
    pub deleted_hlc: Option<String>,
}

/// Validate explicit Shaper Memory fields against length limits and privacy leakage rules.
///
/// Rejects empty/oversized/multi-line inputs as well as likely secrets, API key prefixes,
/// email addresses, URLs containing query tokens, bearer credentials, bank card numbers,
/// phone numbers, and long digit runs (`>= 8` contiguous digits or `>= 10` grouped digits).
pub fn validate_memory_input(key_slug: &str, content: &str) -> Result<()> {
    let slug = key_slug.trim();
    if slug.is_empty() {
        return Err(StorageError::InvalidArgument(
            "memory key_slug cannot be empty".to_string(),
        ));
    }
    if slug.chars().count() > MAX_MEMORY_KEY_SLUG_CHARS {
        return Err(StorageError::InvalidArgument(format!(
            "memory key_slug exceeds {MAX_MEMORY_KEY_SLUG_CHARS} characters"
        )));
    }
    if slug.chars().any(|c| c.is_control()) {
        return Err(StorageError::InvalidArgument(
            "memory key_slug cannot contain control or newline characters".to_string(),
        ));
    }

    let text = content.trim();
    if text.is_empty() {
        return Err(StorageError::InvalidArgument(
            "memory content cannot be empty".to_string(),
        ));
    }
    if text.chars().count() > MAX_MEMORY_CONTENT_CHARS {
        return Err(StorageError::InvalidArgument(format!(
            "memory content exceeds {MAX_MEMORY_CONTENT_CHARS} characters"
        )));
    }
    if text
        .chars()
        .any(|c| c == '\n' || c == '\r' || c.is_control())
    {
        return Err(StorageError::InvalidArgument(
            "memory content must be single-line plain text".to_string(),
        ));
    }

    if let Some(reason) = detect_sensitive_content(slug).or_else(|| detect_sensitive_content(text))
    {
        return Err(StorageError::InvalidArgument(format!(
            "memory rejected by privacy guard: {reason}"
        )));
    }

    Ok(())
}

fn detect_sensitive_content(text: &str) -> Option<&'static str> {
    if contains_secret_prefix(text) {
        return Some("suspected API key or secret token detected");
    }
    if contains_bearer_token(text) {
        return Some("suspected bearer credential detected");
    }
    if contains_url_with_query_token(text) {
        return Some("URL with query token or credential detected");
    }
    if contains_email(text) {
        return Some("email address detected");
    }
    if contains_long_digit_sequence(text) {
        return Some("long numeric sequence (possible phone/card/ID number) detected");
    }
    None
}

fn is_token_boundary_before(bytes: &[u8], idx: usize) -> bool {
    idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric()
}

fn contains_secret_prefix(text: &str) -> bool {
    const CASE_SENSITIVE_PREFIXES: &[&str] = &["AKIA", "ASIA", "AIza"];
    const LOWER_PREFIXES: &[&str] = &[
        "sk-",
        "sk_live_",
        "sk_test_",
        "pk_live_",
        "pk_test_",
        "rk_live_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "xoxs-",
        "hf_",
        "sq0atp-",
        "sq0csp-",
        "-----begin ",
    ];

    let raw_bytes = text.as_bytes();
    for prefix in CASE_SENSITIVE_PREFIXES {
        let mut search = 0;
        while let Some(rel) = text[search..].find(prefix) {
            let abs = search + rel;
            if is_token_boundary_before(raw_bytes, abs) {
                let tail = &text[abs + prefix.len()..];
                if tail.len() >= 4
                    && tail
                        .bytes()
                        .take(4)
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                {
                    return true;
                }
            }
            search = abs + prefix.len();
        }
    }

    let lower = text.to_ascii_lowercase();
    let lower_bytes = lower.as_bytes();
    for prefix in LOWER_PREFIXES {
        let mut search = 0;
        while let Some(rel) = lower[search..].find(prefix) {
            let abs = search + rel;
            if is_token_boundary_before(lower_bytes, abs) {
                if *prefix == "-----begin " {
                    return true;
                }
                let tail = &lower[abs + prefix.len()..];
                if tail
                    .bytes()
                    .next()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                {
                    return true;
                }
            }
            search = abs + prefix.len();
        }
    }

    // JWT prefix: `eyJ...` containing a dot separator.
    let mut search = 0;
    while let Some(rel) = text[search..].find("eyJ") {
        let abs = search + rel;
        if is_token_boundary_before(raw_bytes, abs) {
            let rest = &text[abs..];
            let token_end = rest
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_' && c != '-')
                .unwrap_or(rest.len());
            let token = &rest[..token_end];
            if token.len() >= 16 && token.contains('.') {
                return true;
            }
        }
        search = abs + 3;
    }

    false
}

fn contains_bearer_token(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut search = 0;
    while let Some(rel) = lower[search..].find("bearer ") {
        let abs = search + rel;
        if is_token_boundary_before(bytes, abs) {
            let after = lower[abs + 7..].trim_start();
            let tok_len = after
                .find(|c: char| c.is_whitespace())
                .unwrap_or(after.len());
            if tok_len >= 8 {
                return true;
            }
        }
        search = abs + 7;
    }
    false
}

fn contains_url_with_query_token(text: &str) -> bool {
    const SENSITIVE_PARAMS: &[&str] = &[
        "token=",
        "api_key=",
        "apikey=",
        "key=",
        "access_token=",
        "refresh_token=",
        "auth=",
        "secret=",
        "sig=",
        "signature=",
        "password=",
        "passwd=",
        "bearer=",
        "client_secret=",
    ];
    let lower = text.to_ascii_lowercase();
    for scheme in ["https://", "http://"] {
        let mut search = 0;
        while let Some(rel) = lower[search..].find(scheme) {
            let abs = search + rel;
            let rest = &lower[abs..];
            let end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')'))
                .unwrap_or(rest.len());
            let url = &rest[..end];
            if let Some(q_idx) = url.find('?') {
                let query = &url[q_idx + 1..];
                for param in SENSITIVE_PARAMS {
                    if query.starts_with(param)
                        || query.contains(&format!("&{param}"))
                        || query.contains(&format!(";{param}"))
                    {
                        return true;
                    }
                }
            }
            search = abs + scheme.len();
        }
    }
    false
}

fn contains_email(text: &str) -> bool {
    for raw_tok in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | ';'
                    | ':'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '<'
                    | '>'
                    | '"'
                    | '\''
                    | '，'
                    | '；'
                    | '。'
            )
    }) {
        let tok = raw_tok.trim_matches(|c: char| matches!(c, '.' | '!' | '?'));
        let Some((local, domain)) = tok.split_once('@') else {
            continue;
        };
        if domain.contains('@') || local.is_empty() || domain.is_empty() {
            continue;
        }
        let local_ok = local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-'));
        if !local_ok {
            continue;
        }
        let labels: Vec<&str> = domain.split('.').collect();
        if labels.len() < 2 || labels.iter().any(|l| l.is_empty()) {
            continue;
        }
        let tld = labels[labels.len() - 1];
        let domain_ok = labels
            .iter()
            .all(|l| l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            && tld.len() >= 2
            && tld.bytes().all(|b| b.is_ascii_alphabetic());
        if domain_ok {
            return true;
        }
    }
    false
}

fn contains_long_digit_sequence(text: &str) -> bool {
    // 1. Any contiguous run of >= 8 ASCII digits (IDs, phones, long numbers).
    let mut contiguous = 0usize;
    for b in text.bytes() {
        if b.is_ascii_digit() {
            contiguous += 1;
            if contiguous >= 8 {
                return true;
            }
        } else {
            contiguous = 0;
        }
    }

    // 2. Grouped digits separated by `-`, ` `, or `.` totaling >= 10 digits (cards / formatted phones).
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let mut total_digits = 0usize;
            let mut j = i;
            while j < bytes.len() {
                if bytes[j].is_ascii_digit() {
                    total_digits += 1;
                    j += 1;
                } else if matches!(bytes[j], b'-' | b' ' | b'.')
                    && j + 1 < bytes.len()
                    && bytes[j + 1].is_ascii_digit()
                {
                    j += 1;
                } else {
                    break;
                }
            }
            if total_digits >= 10 {
                return true;
            }
            i = j;
        } else {
            i += 1;
        }
    }

    false
}

const MEMORY_COLUMNS: &str = "memory_id, category, key_slug, content, enabled, hlc_ts, field_hlcs_json, created_at, updated_at, deleted_at, deleted_hlc";

fn map_memory_row(row: &Row<'_>) -> rusqlite::Result<ShaperMemory> {
    let category_str: String = row.get(1)?;
    let field_hlcs_json: String = row.get(6)?;
    let enabled_int: i64 = row.get(4)?;
    let category = MemoryCategory::parse(&category_str).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let field_hlcs: BTreeMap<String, String> =
        serde_json::from_str(&field_hlcs_json).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
        })?;
    Ok(ShaperMemory {
        memory_id: row.get(0)?,
        category,
        key_slug: row.get(2)?,
        content: row.get(3)?,
        enabled: enabled_int != 0,
        hlc_ts: row.get(5)?,
        field_hlcs,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        deleted_at: row.get(9)?,
        deleted_hlc: row.get(10)?,
    })
}

/// Transaction handle scoped to Shaper Memory sync replay (atomic with `sync_applied_ops`,
/// `sync_pending_ops`, and `HlcClock`).
pub struct MemorySyncTx<'a> {
    tx: Transaction<'a>,
    clock: &'a mut HlcClock,
}

impl MemorySyncTx<'_> {
    pub fn observe_hlc(&mut self, hlc_ts: &str) {
        self.clock.observe(hlc_ts);
    }

    pub fn is_op_applied(&self, op_id: &str) -> Result<bool> {
        let found = self
            .tx
            .query_row(
                "SELECT 1 FROM sync_applied_ops WHERE op_id = ?1
                 UNION ALL SELECT 1 FROM oplog WHERE op_id = ?1 LIMIT 1",
                params![op_id],
                |_| Ok(()),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn mark_op_applied(
        &mut self,
        op_id: &str,
        island_id: &str,
        device_id: &str,
        hlc_ts: &str,
        now_ms: i64,
    ) -> Result<()> {
        self.tx.execute(
            "INSERT OR IGNORE INTO sync_applied_ops (op_id, island_id, device_id, hlc_ts, applied_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![op_id, island_id, device_id, hlc_ts, now_ms],
        )?;
        Ok(())
    }

    pub fn delete_pending_op(&mut self, op_id: &str) -> Result<()> {
        self.tx.execute(
            "DELETE FROM sync_pending_ops WHERE op_id = ?1",
            params![op_id],
        )?;
        Ok(())
    }

    pub fn get_shaper_memory_raw(&self, memory_id: &str) -> Result<Option<ShaperMemory>> {
        Ok(self
            .tx
            .query_row(
                &format!("SELECT {MEMORY_COLUMNS} FROM shaper_memories WHERE memory_id = ?1"),
                params![memory_id],
                map_memory_row,
            )
            .optional()?)
    }

    pub fn put_shaper_memory(&mut self, mem: &ShaperMemory) -> Result<()> {
        let field_hlcs_json = serde_json::to_string(&mem.field_hlcs)?;
        self.tx.execute(
            "INSERT INTO shaper_memories (
                memory_id, category, key_slug, content, enabled, hlc_ts,
                field_hlcs_json, created_at, updated_at, deleted_at, deleted_hlc
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(memory_id) DO UPDATE SET
                category = excluded.category,
                key_slug = excluded.key_slug,
                content = excluded.content,
                enabled = excluded.enabled,
                hlc_ts = excluded.hlc_ts,
                field_hlcs_json = excluded.field_hlcs_json,
                created_at = excluded.created_at,
                updated_at = excluded.updated_at,
                deleted_at = excluded.deleted_at,
                deleted_hlc = excluded.deleted_hlc",
            params![
                mem.memory_id,
                mem.category.as_str(),
                mem.key_slug,
                mem.content,
                i64::from(mem.enabled),
                mem.hlc_ts,
                field_hlcs_json,
                mem.created_at,
                mem.updated_at,
                mem.deleted_at,
                mem.deleted_hlc,
            ],
        )?;
        Ok(())
    }
}

fn load_memory_raw(conn: &Connection, memory_id: &str) -> Result<Option<ShaperMemory>> {
    Ok(conn
        .query_row(
            &format!("SELECT {MEMORY_COLUMNS} FROM shaper_memories WHERE memory_id = ?1"),
            params![memory_id],
            map_memory_row,
        )
        .optional()?)
}

impl HolmStorage {
    /// Run `f` inside a single atomic SQLite transaction with Shaper Memory sync access.
    pub fn memory_sync_transaction<T, E, F>(&self, f: F) -> std::result::Result<T, E>
    where
        E: From<StorageError>,
        F: FnOnce(&mut MemorySyncTx<'_>) -> std::result::Result<T, E>,
    {
        let mut inner = self.lock_inner().map_err(E::from)?;
        let StorageInner { conn, clock, .. } = &mut *inner;
        let tx = conn
            .transaction()
            .map_err(|e| E::from(StorageError::from(e)))?;
        let mut mtx = MemorySyncTx { tx, clock };
        let out = f(&mut mtx)?;
        mtx.tx
            .commit()
            .map_err(|e| E::from(StorageError::from(e)))?;
        Ok(out)
    }

    /// Explicitly create, update, or revive a Shaper Memory entry with strict privacy validation.
    /// Writes `shaper_memories` and appends `op_kind::MEMORY_UPSERT` to `oplog` atomically.
    pub fn upsert_shaper_memory(
        &self,
        memory_id: Option<&str>,
        category: MemoryCategory,
        key_slug: &str,
        content: &str,
        enabled: bool,
        now_ms: i64,
    ) -> Result<ShaperMemory> {
        validate_memory_input(key_slug, content)?;
        let slug = key_slug.trim().to_string();
        let text = content.trim().to_string();

        let mut inner = self.lock_inner()?;
        let StorageInner { conn, clock, ulid } = &mut *inner;
        let tx = conn.transaction()?;

        let resolved_id = match memory_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => id.to_string(),
            None => ulid.next_for_ms(now_ms),
        };
        let existing = load_memory_raw(&tx, &resolved_id)?;
        let hlc_ts = clock.tick(now_ms);

        let (mem, is_create) = match existing {
            None => {
                let field_hlcs = BTreeMap::from([
                    ("category".to_string(), hlc_ts.clone()),
                    ("key_slug".to_string(), hlc_ts.clone()),
                    ("content".to_string(), hlc_ts.clone()),
                    ("enabled".to_string(), hlc_ts.clone()),
                ]);
                let mem = ShaperMemory {
                    memory_id: resolved_id.clone(),
                    category,
                    key_slug: slug,
                    content: text,
                    enabled,
                    hlc_ts: hlc_ts.clone(),
                    field_hlcs,
                    created_at: now_ms,
                    updated_at: now_ms,
                    deleted_at: None,
                    deleted_hlc: None,
                };
                (mem, true)
            }
            Some(mut local) => {
                let was_deleted = local.deleted_at.is_some();
                if was_deleted || local.category != category {
                    local.category = category;
                    local
                        .field_hlcs
                        .insert("category".to_string(), hlc_ts.clone());
                }
                if was_deleted || local.key_slug != slug {
                    local.key_slug = slug;
                    local
                        .field_hlcs
                        .insert("key_slug".to_string(), hlc_ts.clone());
                }
                if was_deleted || local.content != text {
                    local.content = text;
                    local
                        .field_hlcs
                        .insert("content".to_string(), hlc_ts.clone());
                }
                if was_deleted || local.enabled != enabled {
                    local.enabled = enabled;
                    local
                        .field_hlcs
                        .insert("enabled".to_string(), hlc_ts.clone());
                }
                if compare_hlc(&hlc_ts, &local.hlc_ts).is_gt() {
                    local.hlc_ts = hlc_ts.clone();
                }
                local.updated_at = local.updated_at.max(now_ms);
                // Explicit user upsert revives a previously soft-deleted memory entry.
                local.deleted_at = None;
                local.deleted_hlc = None;
                (local, false)
            }
        };

        let field_hlcs_json = serde_json::to_string(&mem.field_hlcs)?;
        tx.execute(
            "INSERT INTO shaper_memories (
                memory_id, category, key_slug, content, enabled, hlc_ts,
                field_hlcs_json, created_at, updated_at, deleted_at, deleted_hlc
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, NULL)
             ON CONFLICT(memory_id) DO UPDATE SET
                category = excluded.category,
                key_slug = excluded.key_slug,
                content = excluded.content,
                enabled = excluded.enabled,
                hlc_ts = excluded.hlc_ts,
                field_hlcs_json = excluded.field_hlcs_json,
                created_at = excluded.created_at,
                updated_at = excluded.updated_at,
                deleted_at = NULL,
                deleted_hlc = NULL",
            params![
                mem.memory_id,
                mem.category.as_str(),
                mem.key_slug,
                mem.content,
                i64::from(mem.enabled),
                mem.hlc_ts,
                field_hlcs_json,
                mem.created_at,
                mem.updated_at,
            ],
        )?;

        let op_id = ulid.next_for_ms(now_ms);
        let payload = json!({
            "memory_id": mem.memory_id,
            "category": mem.category.as_str(),
            "key_slug": mem.key_slug,
            "content": mem.content,
            "enabled": mem.enabled,
            "field_hlcs": mem.field_hlcs,
            "hlc_ts": hlc_ts,
            "created_at": mem.created_at,
            "updated_at": mem.updated_at,
            "is_create": is_create,
        });
        tx.execute(
            "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                op_id,
                GLOBAL_PREFS_ISLAND_ID,
                hlc_ts,
                op_kind::MEMORY_UPSERT,
                serde_json::to_string(&payload)?,
            ],
        )?;

        tx.commit()?;
        Ok(mem)
    }

    /// Soft-delete a Shaper Memory entry and append `op_kind::MEMORY_DELETE` to `oplog` atomically.
    pub fn delete_shaper_memory(&self, memory_id: &str, now_ms: i64) -> Result<()> {
        let mut inner = self.lock_inner()?;
        let StorageInner { conn, clock, ulid } = &mut *inner;
        let tx = conn.transaction()?;

        let Some(existing) = load_memory_raw(&tx, memory_id)? else {
            return Err(StorageError::InvalidArgument(format!(
                "shaper memory not found: {memory_id}"
            )));
        };

        let hlc_ts = clock.tick(now_ms);
        let new_updated = existing.updated_at.max(now_ms);
        let new_hlc = if compare_hlc(&hlc_ts, &existing.hlc_ts).is_gt() {
            hlc_ts.clone()
        } else {
            existing.hlc_ts
        };
        tx.execute(
            "UPDATE shaper_memories
             SET deleted_at = ?1, deleted_hlc = ?2, hlc_ts = ?3, updated_at = ?4
             WHERE memory_id = ?5",
            params![now_ms, hlc_ts, new_hlc, new_updated, memory_id],
        )?;

        let op_id = ulid.next_for_ms(now_ms);
        let payload = json!({
            "memory_id": memory_id,
            "deleted_at": now_ms,
            "hlc_ts": hlc_ts,
        });
        tx.execute(
            "INSERT INTO oplog (op_id, island_id, hlc_ts, op_kind, payload_json, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                op_id,
                GLOBAL_PREFS_ISLAND_ID,
                hlc_ts,
                op_kind::MEMORY_DELETE,
                serde_json::to_string(&payload)?,
            ],
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Fetch a single active (non-deleted) Shaper Memory entry.
    pub fn get_shaper_memory(&self, memory_id: &str) -> Result<Option<ShaperMemory>> {
        let inner = self.lock_inner()?;
        Ok(inner
            .conn
            .query_row(
                &format!(
                    "SELECT {MEMORY_COLUMNS} FROM shaper_memories
                     WHERE memory_id = ?1 AND deleted_at IS NULL"
                ),
                params![memory_id],
                map_memory_row,
            )
            .optional()?)
    }

    /// Fetch a single Shaper Memory entry including soft-deleted tombstones.
    pub fn get_shaper_memory_raw(&self, memory_id: &str) -> Result<Option<ShaperMemory>> {
        let inner = self.lock_inner()?;
        load_memory_raw(&inner.conn, memory_id)
    }

    /// List active (non-deleted) Shaper Memory entries ordered deterministically by
    /// `updated_at DESC, memory_id ASC`.
    pub fn list_shaper_memories(&self, include_disabled: bool) -> Result<Vec<ShaperMemory>> {
        let inner = self.lock_inner()?;
        let sql = if include_disabled {
            format!(
                "SELECT {MEMORY_COLUMNS} FROM shaper_memories
                 WHERE deleted_at IS NULL
                 ORDER BY updated_at DESC, memory_id ASC"
            )
        } else {
            format!(
                "SELECT {MEMORY_COLUMNS} FROM shaper_memories
                 WHERE deleted_at IS NULL AND enabled = 1
                 ORDER BY updated_at DESC, memory_id ASC"
            )
        };
        let mut stmt = inner.conn.prepare(&sql)?;
        let rows = stmt
            .query_map([], map_memory_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// List all Shaper Memory rows including soft-deleted tombstones.
    pub fn list_shaper_memories_raw(&self) -> Result<Vec<ShaperMemory>> {
        let inner = self.lock_inner()?;
        let mut stmt = inner.conn.prepare(&format!(
            "SELECT {MEMORY_COLUMNS} FROM shaper_memories
             ORDER BY updated_at DESC, memory_id ASC"
        ))?;
        let rows = stmt
            .query_map([], map_memory_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    // ---------------------------------------------------------------- sync_meta & v2 rescan

    /// Read a key from `sync_meta`.
    pub fn get_sync_meta(&self, key: &str) -> Result<Option<String>> {
        let inner = self.lock_inner()?;
        Ok(inner
            .conn
            .query_row(
                "SELECT value FROM sync_meta WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Write a key/value entry into `sync_meta`.
    pub fn set_sync_meta(&self, key: &str, value: &str) -> Result<()> {
        let inner = self.lock_inner()?;
        inner.conn.execute(
            "INSERT INTO sync_meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// List all blob names currently marked `corrupt_quarantined` in `sync_downloaded_blobs`.
    pub fn list_quarantined_blob_names(&self) -> Result<Vec<String>> {
        let inner = self.lock_inner()?;
        let mut stmt = inner.conn.prepare(
            "SELECT blob_name FROM sync_downloaded_blobs
             WHERE status = ?1 ORDER BY blob_name ASC",
        )?;
        let rows = stmt
            .query_map(params![blob_status::CORRUPT_QUARANTINED], |row| row.get(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// One-time v0.2.0 upgrade helper (Design v2 §3.2 B.3 / P0-2):
    /// When `sync_meta[memory_sync_v2_rescan_done] != "1"`, removes every `corrupt_quarantined`
    /// row from `sync_downloaded_blobs` so those blobs are re-fetched and retried with v2 support,
    /// marks `memory_sync_v2_rescan_done = "1"`, and returns the released blob names.
    /// Subsequent invocations are no-ops returning an empty `Vec`.
    pub fn rescan_quarantined_blobs_for_v2_once(&self) -> Result<Vec<String>> {
        let mut inner = self.lock_inner()?;
        let tx = inner.conn.transaction()?;
        let already_done: Option<String> = tx
            .query_row(
                "SELECT value FROM sync_meta WHERE key = ?1",
                params![META_MEMORY_SYNC_V2_RESCAN_DONE],
                |row| row.get(0),
            )
            .optional()?;
        if already_done.as_deref() == Some("1") {
            return Ok(Vec::new());
        }

        let names: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT blob_name FROM sync_downloaded_blobs
                 WHERE status = ?1 ORDER BY blob_name ASC",
            )?;
            let mapped = stmt
                .query_map(params![blob_status::CORRUPT_QUARANTINED], |row| row.get(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            mapped
        };

        tx.execute(
            "DELETE FROM sync_downloaded_blobs WHERE status = ?1",
            params![blob_status::CORRUPT_QUARANTINED],
        )?;
        tx.execute(
            "INSERT INTO sync_meta (key, value) VALUES (?1, '1')
             ON CONFLICT(key) DO UPDATE SET value = '1'",
            params![META_MEMORY_SYNC_V2_RESCAN_DONE],
        )?;
        tx.commit()?;
        Ok(names)
    }
}
