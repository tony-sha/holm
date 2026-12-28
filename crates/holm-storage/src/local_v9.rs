//! Local-only v9 table for Holm v1.1.0 bidirectional MCP native decision panels
//! (`mcp_panel_requests`) plus a read-only content-change watermark excluding local panel/audit
//! tables.
//!
//! INVARIANT: `mcp_panel_requests` NEVER writes to `oplog` or participates in E2EE sync blobs.
//! All write methods use explicit `TransactionBehavior::Immediate` (`BEGIN IMMEDIATE`) so
//! `holm-cli` and `Holm.app` serialize cleanly under WAL + `busy_timeout = 5000`.
//! All read methods guard against missing tables via `table_has_column` so `open_read_only`
//! on legacy v1–v8 databases returns empty/None cleanly instead of SQL errors.

use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::error::{Result, StorageError};
use crate::{table_has_column, HolmStorage};

/// Hard cap on `mcp_panel_requests.payload_json` byte size (128 KiB).
pub const MAX_MCP_PANEL_PAYLOAD_BYTES: usize = 131_072;

/// Hard cap on `mcp_panel_requests.response_json` byte size (64 KiB).
pub const MAX_MCP_PANEL_RESPONSE_BYTES: usize = 65_536;

/// Hard cap on concurrent `'pending'` rows in `mcp_panel_requests`.
pub const MAX_PENDING_MCP_PANEL_REQUESTS: i64 = 16;

/// Rolling retention cap for resolved (non-`'pending'`) rows in `mcp_panel_requests`.
pub const MAX_RESOLVED_MCP_PANEL_REQUESTS: i64 = 500;

/// Prefix included in `StorageError::InvalidArgument` when pending queue is at capacity.
pub const MCP_PANEL_QUEUE_FULL_PREFIX: &str = "MCP_PANEL_QUEUE_FULL:";

/// Schema v9 additions (strictly local-only, zero sync participation).
pub const SCHEMA_V9_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS mcp_panel_requests (
    request_id     TEXT PRIMARY KEY,
    client_name    TEXT NOT NULL,
    panel_kind     TEXT NOT NULL
                   CHECK (panel_kind IN ('approval', 'decision', 'form', 'a2ui_panel')),
    title          TEXT NOT NULL,
    summary        TEXT NOT NULL DEFAULT '',
    island_id      TEXT,
    payload_json   TEXT NOT NULL,
    status         TEXT NOT NULL DEFAULT 'pending'
                   CHECK (status IN ('pending', 'submitted', 'cancelled', 'timed_out', 'superseded')),
    response_json  TEXT,
    created_at_ms  INTEGER NOT NULL,
    expires_at_ms  INTEGER NOT NULL,
    resolved_at_ms INTEGER
);
CREATE INDEX IF NOT EXISTS idx_mcp_panel_requests_status_created
    ON mcp_panel_requests(status, created_at_ms ASC);
"#;

/// Row in `mcp_panel_requests`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpPanelRequestRow {
    pub request_id: String,
    pub client_name: String,
    pub panel_kind: String,
    pub title: String,
    pub summary: String,
    pub island_id: Option<String>,
    pub payload_json: String,
    pub status: String,
    pub response_json: Option<String>,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub resolved_at_ms: Option<i64>,
}

/// Input parameters for inserting a pending row into `mcp_panel_requests`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMcpPanelRequest<'a> {
    pub request_id: Option<&'a str>,
    pub client_name: &'a str,
    pub panel_kind: &'a str,
    pub title: &'a str,
    pub summary: &'a str,
    pub island_id: Option<&'a str>,
    pub payload_json: &'a str,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

fn is_valid_panel_kind(kind: &str) -> bool {
    matches!(kind, "approval" | "decision" | "form" | "a2ui_panel")
}

fn is_valid_terminal_status(status: &str) -> bool {
    matches!(
        status,
        "submitted" | "cancelled" | "timed_out" | "superseded"
    )
}

fn map_panel_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<McpPanelRequestRow> {
    Ok(McpPanelRequestRow {
        request_id: row.get(0)?,
        client_name: row.get(1)?,
        panel_kind: row.get(2)?,
        title: row.get(3)?,
        summary: row.get(4)?,
        island_id: row.get(5)?,
        payload_json: row.get(6)?,
        status: row.get(7)?,
        response_json: row.get(8)?,
        created_at_ms: row.get(9)?,
        expires_at_ms: row.get(10)?,
        resolved_at_ms: row.get(11)?,
    })
}

