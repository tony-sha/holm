//! Local-only v7 tables for HolmAgentCore: persistent conversation sessions, messages,
//! local todos, and one-shot reminders.
//!
//! INVARIANT: None of these tables ever write to `oplog` or participate in E2EE sync blobs.
//! All read methods guard against missing tables via `table_has_column` so `open_read_only`
//! on legacy v1–v6 databases returns empty results cleanly instead of SQL errors.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::attachments_v5::extract_hex64_attachment_ids;
use crate::error::{Result, StorageError};
use crate::{table_has_column, HolmStorage};

/// Rolling retention limit for stored sessions per scope (`island_id` or global `NULL`).
pub const MAX_AGENT_SESSIONS_PER_SCOPE: i64 = 20;

/// Maximum serialized byte size allowed in `agent_messages.ui_meta_json` (prevents embedded bytes/base64).
pub const MAX_AGENT_UI_META_BYTES: usize = 65_536;

/// Schema v7 additions (strictly local-only, zero sync participation).
pub const SCHEMA_V7_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS agent_sessions (
    session_id          TEXT PRIMARY KEY,
    island_id           TEXT,
    title               TEXT NOT NULL DEFAULT '',
    compact_summary     TEXT,
    is_active           INTEGER NOT NULL DEFAULT 1,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_agent_sessions_island_active
    ON agent_sessions (island_id, is_active, updated_at DESC);

CREATE TABLE IF NOT EXISTS agent_messages (
    message_id          TEXT PRIMARY KEY,
    session_id          TEXT NOT NULL REFERENCES agent_sessions(session_id) ON DELETE CASCADE,
    seq                 INTEGER NOT NULL,
    role                TEXT NOT NULL,
    content_text        TEXT NOT NULL DEFAULT '',
    tool_calls_json     TEXT,
    tool_call_id        TEXT,
    tool_name           TEXT,
    ui_meta_json        TEXT,
    is_compacted        INTEGER NOT NULL DEFAULT 0,
    created_at          INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_agent_messages_session_seq
    ON agent_messages (session_id, seq ASC);

CREATE TABLE IF NOT EXISTS agent_todos (
    todo_id             TEXT PRIMARY KEY,
    title               TEXT NOT NULL,
    note                TEXT,
    island_id           TEXT,
    due_at_ms           INTEGER,
    status              TEXT NOT NULL DEFAULT 'open',
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL,
    completed_at        INTEGER
);
CREATE INDEX IF NOT EXISTS idx_agent_todos_status_due
    ON agent_todos (status, due_at_ms ASC, updated_at DESC);

CREATE TABLE IF NOT EXISTS agent_one_shot_reminders (
    reminder_id         TEXT PRIMARY KEY,
    title               TEXT NOT NULL,
    island_id           TEXT,
    trigger_at_ms       INTEGER NOT NULL,
    status              TEXT NOT NULL DEFAULT 'scheduled',
    created_at          INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_agent_reminders_trigger
    ON agent_one_shot_reminders (status, trigger_at_ms ASC);
"#;

/// Row in `agent_sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSessionRow {
    pub session_id: String,
    pub island_id: Option<String>,
    pub title: String,
    pub compact_summary: Option<String>,
    pub is_active: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Row in `agent_messages`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMessageRow {
    pub message_id: String,
    pub session_id: String,
    pub seq: i64,
    pub role: String,
    pub content_text: String,
    pub tool_calls_json: Option<String>,
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub ui_meta_json: Option<String>,
    pub is_compacted: bool,
    pub created_at: i64,
}

/// Input parameters for appending a message to `agent_messages`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgentMessage<'a> {
    pub session_id: &'a str,
    pub role: &'a str,
    pub content_text: &'a str,
    pub tool_calls_json: Option<&'a str>,
    pub tool_call_id: Option<&'a str>,
    pub tool_name: Option<&'a str>,
    pub ui_meta_json: Option<&'a str>,
    pub created_at: i64,
}

/// Row in `agent_todos`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTodoRow {
    pub todo_id: String,
    pub title: String,
    pub note: Option<String>,
    pub island_id: Option<String>,
    pub due_at_ms: Option<i64>,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
}

/// Row in `agent_one_shot_reminders`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentOneShotReminderRow {
    pub reminder_id: String,
    pub title: String,
    pub island_id: Option<String>,
    pub trigger_at_ms: i64,
    pub status: String,
    pub created_at: i64,
}

