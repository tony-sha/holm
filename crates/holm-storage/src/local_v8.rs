//! Local-only v8 tables for Holm v0.6.0: proactive read-only agent routines,
//! routine run inbox, and multi-island Today Space pins.
//!
//! INVARIANT: None of these tables ever write to `oplog` or participate in E2EE sync blobs.
//! All read methods guard against missing tables via `table_has_column` so `open_read_only`
//! on legacy v1–v7 databases returns empty results cleanly instead of SQL errors.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::attachments_v5::extract_hex64_attachment_ids;
use crate::error::{Result, StorageError};
use crate::{table_has_column, HolmStorage};

/// Maximum serialized byte size allowed in `agent_routine_runs.widget_json`.
pub const MAX_ROUTINE_WIDGET_JSON_BYTES: usize = 8_192;

/// Schema v8 additions (strictly local-only, zero sync participation).
pub const SCHEMA_V8_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS agent_routines (
    routine_id       TEXT PRIMARY KEY,
    island_id        TEXT,                       -- NULL 表示全局例行任务（删岛不误删）
    title            TEXT NOT NULL,
    prompt_text      TEXT NOT NULL DEFAULT '',
    trigger_kind     TEXT NOT NULL,              -- 'schedule' | 'threshold'
    trigger_json     TEXT NOT NULL,              -- ScheduleSpec 或 ThresholdSpec JSON
    cooldown_bucket  TEXT NOT NULL DEFAULT 'day',-- 'day' | 'week' | 'month' | 'once'
    last_fired_key   TEXT,
    enabled          INTEGER NOT NULL DEFAULT 1,
    read_only        INTEGER NOT NULL DEFAULT 1 CHECK (read_only = 1),
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_agent_routines_island_enabled
    ON agent_routines (island_id, enabled);

CREATE TABLE IF NOT EXISTS agent_routine_runs (
    run_id           TEXT PRIMARY KEY,
    routine_id       TEXT NOT NULL REFERENCES agent_routines(routine_id) ON DELETE CASCADE,
    island_id        TEXT,
    dedup_key        TEXT NOT NULL UNIQUE,
    status           TEXT NOT NULL DEFAULT 'unread', -- 'unread'|'read'|'dismissed'|'pinned'
    title            TEXT NOT NULL,
    summary_markdown TEXT NOT NULL,
    widget_json      TEXT CHECK (widget_json IS NULL OR length(CAST(widget_json AS BLOB)) <= 8192),
    engine_mode      TEXT NOT NULL DEFAULT 'offline_template',
    created_at       INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_agent_routine_runs_status_time
    ON agent_routine_runs (status, created_at DESC);

CREATE TABLE IF NOT EXISTS today_space_pins (
    island_id        TEXT PRIMARY KEY,
    sort_order       INTEGER NOT NULL DEFAULT 0,
    tile_span        TEXT NOT NULL DEFAULT '1',
    show_live_vector INTEGER NOT NULL DEFAULT 1,
    pinned_at        INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_today_space_pins_order
    ON today_space_pins (sort_order ASC, pinned_at ASC);
"#;

/// Row in `agent_routines`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRoutineRow {
    pub routine_id: String,
    pub island_id: Option<String>,
    pub title: String,
    pub prompt_text: String,
    pub trigger_kind: String,
    pub trigger_json: String,
    pub cooldown_bucket: String,
    pub last_fired_key: Option<String>,
    pub enabled: bool,
    pub read_only: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Input parameters for creating or updating an `agent_routines` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertAgentRoutine<'a> {
    pub routine_id: &'a str,
    pub island_id: Option<&'a str>,
    pub title: &'a str,
    pub prompt_text: &'a str,
    pub trigger_kind: &'a str,
    pub trigger_json: &'a str,
    pub cooldown_bucket: &'a str,
    pub enabled: bool,
    pub now_ms: i64,
}

/// Row in `agent_routine_runs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRoutineRunRow {
    pub run_id: String,
    pub routine_id: String,
    pub island_id: Option<String>,
    pub dedup_key: String,
    pub status: String,
    pub title: String,
    pub summary_markdown: String,
    pub widget_json: Option<String>,
    pub engine_mode: String,
    pub created_at: i64,
}

/// Input parameters for recording an `agent_routine_runs` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgentRoutineRun<'a> {
    pub run_id: &'a str,
    pub routine_id: &'a str,
    pub island_id: Option<&'a str>,
    pub dedup_key: &'a str,
    pub status: &'a str,
    pub title: &'a str,
    pub summary_markdown: &'a str,
    pub widget_json: Option<&'a str>,
    pub engine_mode: &'a str,
    pub created_at: i64,
}

