//! Local-only v4 tables: cross-island capability grants, reminder fire deduplication log,
//! and per-island/global reminder preferences. None of these tables participate in E2EE sync.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::{Result, StorageError};
use crate::{table_has_column, HolmStorage};

/// Reserved scope ID for global reminder preferences in `island_reminder_prefs`.
pub const GLOBAL_REMINDER_SCOPE_ID: &str = "__global__";

/// Capability granted from a source island to a target island (deny-by-default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrossIslandCapability {
    WriteRecord,
    DispatchAction,
}

impl CrossIslandCapability {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WriteRecord => "write_record",
            Self::DispatchAction => "dispatch_action",
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        match raw {
            "write_record" => Ok(Self::WriteRecord),
            "dispatch_action" => Ok(Self::DispatchAction),
            other => Err(StorageError::InvalidArgument(format!(
                "invalid cross_island capability: {other}"
            ))),
        }
    }
}

/// Row in `cross_island_grants`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossIslandGrant {
    pub source_island_id: String,
    pub target_island_id: String,
    pub capability: CrossIslandCapability,
    pub granted_at: i64,
    pub revoked_at: Option<i64>,
    pub note: Option<String>,
}

/// Row in `reminder_fire_log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderFireLogEntry {
    pub dedup_key: String,
    pub island_id: String,
    pub reminder_id: String,
    pub fired_at: i64,
    pub window_bucket: String,
}

/// Row in `island_reminder_prefs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IslandReminderPrefs {
    pub scope_id: String,
    pub enabled: bool,
    pub quiet_start_min: Option<i32>,
    pub quiet_end_min: Option<i32>,
    pub updated_at: i64,
}

fn validate_quiet_minute(name: &str, value: Option<i32>) -> Result<()> {
    if let Some(m) = value {
        if !(0..=1439).contains(&m) {
            return Err(StorageError::InvalidArgument(format!(
                "{name} must be within 0..=1439, got {m}"
            )));
        }
    }
    Ok(())
}