fn validate_ui_meta_json(ui_meta_json: Option<&str>) -> Result<()> {
    let Some(raw) = ui_meta_json else {
        return Ok(());
    };
    if raw.len() > MAX_AGENT_UI_META_BYTES {
        return Err(StorageError::InvalidArgument(format!(
            "ui_meta_json exceeds {MAX_AGENT_UI_META_BYTES} bytes"
        )));
    }
    let lower = raw.to_ascii_lowercase();
    if lower.contains("data:image/") || lower.contains(";base64,") {
        return Err(StorageError::InvalidArgument(
            "ui_meta_json must not store raw image bytes or base64 data URIs".to_string(),
        ));
    }
    Ok(())
}

/// Collects all 64-hex attachment IDs referenced inside active `agent_messages.ui_meta_json`
/// (optionally excluding sessions owned by `exclude_island_id`). Safe on legacy v1–v6 schemas.
pub(crate) fn collect_active_agent_message_attachment_ids_conn(
    conn: &Connection,
    exclude_island_id: Option<&str>,
) -> Result<HashSet<String>> {
    let mut ids = HashSet::new();
    if !table_has_column(conn, "agent_messages", "ui_meta_json")?
        || !table_has_column(conn, "agent_sessions", "island_id")?
    {
        return Ok(ids);
    }
    let mut stmt = conn.prepare(
        "SELECT m.ui_meta_json
         FROM agent_messages m
         JOIN agent_sessions s ON s.session_id = m.session_id
         WHERE m.ui_meta_json IS NOT NULL
           AND (?1 IS NULL OR s.island_id IS NULL OR s.island_id != ?1)",
    )?;
    let rows = stmt.query_map(params![exclude_island_id], |row| row.get::<_, String>(0))?;
    for row in rows {
        let meta = row?;
        extract_hex64_attachment_ids(&meta, &mut ids);
    }
    Ok(ids)
}

/// Cascades local v7 rows when an island is deleted inside a transaction.
/// Safe on databases migrated to v7; never writes to `oplog`.
pub(crate) fn cascade_delete_island_agent_rows_conn(
    conn: &Connection,
    island_id: &str,
) -> Result<()> {
    if table_has_column(conn, "agent_sessions", "island_id")? {
        conn.execute(
            "DELETE FROM agent_sessions WHERE island_id = ?1",
            params![island_id],
        )?;
    }
    if table_has_column(conn, "agent_todos", "island_id")? {
        conn.execute(
            "UPDATE agent_todos SET island_id = NULL WHERE island_id = ?1",
            params![island_id],
        )?;
    }
    if table_has_column(conn, "agent_one_shot_reminders", "island_id")? {
        conn.execute(
            "UPDATE agent_one_shot_reminders SET island_id = NULL WHERE island_id = ?1",
            params![island_id],
        )?;
    }
    Ok(())
}

fn map_session_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentSessionRow> {
    Ok(AgentSessionRow {
        session_id: r.get(0)?,
        island_id: r.get(1)?,
        title: r.get(2)?,
        compact_summary: r.get(3)?,
        is_active: r.get::<_, i64>(4)? != 0,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
    })
}

fn map_message_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentMessageRow> {
    Ok(AgentMessageRow {
        message_id: r.get(0)?,
        session_id: r.get(1)?,
        seq: r.get(2)?,
        role: r.get(3)?,
        content_text: r.get(4)?,
        tool_calls_json: r.get(5)?,
        tool_call_id: r.get(6)?,
        tool_name: r.get(7)?,
        ui_meta_json: r.get(8)?,
        is_compacted: r.get::<_, i64>(9)? != 0,
        created_at: r.get(10)?,
    })
}

fn map_todo_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentTodoRow> {
    Ok(AgentTodoRow {
        todo_id: r.get(0)?,
        title: r.get(1)?,
        note: r.get(2)?,
        island_id: r.get(3)?,
        due_at_ms: r.get(4)?,
        status: r.get(5)?,
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
        completed_at: r.get(8)?,
    })
}