/// Row in `today_space_pins`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodaySpacePinRow {
    pub island_id: String,
    pub sort_order: i64,
    pub tile_span: String,
    pub show_live_vector: bool,
    pub pinned_at: i64,
}

/// Validates `agent_routine_runs.widget_json` against size, inline binary/base64, and attachment ID rules.
pub fn validate_routine_widget_json(widget_json: Option<&str>) -> Result<()> {
    let Some(raw) = widget_json else {
        return Ok(());
    };
    if raw.len() > MAX_ROUTINE_WIDGET_JSON_BYTES {
        return Err(StorageError::InvalidArgument(format!(
            "widget_json exceeds {MAX_ROUTINE_WIDGET_JSON_BYTES} bytes"
        )));
    }
    let lower = raw.to_ascii_lowercase();
    if lower.contains("data:image/") || lower.contains(";base64,") {
        return Err(StorageError::InvalidArgument(
            "widget_json must not store raw image bytes or base64 data URIs".to_string(),
        ));
    }
    let mut hex_ids = HashSet::new();
    extract_hex64_attachment_ids(raw, &mut hex_ids);
    if !hex_ids.is_empty() {
        return Err(StorageError::InvalidArgument(
            "widget_json must not reference 64-hex attachment IDs".to_string(),
        ));
    }
    Ok(())
}

/// Cascades local v8 rows when an island is deleted inside a transaction.
/// Preserves global (`island_id IS NULL`) routines and runs; never writes to `oplog`.
pub(crate) fn cascade_delete_island_v8_rows_conn(conn: &Connection, island_id: &str) -> Result<()> {
    if table_has_column(conn, "agent_routine_runs", "island_id")? {
        conn.execute(
            "DELETE FROM agent_routine_runs WHERE island_id = ?1",
            params![island_id],
        )?;
    }
    if table_has_column(conn, "agent_routines", "island_id")? {
        conn.execute(
            "DELETE FROM agent_routines WHERE island_id = ?1",
            params![island_id],
        )?;
    }
    if table_has_column(conn, "today_space_pins", "island_id")? {
        conn.execute(
            "DELETE FROM today_space_pins WHERE island_id = ?1",
            params![island_id],
        )?;
    }
    Ok(())
}