fn prune_resolved_panel_requests(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    tx.execute(
        "DELETE FROM mcp_panel_requests
          WHERE request_id IN (
              SELECT request_id FROM mcp_panel_requests
               WHERE status != 'pending'
               ORDER BY COALESCE(resolved_at_ms, created_at_ms) DESC, request_id DESC
               LIMIT -1 OFFSET ?1
          )",
        params![MAX_RESOLVED_MCP_PANEL_REQUESTS],
    )?;
    Ok(())
}

impl HolmStorage {
    /// Atomically expires stale pending panel requests, enforces queue & payload bounds, inserts
    /// a new `'pending'` row, and prunes resolved rows beyond `MAX_RESOLVED_MCP_PANEL_REQUESTS`
    /// inside a single `BEGIN IMMEDIATE` transaction. Never writes to `oplog`.
    pub fn insert_mcp_panel_request(
        &self,
        req: NewMcpPanelRequest<'_>,
    ) -> Result<McpPanelRequestRow> {
        if !is_valid_panel_kind(req.panel_kind) {
            return Err(StorageError::InvalidArgument(format!(
                "invalid panel_kind '{}'",
                req.panel_kind
            )));
        }
        if req.title.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "panel title must not be empty".to_string(),
            ));
        }
        if req.payload_json.len() > MAX_MCP_PANEL_PAYLOAD_BYTES {
            return Err(StorageError::InvalidArgument(format!(
                "panel payload_json ({} bytes) exceeds {} byte limit",
                req.payload_json.len(),
                MAX_MCP_PANEL_PAYLOAD_BYTES
            )));
        }
        if req.expires_at_ms <= req.created_at_ms {
            return Err(StorageError::InvalidArgument(
                "expires_at_ms must be greater than created_at_ms".to_string(),
            ));
        }

        let mut inner = self.lock_inner()?;
        let request_id = match req.request_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(explicit) => explicit.to_string(),
            None => inner.ulid.next_for_ms(req.created_at_ms),
        };

        let tx = inner
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;

        // Expire any stale pending rows before checking the active queue cap.
        tx.execute(
            "UPDATE mcp_panel_requests
                SET status = 'timed_out', resolved_at_ms = ?1
              WHERE status = 'pending' AND expires_at_ms <= ?1",
            params![req.created_at_ms],
        )?;

        let pending_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM mcp_panel_requests WHERE status = 'pending'",
            [],
            |r| r.get(0),
        )?;
        if pending_count >= MAX_PENDING_MCP_PANEL_REQUESTS {
            return Err(StorageError::InvalidArgument(format!(
                "{MCP_PANEL_QUEUE_FULL_PREFIX} pending queue has {pending_count} items (max {MAX_PENDING_MCP_PANEL_REQUESTS})"
            )));
        }

        tx.execute(
            "INSERT INTO mcp_panel_requests (
                request_id, client_name, panel_kind, title, summary, island_id,
                payload_json, status, response_json, created_at_ms, expires_at_ms, resolved_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', NULL, ?8, ?9, NULL)",
            params![
                request_id,
                req.client_name,
                req.panel_kind,
                req.title,
                req.summary,
                req.island_id,
                req.payload_json,
                req.created_at_ms,
                req.expires_at_ms,
            ],
        )?;

        prune_resolved_panel_requests(&tx)?;
        tx.commit()?;

        Ok(McpPanelRequestRow {
            request_id,
            client_name: req.client_name.to_string(),
            panel_kind: req.panel_kind.to_string(),
            title: req.title.to_string(),
            summary: req.summary.to_string(),
            island_id: req.island_id.map(str::to_string),
            payload_json: req.payload_json.to_string(),
            status: "pending".to_string(),
            response_json: None,
            created_at_ms: req.created_at_ms,
            expires_at_ms: req.expires_at_ms,
            resolved_at_ms: None,
        })
    }

    /// Reads a single `mcp_panel_requests` row by `request_id`.
    /// Read-only safe on legacy v1–v8 databases (returns `Ok(None)` when table is absent).
    pub fn get_mcp_panel_request(&self, request_id: &str) -> Result<Option<McpPanelRequestRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "mcp_panel_requests", "request_id")? {
            return Ok(None);
        }
        let row = inner
            .conn
            .query_row(
                "SELECT request_id, client_name, panel_kind, title, summary, island_id,
                        payload_json, status, response_json, created_at_ms, expires_at_ms, resolved_at_ms
                   FROM mcp_panel_requests
                  WHERE request_id = ?1",
                params![request_id],
                map_panel_row,
            )
            .optional()?;
        Ok(row)
    }

    /// Lists all active (`status = 'pending' AND expires_at_ms > now_ms`) panel requests
    /// in FIFO order (`created_at_ms ASC, request_id ASC`).
    /// Strictly read-only and safe on legacy v1–v8 databases.
    pub fn list_pending_mcp_panel_requests(&self, now_ms: i64) -> Result<Vec<McpPanelRequestRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "mcp_panel_requests", "request_id")? {
            return Ok(Vec::new());
        }
        let mut stmt = inner.conn.prepare(
            "SELECT request_id, client_name, panel_kind, title, summary, island_id,
                    payload_json, status, response_json, created_at_ms, expires_at_ms, resolved_at_ms
               FROM mcp_panel_requests
              WHERE status = 'pending' AND expires_at_ms > ?1
              ORDER BY created_at_ms ASC, request_id ASC",
        )?;
        let rows = stmt
            .query_map(params![now_ms], map_panel_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Atomically transitions a `'pending'` panel request to a terminal status
    /// (`'submitted' | 'cancelled' | 'timed_out' | 'superseded'`) inside `BEGIN IMMEDIATE`.
    /// Returns `Ok(true)` iff this call won the single-resolution transition (`rows_affected == 1`).
    /// Never writes to `oplog`.
    pub fn resolve_mcp_panel_request(
        &self,
        request_id: &str,
        status: &str,
        response_json: Option<&str>,
        now_ms: i64,
    ) -> Result<bool> {
        if request_id.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "request_id must not be empty".to_string(),
            ));
        }
        if !is_valid_terminal_status(status) {
            return Err(StorageError::InvalidArgument(format!(
                "invalid terminal panel status '{status}'"
            )));
        }
        if let Some(resp) = response_json {
            if resp.len() > MAX_MCP_PANEL_RESPONSE_BYTES {
                return Err(StorageError::InvalidArgument(format!(
                    "panel response_json ({} bytes) exceeds {} byte limit",
                    resp.len(),
                    MAX_MCP_PANEL_RESPONSE_BYTES
                )));
            }
        }

        let mut inner = self.lock_inner()?;
        let tx = inner
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let updated = tx.execute(
            "UPDATE mcp_panel_requests
                SET status = ?1, response_json = ?2, resolved_at_ms = ?3
              WHERE request_id = ?4 AND status = 'pending'",
            params![status, response_json, now_ms, request_id],
        )?;
        if updated > 0 {
            prune_resolved_panel_requests(&tx)?;
        }
        tx.commit()?;
        Ok(updated == 1)
    }

    /// Atomically marks all `'pending'` panel requests with `expires_at_ms <= now_ms` as
    /// `'timed_out'` inside `BEGIN IMMEDIATE`. Returns the number of expired rows.
    /// Never writes to `oplog`.
    pub fn expire_stale_mcp_panel_requests(&self, now_ms: i64) -> Result<u32> {
        let mut inner = self.lock_inner()?;
        let tx = inner
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let expired = tx.execute(
            "UPDATE mcp_panel_requests
                SET status = 'timed_out', resolved_at_ms = ?1
              WHERE status = 'pending' AND expires_at_ms <= ?1",
            params![now_ms],
        )?;
        if expired > 0 {
            prune_resolved_panel_requests(&tx)?;
        }
        tx.commit()?;
        Ok(u32::try_from(expired).unwrap_or(u32::MAX))
    }

    /// Computes a deterministic read-only watermark over synced/content tables ONLY
    /// (`oplog`, `islands`, `records`, `revisions`), strictly excluding local-only panel & audit
    /// tables (`mcp_panel_requests`, `mcp_audit_log`).
    pub fn get_content_change_watermark(&self) -> Result<String> {
        let inner = self.lock_inner()?;
        let oplog_max_rowid: i64 =
            inner
                .conn
                .query_row("SELECT COALESCE(MAX(rowid), 0) FROM oplog", [], |r| {
                    r.get(0)
                })?;
        let (islands_cnt, islands_max_upd): (i64, i64) = inner.conn.query_row(
            "SELECT COUNT(*), COALESCE(MAX(updated_at), 0) FROM islands",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let (records_cnt, records_max_upd): (i64, i64) = inner.conn.query_row(
            "SELECT COUNT(*), COALESCE(MAX(updated_at), 0) FROM records",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let (revisions_cnt, revisions_max_rowid): (i64, i64) = inner.conn.query_row(
            "SELECT COUNT(*), COALESCE(MAX(rowid), 0) FROM revisions",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(format!(
            "{oplog_max_rowid}:{islands_cnt}:{islands_max_upd}:{records_cnt}:{records_max_upd}:{revisions_cnt}:{revisions_max_rowid}"
        ))
    }

    /// Lists resolved (non-`'pending'`) MCP decision panel requests ordered newest-first
    /// (`COALESCE(resolved_at_ms, created_at_ms) DESC, created_at_ms DESC`), clamping `limit`
    /// to `1..=200`. Strictly read-only and safe on legacy v1–v8 databases.
    pub fn list_recent_mcp_panel_requests(&self, limit: u32) -> Result<Vec<McpPanelRequestRow>> {
        let clamped = i64::from(limit.clamp(1, 200));
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "mcp_panel_requests", "request_id")? {
            return Ok(Vec::new());
        }
        let mut stmt = inner.conn.prepare(
            "SELECT request_id, client_name, panel_kind, title, summary, island_id,
                    payload_json, status, response_json, created_at_ms, expires_at_ms, resolved_at_ms
               FROM mcp_panel_requests
              WHERE status != 'pending'
              ORDER BY COALESCE(resolved_at_ms, created_at_ms) DESC, created_at_ms DESC, request_id DESC
              LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![clamped], map_panel_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_recent_mcp_panel_requests_returns_resolved_newest_first_and_clamps_limit() {
        let storage = HolmStorage::open_in_memory().expect("open in-memory db");
        assert!(storage
            .list_recent_mcp_panel_requests(0)
            .expect("empty list")
            .is_empty());

        let pending = storage
            .insert_mcp_panel_request(NewMcpPanelRequest {
                request_id: Some("req_pending"),
                client_name: "claude-code",
                panel_kind: "decision",
                title: "Pending",
                summary: "still waiting",
                island_id: None,
                payload_json: "{}",
                created_at_ms: 100,
                expires_at_ms: 999_999,
            })
            .expect("insert pending");
        assert_eq!(pending.status, "pending");

        let first = storage
            .insert_mcp_panel_request(NewMcpPanelRequest {
                request_id: Some("req_1"),
                client_name: "claude-code",
                panel_kind: "decision",
                title: "Older",
                summary: "first resolved",
                island_id: Some("agent_approvals"),
                payload_json: "{}",
                created_at_ms: 200,
                expires_at_ms: 999_999,
            })
            .expect("insert first");
        assert!(storage
            .resolve_mcp_panel_request(
                &first.request_id,
                "submitted",
                Some("{\"action_id\":\"confirm\"}"),
                300
            )
            .expect("resolve first"));

        let second = storage
            .insert_mcp_panel_request(NewMcpPanelRequest {
                request_id: Some("req_2"),
                client_name: "codex",
                panel_kind: "approval",
                title: "Newer",
                summary: "second resolved",
                island_id: None,
                payload_json: "{}",
                created_at_ms: 250,
                expires_at_ms: 999_999,
            })
            .expect("insert second");
        assert!(storage
            .resolve_mcp_panel_request(&second.request_id, "cancelled", None, 400)
            .expect("resolve second"));

        let clamped_zero = storage
            .list_recent_mcp_panel_requests(0)
            .expect("limit 0 clamps to 1");
        assert_eq!(clamped_zero.len(), 1);
        assert_eq!(clamped_zero[0].request_id, "req_2");

        let all = storage
            .list_recent_mcp_panel_requests(500)
            .expect("limit 500 clamps to 200");
        assert_eq!(
            all.iter()
                .map(|r| r.request_id.as_str())
                .collect::<Vec<_>>(),
            vec!["req_2", "req_1"]
        );
        assert_eq!(all[1].island_id.as_deref(), Some("agent_approvals"));
        assert_eq!(
            all[1].response_json.as_deref(),
            Some("{\"action_id\":\"confirm\"}")
        );
    }
}
