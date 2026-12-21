//! Local-only v6 tables: MCP per-island permissions, rolling MCP audit log, and local theme pack library.
//!
//! INVARIANT: None of these tables ever write to `oplog` or participate in E2EE sync blobs.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{Result, StorageError};
use crate::{table_has_column, HolmStorage};

/// Rolling row retention limit for `mcp_audit_log` (Design v2 P2-6).
pub const MAX_MCP_AUDIT_LOG_ROWS: i64 = 5_000;

/// Schema v6 additions (strictly local-only, zero sync participation).
pub const SCHEMA_V6_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS mcp_island_permissions (
    island_id         TEXT PRIMARY KEY,
    can_read          INTEGER NOT NULL DEFAULT 1,
    can_write_data    INTEGER NOT NULL DEFAULT 0,
    can_shape_island  INTEGER NOT NULL DEFAULT 0,
    updated_at        INTEGER NOT NULL,
    note              TEXT
);

CREATE TABLE IF NOT EXISTS mcp_audit_log (
    audit_id          TEXT PRIMARY KEY,
    ts_ms             INTEGER NOT NULL,
    client_name       TEXT NOT NULL,
    tool_name         TEXT NOT NULL,
    island_id         TEXT,
    target_id         TEXT,
    action_kind       TEXT NOT NULL,
    before_rev_id     TEXT,
    after_rev_id      TEXT,
    status            TEXT NOT NULL,
    summary           TEXT NOT NULL,
    error_code        TEXT
);

CREATE INDEX IF NOT EXISTS idx_mcp_audit_log_ts
    ON mcp_audit_log (ts_ms DESC);
CREATE INDEX IF NOT EXISTS idx_mcp_audit_log_island_ts
    ON mcp_audit_log (island_id, ts_ms DESC);

CREATE TABLE IF NOT EXISTS theme_packs (
    pack_id           TEXT PRIMARY KEY,
    name              TEXT NOT NULL,
    name_en           TEXT NOT NULL,
    author            TEXT NOT NULL,
    pack_json         TEXT NOT NULL,
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);
"#;

/// Row in `mcp_island_permissions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpIslandPermission {
    pub island_id: String,
    pub can_read: bool,
    pub can_write_data: bool,
    pub can_shape_island: bool,
    pub updated_at: i64,
    pub note: Option<String>,
}

impl McpIslandPermission {
    /// Returns the least-privilege default `(can_read = true, can_write_data = false, can_shape_island = false)`.
    #[must_use]
    pub fn default_for(island_id: impl Into<String>) -> Self {
        Self {
            island_id: island_id.into(),
            can_read: true,
            can_write_data: false,
            can_shape_island: false,
            updated_at: 0,
            note: None,
        }
    }
}

/// Row in `mcp_audit_log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpAuditLogEntry {
    pub audit_id: String,
    pub ts_ms: i64,
    pub client_name: String,
    pub tool_name: String,
    pub island_id: Option<String>,
    pub target_id: Option<String>,
    pub action_kind: String,
    pub before_rev_id: Option<String>,
    pub after_rev_id: Option<String>,
    pub status: String,
    pub summary: String,
    pub error_code: Option<String>,
}

/// Input payload for appending a row to `mcp_audit_log`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMcpAuditLogEntry<'a> {
    pub ts_ms: i64,
    pub client_name: &'a str,
    pub tool_name: &'a str,
    pub island_id: Option<&'a str>,
    pub target_id: Option<&'a str>,
    pub action_kind: &'a str,
    pub before_rev_id: Option<&'a str>,
    pub after_rev_id: Option<&'a str>,
    pub status: &'a str,
    pub summary: &'a str,
    pub error_code: Option<&'a str>,
}