fn map_routine_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentRoutineRow> {
    Ok(AgentRoutineRow {
        routine_id: r.get(0)?,
        island_id: r.get(1)?,
        title: r.get(2)?,
        prompt_text: r.get(3)?,
        trigger_kind: r.get(4)?,
        trigger_json: r.get(5)?,
        cooldown_bucket: r.get(6)?,
        last_fired_key: r.get(7)?,
        enabled: r.get::<_, i64>(8)? != 0,
        read_only: r.get::<_, i64>(9)? != 0,
        created_at: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

fn map_routine_run_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgentRoutineRunRow> {
    Ok(AgentRoutineRunRow {
        run_id: r.get(0)?,
        routine_id: r.get(1)?,
        island_id: r.get(2)?,
        dedup_key: r.get(3)?,
        status: r.get(4)?,
        title: r.get(5)?,
        summary_markdown: r.get(6)?,
        widget_json: r.get(7)?,
        engine_mode: r.get(8)?,
        created_at: r.get(9)?,
    })
}

fn map_today_pin_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TodaySpacePinRow> {
    Ok(TodaySpacePinRow {
        island_id: r.get(0)?,
        sort_order: r.get(1)?,
        tile_span: r.get(2)?,
        show_live_vector: r.get::<_, i64>(3)? != 0,
        pinned_at: r.get(4)?,
    })
}

impl HolmStorage {
    /// Lists local-only agent routines (optionally filtered by `island_id` and `enabled_only`).
    /// Safe on legacy v1–v7 databases opened read-only.
    pub fn list_agent_routines(
        &self,
        island_id: Option<&str>,
        enabled_only: bool,
    ) -> Result<Vec<AgentRoutineRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_routines", "routine_id")? {
            return Ok(Vec::new());
        }
        let mut stmt = inner.conn.prepare(
            "SELECT routine_id, island_id, title, prompt_text, trigger_kind, trigger_json,
                    cooldown_bucket, last_fired_key, enabled, read_only, created_at, updated_at
             FROM agent_routines
             WHERE (?1 IS NULL OR island_id = ?1)
               AND (?2 = 0 OR enabled = 1)
             ORDER BY updated_at DESC, routine_id ASC",
        )?;
        let rows = stmt
            .query_map(
                params![island_id, if enabled_only { 1_i64 } else { 0_i64 }],
                map_routine_row,
            )?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Fetches a single local-only agent routine by ID.
    pub fn get_agent_routine(&self, routine_id: &str) -> Result<Option<AgentRoutineRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_routines", "routine_id")? {
            return Ok(None);
        }
        Ok(inner
            .conn
            .query_row(
                "SELECT routine_id, island_id, title, prompt_text, trigger_kind, trigger_json,
                        cooldown_bucket, last_fired_key, enabled, read_only, created_at, updated_at
                 FROM agent_routines
                 WHERE routine_id = ?1",
                params![routine_id],
                map_routine_row,
            )
            .optional()?)
    }

    /// Creates or updates a strictly read-only local agent routine (zero `oplog` writes).
    pub fn upsert_agent_routine(&self, input: &UpsertAgentRoutine<'_>) -> Result<AgentRoutineRow> {
        let trigger_kind = input.trigger_kind.trim();
        if !matches!(trigger_kind, "schedule" | "threshold") {
            return Err(StorageError::InvalidArgument(format!(
                "invalid routine trigger_kind: {trigger_kind}"
            )));
        }
        let cooldown = input.cooldown_bucket.trim();
        if !matches!(cooldown, "day" | "week" | "month" | "once") {
            return Err(StorageError::InvalidArgument(format!(
                "invalid routine cooldown_bucket: {cooldown}"
            )));
        }
        let inner = self.lock_inner()?;
        inner.conn.execute(
            "INSERT INTO agent_routines (
                 routine_id, island_id, title, prompt_text, trigger_kind, trigger_json,
                 cooldown_bucket, last_fired_key, enabled, read_only, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, 1, ?9, ?9)
             ON CONFLICT(routine_id) DO UPDATE SET
                 island_id = excluded.island_id,
                 title = excluded.title,
                 prompt_text = excluded.prompt_text,
                 trigger_kind = excluded.trigger_kind,
                 trigger_json = excluded.trigger_json,
                 cooldown_bucket = excluded.cooldown_bucket,
                 enabled = excluded.enabled,
                 read_only = 1,
                 updated_at = excluded.updated_at",
            params![
                input.routine_id,
                input.island_id,
                input.title,
                input.prompt_text,
                trigger_kind,
                input.trigger_json,
                cooldown,
                if input.enabled { 1_i64 } else { 0_i64 },
                input.now_ms,
            ],
        )?;
        inner
            .conn
            .query_row(
                "SELECT routine_id, island_id, title, prompt_text, trigger_kind, trigger_json,
                        cooldown_bucket, last_fired_key, enabled, read_only, created_at, updated_at
                 FROM agent_routines
                 WHERE routine_id = ?1",
                params![input.routine_id],
                map_routine_row,
            )
            .map_err(Into::into)
    }

    /// Enables or disables a local-only agent routine.
    pub fn set_agent_routine_enabled(
        &self,
        routine_id: &str,
        enabled: bool,
        now_ms: i64,
    ) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "UPDATE agent_routines SET enabled = ?1, updated_at = ?2 WHERE routine_id = ?3",
            params![if enabled { 1_i64 } else { 0_i64 }, now_ms, routine_id],
        )?;
        Ok(affected > 0)
    }

    /// Updates `last_fired_key` on a routine for cooldown deduplication.
    pub fn mark_agent_routine_fired(
        &self,
        routine_id: &str,
        fired_key: &str,
        now_ms: i64,
    ) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "UPDATE agent_routines SET last_fired_key = ?1, updated_at = ?2 WHERE routine_id = ?3",
            params![fired_key, now_ms, routine_id],
        )?;
        Ok(affected > 0)
    }

    /// Deletes a local-only agent routine (cascades its runs via FK).
    pub fn delete_agent_routine(&self, routine_id: &str) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "DELETE FROM agent_routines WHERE routine_id = ?1",
            params![routine_id],
        )?;
        Ok(affected > 0)
    }

    /// Inserts a routine run inbox entry idempotently by `dedup_key`.
    /// Returns `Ok(Some(row))` if inserted, or `Ok(None)` if `dedup_key` already existed.
    pub fn insert_agent_routine_run(
        &self,
        input: &NewAgentRoutineRun<'_>,
    ) -> Result<Option<AgentRoutineRunRow>> {
        validate_routine_widget_json(input.widget_json)?;
        let status = input.status.trim();
        if !matches!(status, "unread" | "read" | "dismissed" | "pinned") {
            return Err(StorageError::InvalidArgument(format!(
                "invalid routine run status: {status}"
            )));
        }
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "INSERT OR IGNORE INTO agent_routine_runs (
                 run_id, routine_id, island_id, dedup_key, status, title,
                 summary_markdown, widget_json, engine_mode, created_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                input.run_id,
                input.routine_id,
                input.island_id,
                input.dedup_key,
                status,
                input.title,
                input.summary_markdown,
                input.widget_json,
                input.engine_mode,
                input.created_at,
            ],
        )?;
        if affected == 0 {
            return Ok(None);
        }
        Ok(inner
            .conn
            .query_row(
                "SELECT run_id, routine_id, island_id, dedup_key, status, title,
                        summary_markdown, widget_json, engine_mode, created_at
                 FROM agent_routine_runs
                 WHERE run_id = ?1",
                params![input.run_id],
                map_routine_run_row,
            )
            .optional()?)
    }

    /// Lists routine run inbox entries (optionally filtered by `status`).
    pub fn list_agent_routine_runs(
        &self,
        status: Option<&str>,
        limit: usize,
    ) -> Result<Vec<AgentRoutineRunRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "agent_routine_runs", "run_id")? {
            return Ok(Vec::new());
        }
        let lim = limit.clamp(1, 200) as i64;
        let mut stmt = inner.conn.prepare(
            "SELECT run_id, routine_id, island_id, dedup_key, status, title,
                    summary_markdown, widget_json, engine_mode, created_at
             FROM agent_routine_runs
             WHERE (?1 IS NULL OR status = ?1)
             ORDER BY created_at DESC, run_id ASC
             LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![status, lim], map_routine_run_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Updates status of a routine run inbox entry.
    pub fn update_agent_routine_run_status(&self, run_id: &str, status: &str) -> Result<bool> {
        if !matches!(status, "unread" | "read" | "dismissed" | "pinned") {
            return Err(StorageError::InvalidArgument(format!(
                "invalid routine run status: {status}"
            )));
        }
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "UPDATE agent_routine_runs SET status = ?1 WHERE run_id = ?2",
            params![status, run_id],
        )?;
        Ok(affected > 0)
    }

    /// Lists pinned islands for Today Space ordered by `(sort_order ASC, pinned_at ASC)`.
    pub fn list_today_space_pins(&self) -> Result<Vec<TodaySpacePinRow>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "today_space_pins", "island_id")? {
            return Ok(Vec::new());
        }
        let mut stmt = inner.conn.prepare(
            "SELECT island_id, sort_order, tile_span, show_live_vector, pinned_at
             FROM today_space_pins
             ORDER BY sort_order ASC, pinned_at ASC",
        )?;
        let rows = stmt
            .query_map([], map_today_pin_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Pins or updates an island inside Today Space (zero `oplog` writes).
    pub fn upsert_today_space_pin(
        &self,
        island_id: &str,
        sort_order: i64,
        tile_span: &str,
        show_live_vector: bool,
        pinned_at: i64,
    ) -> Result<TodaySpacePinRow> {
        if !matches!(tile_span, "1" | "2" | "full") {
            return Err(StorageError::InvalidArgument(format!(
                "invalid tile_span: {tile_span}"
            )));
        }
        let inner = self.lock_inner()?;
        inner.conn.execute(
            "INSERT INTO today_space_pins (island_id, sort_order, tile_span, show_live_vector, pinned_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(island_id) DO UPDATE SET
                 sort_order = excluded.sort_order,
                 tile_span = excluded.tile_span,
                 show_live_vector = excluded.show_live_vector",
            params![
                island_id,
                sort_order,
                tile_span,
                if show_live_vector { 1_i64 } else { 0_i64 },
                pinned_at,
            ],
        )?;
        inner
            .conn
            .query_row(
                "SELECT island_id, sort_order, tile_span, show_live_vector, pinned_at
                 FROM today_space_pins
                 WHERE island_id = ?1",
                params![island_id],
                map_today_pin_row,
            )
            .map_err(Into::into)
    }

    /// Removes an island pin from Today Space.
    pub fn remove_today_space_pin(&self, island_id: &str) -> Result<bool> {
        let inner = self.lock_inner()?;
        let affected = inner.conn.execute(
            "DELETE FROM today_space_pins WHERE island_id = ?1",
            params![island_id],
        )?;
        Ok(affected > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{
        migrate_to_v2, migrate_to_v3, migrate_to_v4, migrate_to_v5, migrate_to_v6, migrate_to_v7,
        migrate_to_v8, SCHEMA_DDL, SCHEMA_VERSION,
    };

    #[test]
    fn v4_v5_v6_v7_to_v8_migrations_are_idempotent_and_zero_oplog() {
        for start_ver in [4_i64, 5, 6, 7] {
            let conn = Connection::open_in_memory().unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
            conn.execute_batch(SCHEMA_DDL).unwrap();
            migrate_to_v2(&conn).unwrap();
            migrate_to_v3(&conn).unwrap();
            migrate_to_v4(&conn).unwrap();
            if start_ver >= 5 {
                migrate_to_v5(&conn).unwrap();
            }
            if start_ver >= 6 {
                migrate_to_v6(&conn).unwrap();
            }
            if start_ver >= 7 {
                migrate_to_v7(&conn).unwrap();
            }
            let oplog_before: i64 = conn
                .query_row("SELECT COUNT(*) FROM oplog;", [], |r| r.get(0))
                .unwrap();

            migrate_to_v5(&conn).unwrap();
            migrate_to_v6(&conn).unwrap();
            migrate_to_v7(&conn).unwrap();
            migrate_to_v8(&conn).unwrap();
            // Idempotent repeat.
            migrate_to_v8(&conn).unwrap();

            let ver: i64 = conn
                .query_row("PRAGMA user_version;", [], |r| r.get(0))
                .unwrap();
            assert_eq!(ver, 8);
            assert_eq!(SCHEMA_VERSION, 8);

            let fk_issues: i64 = conn
                .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check;", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(fk_issues, 0);

            let oplog_after: i64 = conn
                .query_row("SELECT COUNT(*) FROM oplog;", [], |r| r.get(0))
                .unwrap();
            assert_eq!(oplog_after, oplog_before);
        }
    }

    #[test]
    fn v8_enforces_read_only_check_and_widget_json_guards() {
        let storage = HolmStorage::open_in_memory().unwrap();
        {
            let inner = storage.lock_inner().unwrap();
            let bad = inner.conn.execute(
                "INSERT INTO agent_routines (
                     routine_id, island_id, title, prompt_text, trigger_kind, trigger_json,
                     cooldown_bucket, enabled, read_only, created_at, updated_at
                 ) VALUES ('r_bad', NULL, 'Bad', '', 'schedule', '{}', 'day', 1, 0, 1, 1)",
                [],
            );
            assert!(bad.is_err(), "CHECK (read_only = 1) must reject 0");
        }

        let r = storage
            .upsert_agent_routine(&UpsertAgentRoutine {
                routine_id: "r_ok",
                island_id: Some("coffee"),
                title: "Weekly brief",
                prompt_text: "",
                trigger_kind: "schedule",
                trigger_json: r#"{"hour":18,"minute":0,"weekdays":[5]}"#,
                cooldown_bucket: "week",
                enabled: true,
                now_ms: 1000,
            })
            .unwrap();
        assert!(r.read_only);

        let too_big = "a".repeat(MAX_ROUTINE_WIDGET_JSON_BYTES + 1);
        assert!(validate_routine_widget_json(Some(&too_big)).is_err());
        assert!(
            validate_routine_widget_json(Some(r#"{"x":"data:image/png;base64,AAAA"}"#)).is_err()
        );
        let hex64 = "a".repeat(64);
        assert!(validate_routine_widget_json(Some(&format!(r#"{{"att":"{hex64}"}}"#))).is_err());
        assert!(validate_routine_widget_json(Some(r#"{"kind":"metric_card"}"#)).is_ok());

        // DB-level CHECK also rejects >8192 byte widget_json.
        {
            let inner = storage.lock_inner().unwrap();
            let bad_widget = inner.conn.execute(
                "INSERT INTO agent_routine_runs (
                     run_id, routine_id, island_id, dedup_key, status, title,
                     summary_markdown, widget_json, engine_mode, created_at
                 ) VALUES ('run_big', 'r_ok', 'coffee', 'd_big', 'unread', 't', 's', ?1, 'offline_template', 1001)",
                params![too_big],
            );
            assert!(bad_widget.is_err(), "CHECK widget_json <= 8192 must reject");
        }
    }

    #[test]
    fn delete_island_cascades_v8_island_rows_but_preserves_global_routine() {
        let storage = HolmStorage::open_in_memory().unwrap();
        storage
            .create_island("coffee", "Coffee", r#"{"meta":{}}"#, "init", 100)
            .unwrap();
        storage
            .upsert_agent_routine(&UpsertAgentRoutine {
                routine_id: "r_island",
                island_id: Some("coffee"),
                title: "Island brief",
                prompt_text: "",
                trigger_kind: "threshold",
                trigger_json: r#"{"threshold":300}"#,
                cooldown_bucket: "day",
                enabled: true,
                now_ms: 100,
            })
            .unwrap();
        storage
            .upsert_agent_routine(&UpsertAgentRoutine {
                routine_id: "r_global",
                island_id: None,
                title: "Global brief",
                prompt_text: "",
                trigger_kind: "schedule",
                trigger_json: r#"{"hour":9,"minute":0}"#,
                cooldown_bucket: "day",
                enabled: true,
                now_ms: 100,
            })
            .unwrap();
        storage
            .insert_agent_routine_run(&NewAgentRoutineRun {
                run_id: "run_1",
                routine_id: "r_island",
                island_id: Some("coffee"),
                dedup_key: "k1",
                status: "unread",
                title: "High caffeine",
                summary_markdown: "350mg",
                widget_json: Some(r#"{"kind":"metric_card"}"#),
                engine_mode: "offline_template",
                created_at: 200,
            })
            .unwrap();
        storage
            .upsert_today_space_pin("coffee", 0, "1", true, 100)
            .unwrap();

        let _ = storage.delete_island_with_orphans("coffee", 300).unwrap();
        assert!(storage.get_agent_routine("r_island").unwrap().is_none());
        assert!(storage.get_agent_routine("r_global").unwrap().is_some());
        assert!(storage
            .list_agent_routine_runs(None, 20)
            .unwrap()
            .is_empty());
        assert!(storage.list_today_space_pins().unwrap().is_empty());
    }
}