fn map_reminder_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentOneShotReminderRow> {
    Ok(AgentOneShotReminderRow {
        reminder_id: r.get(0)?,
        title: r.get(1)?,
        island_id: r.get(2)?,
        trigger_at_ms: r.get(3)?,
        status: r.get(4)?,
        created_at: r.get(5)?,
    })
}

impl HolmStorage {
    /// Creates a new active agent session for `island_id` (or global `None`), deactivating prior
    /// active sessions for the same scope and enforcing rolling retention (`MAX_AGENT_SESSIONS_PER_SCOPE`).
    /// Never writes to `oplog`.
    pub fn create_agent_session(
        &self,
        island_id: Option<&str>,
        title: &str,
        now_ms: i64,
    ) -> Result<AgentSessionRow> {
        let mut inner = self.lock_inner()?;
        let session_id = inner.ulid.next_for_ms(now_ms);
        let tx = inner.conn.transaction()?;
        if let Some(id) = island_id {
            tx.execute(
                "UPDATE agent_sessions SET is_active = 0, updated_at = ?1 WHERE island_id = ?2 AND is_active = 1",
                params![now_ms, id],
            )?;
        } else {
            tx.execute(
                "UPDATE agent_sessions SET is_active = 0, updated_at = ?1 WHERE island_id IS NULL AND is_active = 1",
                params![now_ms],
            )?;
        }
        tx.execute(
            "INSERT INTO agent_sessions (session_id, island_id, title, compact_summary, is_active, created_at, updated_at)
             VALUES (?1, ?2, ?3, NULL, 1, ?4, ?4)",
            params![session_id, island_id, title, now_ms],
        )?;
        // Rolling retention per scope.
        if let Some(id) = island_id {
            tx.execute(
                "DELETE FROM agent_sessions
                 WHERE session_id IN (
                    SELECT session_id FROM agent_sessions
                    WHERE island_id = ?1
                    ORDER BY updated_at DESC, session_id DESC
                    LIMIT -1 OFFSET ?2
                 )",
                params![id, MAX_AGENT_SESSIONS_PER_SCOPE],
            )?;
        } else {
            tx.execute(
                "DELETE FROM agent_sessions
                 WHERE session_id IN (
                    SELECT session_id FROM agent_sessions
                    WHERE island_id IS NULL
                    ORDER BY updated_at DESC, session_id DESC
                    LIMIT -1 OFFSET ?1
                 )",
                params![MAX_AGENT_SESSIONS_PER_SCOPE],
            )?;
        }
        tx.commit()?;
        Ok(AgentSessionRow {
            session_id,
            island_id: island_id.map(str::to_string),
            title: title.to_string(),
            compact_summary: None,
            is_active: true,
            created_at: now_ms,
            updated_at: now_ms,
        })
    }