/// Row in `theme_packs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredThemePack {
    pub pack_id: String,
    pub name: String,
    pub name_en: String,
    pub author: String,
    pub pack_json: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl HolmStorage {
    /// Reads the MCP permission row for `island_id`, or returns the least-privilege default
    /// `(can_read=true, can_write_data=false, can_shape_island=false)` when absent.
    /// Safe on legacy read-only databases lacking `mcp_island_permissions`.
    pub fn get_mcp_island_permission(&self, island_id: &str) -> Result<McpIslandPermission> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "mcp_island_permissions", "island_id")? {
            return Ok(McpIslandPermission::default_for(island_id));
        }
        let row = inner
            .conn
            .query_row(
                "SELECT island_id, can_read, can_write_data, can_shape_island, updated_at, note
                 FROM mcp_island_permissions
                 WHERE island_id = ?1",
                params![island_id],
                |r| {
                    Ok(McpIslandPermission {
                        island_id: r.get(0)?,
                        can_read: r.get::<_, i64>(1)? != 0,
                        can_write_data: r.get::<_, i64>(2)? != 0,
                        can_shape_island: r.get::<_, i64>(3)? != 0,
                        updated_at: r.get(4)?,
                        note: r.get(5)?,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or_else(|| McpIslandPermission::default_for(island_id)))
    }

    /// Lists all explicitly stored `mcp_island_permissions` rows ordered by `island_id ASC`.
    pub fn list_mcp_island_permissions(&self) -> Result<Vec<McpIslandPermission>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "mcp_island_permissions", "island_id")? {
            return Ok(Vec::new());
        }
        let mut stmt = inner.conn.prepare(
            "SELECT island_id, can_read, can_write_data, can_shape_island, updated_at, note
             FROM mcp_island_permissions
             ORDER BY island_id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(McpIslandPermission {
                    island_id: r.get(0)?,
                    can_read: r.get::<_, i64>(1)? != 0,
                    can_write_data: r.get::<_, i64>(2)? != 0,
                    can_shape_island: r.get::<_, i64>(3)? != 0,
                    updated_at: r.get(4)?,
                    note: r.get(5)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Upserts an island's local MCP permission flags. Never writes to `oplog`.
    pub fn set_mcp_island_permission(
        &self,
        island_id: &str,
        can_read: bool,
        can_write_data: bool,
        can_shape_island: bool,
        updated_at: i64,
        note: Option<&str>,
    ) -> Result<McpIslandPermission> {
        if island_id.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "island_id must not be empty".to_string(),
            ));
        }
        let inner = self.lock_inner()?;
        inner.conn.execute(
            "INSERT INTO mcp_island_permissions
                (island_id, can_read, can_write_data, can_shape_island, updated_at, note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(island_id) DO UPDATE SET
                can_read = excluded.can_read,
                can_write_data = excluded.can_write_data,
                can_shape_island = excluded.can_shape_island,
                updated_at = excluded.updated_at,
                note = excluded.note",
            params![
                island_id,
                i64::from(can_read),
                i64::from(can_write_data),
                i64::from(can_shape_island),
                updated_at,
                note,
            ],
        )?;
        Ok(McpIslandPermission {
            island_id: island_id.to_string(),
            can_read,
            can_write_data,
            can_shape_island,
            updated_at,
            note: note.map(str::to_string),
        })
    }

    /// Appends one row to `mcp_audit_log` and enforces the rolling retention cap
    /// (`MAX_MCP_AUDIT_LOG_ROWS = 5_000`). Never writes to `oplog`.
    pub fn append_mcp_audit_log(&self, entry: NewMcpAuditLogEntry<'_>) -> Result<McpAuditLogEntry> {
        let mut inner = self.lock_inner()?;
        let audit_id = inner.ulid.next_for_ms(entry.ts_ms);
        let tx = inner.conn.transaction()?;
        tx.execute(
            "INSERT INTO mcp_audit_log (
                audit_id, ts_ms, client_name, tool_name, island_id, target_id,
                action_kind, before_rev_id, after_rev_id, status, summary, error_code
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                audit_id,
                entry.ts_ms,
                entry.client_name,
                entry.tool_name,
                entry.island_id,
                entry.target_id,
                entry.action_kind,
                entry.before_rev_id,
                entry.after_rev_id,
                entry.status,
                entry.summary,
                entry.error_code,
            ],
        )?;

        // Enforce rolling retention cap inside the same transaction.
        tx.execute(
            "DELETE FROM mcp_audit_log
             WHERE audit_id IN (
                SELECT audit_id FROM mcp_audit_log
                ORDER BY ts_ms DESC, audit_id DESC
                LIMIT -1 OFFSET ?1
             )",
            params![MAX_MCP_AUDIT_LOG_ROWS],
        )?;
        tx.commit()?;

        Ok(McpAuditLogEntry {
            audit_id,
            ts_ms: entry.ts_ms,
            client_name: entry.client_name.to_string(),
            tool_name: entry.tool_name.to_string(),
            island_id: entry.island_id.map(str::to_string),
            target_id: entry.target_id.map(str::to_string),
            action_kind: entry.action_kind.to_string(),
            before_rev_id: entry.before_rev_id.map(str::to_string),
            after_rev_id: entry.after_rev_id.map(str::to_string),
            status: entry.status.to_string(),
            summary: entry.summary.to_string(),
            error_code: entry.error_code.map(str::to_string),
        })
    }

    /// Lists recent `mcp_audit_log` rows ordered by `ts_ms DESC, audit_id DESC`.
    pub fn list_mcp_audit_logs(
        &self,
        island_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<McpAuditLogEntry>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "mcp_audit_log", "audit_id")? {
            return Ok(Vec::new());
        }
        let capped_limit = i64::from(limit.clamp(1, MAX_MCP_AUDIT_LOG_ROWS as u32));
        let mut out = Vec::new();
        let map_row = |r: &rusqlite::Row<'_>| {
            Ok(McpAuditLogEntry {
                audit_id: r.get(0)?,
                ts_ms: r.get(1)?,
                client_name: r.get(2)?,
                tool_name: r.get(3)?,
                island_id: r.get(4)?,
                target_id: r.get(5)?,
                action_kind: r.get(6)?,
                before_rev_id: r.get(7)?,
                after_rev_id: r.get(8)?,
                status: r.get(9)?,
                summary: r.get(10)?,
                error_code: r.get(11)?,
            })
        };
        if let Some(id) = island_id {
            let mut stmt = inner.conn.prepare(
                "SELECT audit_id, ts_ms, client_name, tool_name, island_id, target_id,
                        action_kind, before_rev_id, after_rev_id, status, summary, error_code
                 FROM mcp_audit_log
                 WHERE island_id = ?1
                 ORDER BY ts_ms DESC, audit_id DESC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![id, capped_limit], map_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = inner.conn.prepare(
                "SELECT audit_id, ts_ms, client_name, tool_name, island_id, target_id,
                        action_kind, before_rev_id, after_rev_id, status, summary, error_code
                 FROM mcp_audit_log
                 ORDER BY ts_ms DESC, audit_id DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![capped_limit], map_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// Marks an existing audit log row's status (e.g. `'rolled_back'`). Never writes to `oplog`.
    pub fn update_mcp_audit_log_status(&self, audit_id: &str, status: &str) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "UPDATE mcp_audit_log SET status = ?1 WHERE audit_id = ?2",
            params![status, audit_id],
        )?;
        Ok(affected > 0)
    }

    /// Inserts or updates a local theme pack in `theme_packs`. Never writes to `oplog`.
    pub fn upsert_theme_pack(
        &self,
        pack_id: &str,
        name: &str,
        name_en: &str,
        author: &str,
        pack_json: &str,
        now_ms: i64,
    ) -> Result<StoredThemePack> {
        if pack_id.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "pack_id must not be empty".to_string(),
            ));
        }
        let inner = self.lock_inner()?;
        inner.conn.execute(
            "INSERT INTO theme_packs (pack_id, name, name_en, author, pack_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
             ON CONFLICT(pack_id) DO UPDATE SET
                name = excluded.name,
                name_en = excluded.name_en,
                author = excluded.author,
                pack_json = excluded.pack_json,
                updated_at = excluded.updated_at",
            params![pack_id, name, name_en, author, pack_json, now_ms],
        )?;
        let stored = inner.conn.query_row(
            "SELECT pack_id, name, name_en, author, pack_json, created_at, updated_at
             FROM theme_packs WHERE pack_id = ?1",
            params![pack_id],
            |r| {
                Ok(StoredThemePack {
                    pack_id: r.get(0)?,
                    name: r.get(1)?,
                    name_en: r.get(2)?,
                    author: r.get(3)?,
                    pack_json: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            },
        )?;
        Ok(stored)
    }

    /// Lists all locally stored theme packs ordered by `updated_at DESC, pack_id ASC`.
    pub fn list_theme_packs(&self) -> Result<Vec<StoredThemePack>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "theme_packs", "pack_id")? {
            return Ok(Vec::new());
        }
        let mut stmt = inner.conn.prepare(
            "SELECT pack_id, name, name_en, author, pack_json, created_at, updated_at
             FROM theme_packs
             ORDER BY updated_at DESC, pack_id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(StoredThemePack {
                    pack_id: r.get(0)?,
                    name: r.get(1)?,
                    name_en: r.get(2)?,
                    author: r.get(3)?,
                    pack_json: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Gets a single locally stored theme pack by `pack_id`.
    pub fn get_theme_pack(&self, pack_id: &str) -> Result<Option<StoredThemePack>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "theme_packs", "pack_id")? {
            return Ok(None);
        }
        Ok(inner
            .conn
            .query_row(
                "SELECT pack_id, name, name_en, author, pack_json, created_at, updated_at
                 FROM theme_packs WHERE pack_id = ?1",
                params![pack_id],
                |r| {
                    Ok(StoredThemePack {
                        pack_id: r.get(0)?,
                        name: r.get(1)?,
                        name_en: r.get(2)?,
                        author: r.get(3)?,
                        pack_json: r.get(4)?,
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                    })
                },
            )
            .optional()?)
    }

    /// Deletes a locally stored theme pack by `pack_id`. Never writes to `oplog`.
    pub fn delete_theme_pack(&self, pack_id: &str) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "DELETE FROM theme_packs WHERE pack_id = ?1",
            params![pack_id],
        )?;
        Ok(affected > 0)
    }
}