impl HolmStorage {
    /// Lists cross-island grants, optionally filtered by `source_island_id`.
    /// Safe on legacy read-only v1–v3 databases (returns an empty vec if the table is absent).
    pub fn list_cross_island_grants(
        &self,
        source_island_id: Option<&str>,
    ) -> Result<Vec<CrossIslandGrant>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "cross_island_grants", "source_island_id")? {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        if let Some(src) = source_island_id {
            let mut stmt = inner.conn.prepare(
                "SELECT source_island_id, target_island_id, capability, granted_at, revoked_at, note
                 FROM cross_island_grants
                 WHERE source_island_id = ?1
                 ORDER BY target_island_id ASC, capability ASC",
            )?;
            let rows = stmt.query_map(params![src], map_grant_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = inner.conn.prepare(
                "SELECT source_island_id, target_island_id, capability, granted_at, revoked_at, note
                 FROM cross_island_grants
                 ORDER BY source_island_id ASC, target_island_id ASC, capability ASC",
            )?;
            let rows = stmt.query_map([], map_grant_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    /// Returns `true` if an unrevoked grant exists for `(source, target, capability)`.
    /// Safe on legacy read-only v1–v3 databases (returns `false`).
    pub fn has_active_cross_island_grant(
        &self,
        source_island_id: &str,
        target_island_id: &str,
        capability: CrossIslandCapability,
    ) -> Result<bool> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "cross_island_grants", "revoked_at")? {
            return Ok(false);
        }
        let exists: Option<i64> = inner
            .conn
            .query_row(
                "SELECT 1 FROM cross_island_grants
                 WHERE source_island_id = ?1
                   AND target_island_id = ?2
                   AND capability = ?3
                   AND revoked_at IS NULL",
                params![source_island_id, target_island_id, capability.as_str()],
                |row| row.get(0),
            )
            .optional()?;
        Ok(exists.is_some())
    }

    /// Grants (`enabled = true`) or revokes (`enabled = false`) a cross-island capability.
    pub fn set_cross_island_grant(
        &self,
        source_island_id: &str,
        target_island_id: &str,
        capability: CrossIslandCapability,
        enabled: bool,
        note: Option<&str>,
        now_ms: i64,
    ) -> Result<()> {
        let src = source_island_id.trim();
        let dst = target_island_id.trim();
        if src.is_empty() || dst.is_empty() {
            return Err(StorageError::InvalidArgument(
                "source_island_id and target_island_id must not be empty".to_string(),
            ));
        }
        if src == dst {
            return Err(StorageError::InvalidArgument(
                "cannot grant cross-island capability to the same island".to_string(),
            ));
        }

        let inner = self.lock_inner()?;
        if enabled {
            inner.conn.execute(
                "INSERT INTO cross_island_grants
                    (source_island_id, target_island_id, capability, granted_at, revoked_at, note)
                 VALUES (?1, ?2, ?3, ?4, NULL, ?5)
                 ON CONFLICT(source_island_id, target_island_id, capability) DO UPDATE SET
                    granted_at = excluded.granted_at,
                    revoked_at = NULL,
                    note = excluded.note",
                params![src, dst, capability.as_str(), now_ms, note],
            )?;
        } else {
            inner.conn.execute(
                "INSERT INTO cross_island_grants
                    (source_island_id, target_island_id, capability, granted_at, revoked_at, note)
                 VALUES (?1, ?2, ?3, ?4, ?4, ?5)
                 ON CONFLICT(source_island_id, target_island_id, capability) DO UPDATE SET
                    revoked_at = excluded.revoked_at,
                    note = COALESCE(excluded.note, cross_island_grants.note)",
                params![src, dst, capability.as_str(), now_ms, note],
            )?;
        }
        Ok(())
    }

    /// Returns `true` if `dedup_key` has already been recorded in `reminder_fire_log`.
    /// Safe on legacy read-only v1–v3 databases (returns `false`).
    pub fn has_reminder_fired(&self, dedup_key: &str) -> Result<bool> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "reminder_fire_log", "dedup_key")? {
            return Ok(false);
        }
        let exists: Option<i64> = inner
            .conn
            .query_row(
                "SELECT 1 FROM reminder_fire_log WHERE dedup_key = ?1",
                params![dedup_key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(exists.is_some())
    }

    /// Records a reminder fire event idempotently (`INSERT OR IGNORE`).
    /// Returns `true` when newly inserted, or `false` if `dedup_key` already existed.
    pub fn record_reminder_fire(&self, entry: &ReminderFireLogEntry) -> Result<bool> {
        if entry.dedup_key.trim().is_empty()
            || entry.island_id.trim().is_empty()
            || entry.reminder_id.trim().is_empty()
        {
            return Err(StorageError::InvalidArgument(
                "dedup_key, island_id, and reminder_id must not be empty".to_string(),
            ));
        }
        let inner = self.lock_inner()?;
        let inserted = inner.conn.execute(
            "INSERT OR IGNORE INTO reminder_fire_log
                (dedup_key, island_id, reminder_id, fired_at, window_bucket)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                entry.dedup_key,
                entry.island_id,
                entry.reminder_id,
                entry.fired_at,
                entry.window_bucket
            ],
        )?;
        Ok(inserted > 0)
    }

    /// Lists recent fire log entries for an island (newest first).
    /// Safe on legacy read-only v1–v3 databases (returns an empty vec).
    pub fn list_reminder_fire_log(
        &self,
        island_id: &str,
        limit: usize,
    ) -> Result<Vec<ReminderFireLogEntry>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "reminder_fire_log", "dedup_key")? {
            return Ok(Vec::new());
        }
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = inner.conn.prepare(
            "SELECT dedup_key, island_id, reminder_id, fired_at, window_bucket
             FROM reminder_fire_log
             WHERE island_id = ?1
             ORDER BY fired_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![island_id, limit_i64], |row| {
            Ok(ReminderFireLogEntry {
                dedup_key: row.get(0)?,
                island_id: row.get(1)?,
                reminder_id: row.get(2)?,
                fired_at: row.get(3)?,
                window_bucket: row.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Fetches reminder preferences for `scope_id` (`__global__` or an `island_id`).
    /// Safe on legacy read-only v1–v3 databases (returns `None`).
    pub fn get_island_reminder_prefs(&self, scope_id: &str) -> Result<Option<IslandReminderPrefs>> {
        let inner = self.lock_inner()?;
        if !table_has_column(&inner.conn, "island_reminder_prefs", "scope_id")? {
            return Ok(None);
        }
        let row = inner
            .conn
            .query_row(
                "SELECT scope_id, enabled, quiet_start_min, quiet_end_min, updated_at
                 FROM island_reminder_prefs
                 WHERE scope_id = ?1",
                params![scope_id],
                |row| {
                    let enabled_i64: i64 = row.get(1)?;
                    Ok(IslandReminderPrefs {
                        scope_id: row.get(0)?,
                        enabled: enabled_i64 != 0,
                        quiet_start_min: row.get(2)?,
                        quiet_end_min: row.get(3)?,
                        updated_at: row.get(4)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Inserts or updates reminder preferences for `scope_id` (`__global__` or an `island_id`).
    pub fn upsert_island_reminder_prefs(&self, prefs: &IslandReminderPrefs) -> Result<()> {
        if prefs.scope_id.trim().is_empty() {
            return Err(StorageError::InvalidArgument(
                "scope_id must not be empty".to_string(),
            ));
        }
        validate_quiet_minute("quiet_start_min", prefs.quiet_start_min)?;
        validate_quiet_minute("quiet_end_min", prefs.quiet_end_min)?;

        let inner = self.lock_inner()?;
        inner.conn.execute(
            "INSERT INTO island_reminder_prefs
                (scope_id, enabled, quiet_start_min, quiet_end_min, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(scope_id) DO UPDATE SET
                enabled = excluded.enabled,
                quiet_start_min = excluded.quiet_start_min,
                quiet_end_min = excluded.quiet_end_min,
                updated_at = excluded.updated_at",
            params![
                prefs.scope_id,
                i64::from(prefs.enabled),
                prefs.quiet_start_min,
                prefs.quiet_end_min,
                prefs.updated_at
            ],
        )?;
        Ok(())
    }
}

fn map_grant_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CrossIslandGrant> {
    let cap_raw: String = row.get(2)?;
    let capability = CrossIslandCapability::parse(&cap_raw).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                err.to_string(),
            )),
        )
    })?;
    Ok(CrossIslandGrant {
        source_island_id: row.get(0)?,
        target_island_id: row.get(1)?,
        capability,
        granted_at: row.get(3)?,
        revoked_at: row.get(4)?,
        note: row.get(5)?,
    })
}