    /// Reads the active session for `island_id` (or global `None`). Safe on legacy read-only DBs.
    pub fn get_active_agent_session(
        &self,
        island_id: Option<&str>,
    ) -> Result<Option<AgentSessionRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_sessions", "session_id")? {
            return Ok(None);
        }
        let row = if let Some(id) = island_id {
            inner
                .conn
                .query_row(
                    "SELECT session_id, island_id, title, compact_summary, is_active, created_at, updated_at
                     FROM agent_sessions
                     WHERE island_id = ?1 AND is_active = 1
                     ORDER BY updated_at DESC, session_id DESC
                     LIMIT 1",
                    params![id],
                    map_session_row,
                )
                .optional()?
        } else {
            inner
                .conn
                .query_row(
                    "SELECT session_id, island_id, title, compact_summary, is_active, created_at, updated_at
                     FROM agent_sessions
                     WHERE island_id IS NULL AND is_active = 1
                     ORDER BY updated_at DESC, session_id DESC
                     LIMIT 1",
                    [],
                    map_session_row,
                )
                .optional()?
        };
        Ok(row)
    }

    /// Reads a single session by `session_id`. Safe on legacy read-only DBs.
    pub fn get_agent_session(&self, session_id: &str) -> Result<Option<AgentSessionRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_sessions", "session_id")? {
            return Ok(None);
        }
        Ok(inner
            .conn
            .query_row(
                "SELECT session_id, island_id, title, compact_summary, is_active, created_at, updated_at
                 FROM agent_sessions
                 WHERE session_id = ?1",
                params![session_id],
                map_session_row,
            )
            .optional()?)
    }

    /// Lists sessions for `island_id` (or global `None`) ordered newest first.
    /// Safe on legacy read-only DBs.
    pub fn list_agent_sessions(
        &self,
        island_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<AgentSessionRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_sessions", "session_id")? {
            return Ok(Vec::new());
        }
        let capped = i64::from(limit.clamp(1, 100));
        let mut out = Vec::new();
        if let Some(id) = island_id {
            let mut stmt = inner.conn.prepare(
                "SELECT session_id, island_id, title, compact_summary, is_active, created_at, updated_at
                 FROM agent_sessions
                 WHERE island_id = ?1
                 ORDER BY updated_at DESC, session_id DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![id, capped], map_session_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = inner.conn.prepare(
                "SELECT session_id, island_id, title, compact_summary, is_active, created_at, updated_at
                 FROM agent_sessions
                 WHERE island_id IS NULL
                 ORDER BY updated_at DESC, session_id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![capped], map_session_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// Updates session title/summary and bumps `updated_at`. Never writes to `oplog`.
    pub fn update_agent_session_meta(
        &self,
        session_id: &str,
        title: Option<&str>,
        compact_summary: Option<&str>,
        now_ms: i64,
    ) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "UPDATE agent_sessions
             SET title = COALESCE(?1, title),
                 compact_summary = COALESCE(?2, compact_summary),
                 updated_at = ?3
             WHERE session_id = ?4",
            params![title, compact_summary, now_ms, session_id],
        )?;
        Ok(affected > 0)
    }

    /// Deletes a session (FK `ON DELETE CASCADE` removes all its messages). Never writes to `oplog`.
    pub fn delete_agent_session(&self, session_id: &str) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "DELETE FROM agent_sessions WHERE session_id = ?1",
            params![session_id],
        )?;
        Ok(affected > 0)
    }

    /// Appends one message to an existing session with monotonically increasing `seq`.
    /// Rejects raw image bytes or base64 data URIs inside `ui_meta_json`. Never writes to `oplog`.
    pub fn append_agent_message(&self, msg: NewAgentMessage<'_>) -> Result<AgentMessageRow> {
        validate_ui_meta_json(msg.ui_meta_json)?;
        if !matches!(msg.role, "user" | "assistant" | "tool" | "system") {
            return Err(StorageError::InvalidArgument(format!(
                "invalid agent message role: {}",
                msg.role
            )));
        }
        let mut inner = self.lock_inner()?;
        let message_id = inner.ulid.next_for_ms(msg.created_at);
        let tx = inner.conn.transaction()?;
        let next_seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM agent_messages WHERE session_id = ?1",
            params![msg.session_id],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO agent_messages (
                message_id, session_id, seq, role, content_text,
                tool_calls_json, tool_call_id, tool_name, ui_meta_json, is_compacted, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10)",
            params![
                message_id,
                msg.session_id,
                next_seq,
                msg.role,
                msg.content_text,
                msg.tool_calls_json,
                msg.tool_call_id,
                msg.tool_name,
                msg.ui_meta_json,
                msg.created_at,
            ],
        )?;
        tx.execute(
            "UPDATE agent_sessions SET updated_at = ?1 WHERE session_id = ?2",
            params![msg.created_at, msg.session_id],
        )?;
        tx.commit()?;
        Ok(AgentMessageRow {
            message_id,
            session_id: msg.session_id.to_string(),
            seq: next_seq,
            role: msg.role.to_string(),
            content_text: msg.content_text.to_string(),
            tool_calls_json: msg.tool_calls_json.map(str::to_string),
            tool_call_id: msg.tool_call_id.map(str::to_string),
            tool_name: msg.tool_name.map(str::to_string),
            ui_meta_json: msg.ui_meta_json.map(str::to_string),
            is_compacted: false,
            created_at: msg.created_at,
        })
    }

    /// Lists all messages of `session_id` ordered by `seq ASC`. Safe on legacy read-only DBs.
    pub fn list_agent_messages(&self, session_id: &str) -> Result<Vec<AgentMessageRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_messages", "message_id")? {
            return Ok(Vec::new());
        }
        let mut stmt = inner.conn.prepare(
            "SELECT message_id, session_id, seq, role, content_text,
                    tool_calls_json, tool_call_id, tool_name, ui_meta_json, is_compacted, created_at
             FROM agent_messages
             WHERE session_id = ?1
             ORDER BY seq ASC",
        )?;
        let rows = stmt
            .query_map(params![session_id], map_message_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Marks messages up to `up_to_seq` as compacted and persists the rolling summary on the session.
    pub fn compact_agent_session_messages(
        &self,
        session_id: &str,
        up_to_seq: i64,
        compact_summary: &str,
        now_ms: i64,
    ) -> Result<usize> {
        let mut inner = self.lock_inner()?;
        let tx = inner.conn.transaction()?;
        let affected = tx.execute(
            "UPDATE agent_messages SET is_compacted = 1 WHERE session_id = ?1 AND seq <= ?2",
            params![session_id, up_to_seq],
        )?;
        tx.execute(
            "UPDATE agent_sessions SET compact_summary = ?1, updated_at = ?2 WHERE session_id = ?3",
            params![compact_summary, now_ms, session_id],
        )?;
        tx.commit()?;
        Ok(affected)
    }

    /// Creates a local-only todo item in `agent_todos`. Never writes to `oplog`.
    pub fn create_agent_todo(
        &self,
        title: &str,
        note: Option<&str>,
        island_id: Option<&str>,
        due_at_ms: Option<i64>,
        now_ms: i64,
    ) -> Result<AgentTodoRow> {
        let trimmed = title.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 120 {
            return Err(StorageError::InvalidArgument(
                "todo title must be 1..=120 characters".to_string(),
            ));
        }
        let mut inner = self.lock_inner()?;
        let todo_id = inner.ulid.next_for_ms(now_ms);
        inner.conn.execute(
            "INSERT INTO agent_todos (todo_id, title, note, island_id, due_at_ms, status, created_at, updated_at, completed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'open', ?6, ?6, NULL)",
            params![todo_id, trimmed, note, island_id, due_at_ms, now_ms],
        )?;
        Ok(AgentTodoRow {
            todo_id,
            title: trimmed.to_string(),
            note: note.map(str::to_string),
            island_id: island_id.map(str::to_string),
            due_at_ms,
            status: "open".to_string(),
            created_at: now_ms,
            updated_at: now_ms,
            completed_at: None,
        })
    }

    /// Fetches a single local todo by `todo_id`. Safe on legacy read-only DBs.
    pub fn get_agent_todo(&self, todo_id: &str) -> Result<Option<AgentTodoRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_todos", "todo_id")? {
            return Ok(None);
        }
        Ok(inner
            .conn
            .query_row(
                "SELECT todo_id, title, note, island_id, due_at_ms, status, created_at, updated_at, completed_at
                 FROM agent_todos WHERE todo_id = ?1",
                params![todo_id],
                map_todo_row,
            )
            .optional()?)
    }

    /// Lists local todos ordered by `due_at_ms ASC (NULLS LAST), updated_at DESC`.
    /// `status_filter` accepts `"open"`, `"done"`, or `"all"` (defaulting to `"open"` when `None`).
    /// Safe on legacy read-only DBs.
    pub fn list_agent_todos(
        &self,
        status_filter: Option<&str>,
        island_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<AgentTodoRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_todos", "todo_id")? {
            return Ok(Vec::new());
        }
        let status = status_filter.unwrap_or("open");
        let capped = i64::from(limit.clamp(1, 50));
        let mut stmt = inner.conn.prepare(
            "SELECT todo_id, title, note, island_id, due_at_ms, status, created_at, updated_at, completed_at
             FROM agent_todos
             WHERE ((?1 = 'all' AND status != 'deleted') OR status = ?1)
               AND (?2 IS NULL OR island_id = ?2)
             ORDER BY CASE WHEN due_at_ms IS NULL THEN 1 ELSE 0 END ASC,
                      due_at_ms ASC,
                      updated_at DESC
             LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![status, island_id, capped], map_todo_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Updates a local todo's status (`'open'`, `'done'`, or `'deleted'`). Never writes to `oplog`.
    pub fn update_agent_todo_status(
        &self,
        todo_id: &str,
        status: &str,
        now_ms: i64,
    ) -> Result<bool> {
        if !matches!(status, "open" | "done" | "deleted") {
            return Err(StorageError::InvalidArgument(format!(
                "invalid todo status: {status}"
            )));
        }
        let completed_at = if status == "done" { Some(now_ms) } else { None };
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "UPDATE agent_todos
             SET status = ?1, updated_at = ?2, completed_at = ?3
             WHERE todo_id = ?4",
            params![status, now_ms, completed_at, todo_id],
        )?;
        Ok(affected > 0)
    }

    /// Permanently deletes a local todo row. Never writes to `oplog`.
    pub fn delete_agent_todo(&self, todo_id: &str) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "DELETE FROM agent_todos WHERE todo_id = ?1",
            params![todo_id],
        )?;
        Ok(affected > 0)
    }

    /// Creates a local-only one-shot reminder in `agent_one_shot_reminders`. Never writes to `oplog`.
    pub fn create_agent_one_shot_reminder(
        &self,
        title: &str,
        island_id: Option<&str>,
        trigger_at_ms: i64,
        now_ms: i64,
    ) -> Result<AgentOneShotReminderRow> {
        let trimmed = title.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 120 {
            return Err(StorageError::InvalidArgument(
                "reminder title must be 1..=120 characters".to_string(),
            ));
        }
        let mut inner = self.lock_inner()?;
        let reminder_id = inner.ulid.next_for_ms(now_ms);
        inner.conn.execute(
            "INSERT INTO agent_one_shot_reminders (reminder_id, title, island_id, trigger_at_ms, status, created_at)
             VALUES (?1, ?2, ?3, ?4, 'scheduled', ?5)",
            params![reminder_id, trimmed, island_id, trigger_at_ms, now_ms],
        )?;
        Ok(AgentOneShotReminderRow {
            reminder_id,
            title: trimmed.to_string(),
            island_id: island_id.map(str::to_string),
            trigger_at_ms,
            status: "scheduled".to_string(),
            created_at: now_ms,
        })
    }

    /// Fetches a single one-shot reminder by `reminder_id`. Safe on legacy read-only DBs.
    pub fn get_agent_one_shot_reminder(
        &self,
        reminder_id: &str,
    ) -> Result<Option<AgentOneShotReminderRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_one_shot_reminders", "reminder_id")? {
            return Ok(None);
        }
        Ok(inner
            .conn
            .query_row(
                "SELECT reminder_id, title, island_id, trigger_at_ms, status, created_at
                 FROM agent_one_shot_reminders WHERE reminder_id = ?1",
                params![reminder_id],
                map_reminder_row,
            )
            .optional()?)
    }

    /// Lists local one-shot reminders ordered chronologically. Safe on legacy read-only DBs.
    pub fn list_agent_one_shot_reminders(
        &self,
        status_filter: Option<&str>,
        island_id: Option<&str>,
    ) -> Result<Vec<AgentOneShotReminderRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_one_shot_reminders", "reminder_id")? {
            return Ok(Vec::new());
        }
        let status = status_filter.unwrap_or("scheduled");
        let mut stmt = inner.conn.prepare(
            "SELECT reminder_id, title, island_id, trigger_at_ms, status, created_at
             FROM agent_one_shot_reminders
             WHERE (?1 = 'all' OR status = ?1)
               AND (?2 IS NULL OR island_id = ?2)
             ORDER BY trigger_at_ms ASC, reminder_id ASC",
        )?;
        let rows = stmt
            .query_map(params![status, island_id], map_reminder_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Updates a one-shot reminder's status (`'scheduled'`, `'fired'`, or `'cancelled'`).
    pub fn update_agent_one_shot_reminder_status(
        &self,
        reminder_id: &str,
        status: &str,
    ) -> Result<bool> {
        if !matches!(status, "scheduled" | "fired" | "cancelled") {
            return Err(StorageError::InvalidArgument(format!(
                "invalid reminder status: {status}"
            )));
        }
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "UPDATE agent_one_shot_reminders SET status = ?1 WHERE reminder_id = ?2",
            params![status, reminder_id],
        )?;
        Ok(affected > 0)
    }

    /// Permanently deletes a local one-shot reminder row. Never writes to `oplog`.
    pub fn delete_agent_one_shot_reminder(&self, reminder_id: &str) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "DELETE FROM agent_one_shot_reminders WHERE reminder_id = ?1",
            params![reminder_id],
        )?;
        Ok(affected > 0)
    }
}
