use rusqlite::{params, Connection};

use crate::error::Result;
use crate::hlc::HlcClock;

/// Current `PRAGMA user_version` of the Holm SQLite schema.
pub const SCHEMA_VERSION: i64 = 9;

/// Phase-1 base DDL (schema v1). Always executed idempotently; schema v2 is layered on top by
/// [`migrate_to_v2`] so that legacy databases created before the E2EE sync work open unchanged.
pub const SCHEMA_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS islands (
    island_id    TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    head_rev_id  TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    archived_at  INTEGER
);

CREATE TABLE IF NOT EXISTS revisions (
    rev_id        TEXT PRIMARY KEY,
    island_id     TEXT NOT NULL REFERENCES islands(island_id),
    parent_rev_id TEXT,
    schema_rev    INTEGER NOT NULL,
    ir_json       TEXT NOT NULL,
    patch_json    TEXT,
    summary       TEXT NOT NULL,
    created_at    INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_revisions_island_created
    ON revisions (island_id, created_at DESC);

CREATE TABLE IF NOT EXISTS records (
    island_id       TEXT NOT NULL,
    entity          TEXT NOT NULL,
    record_id       TEXT NOT NULL,
    schema_rev      INTEGER NOT NULL,
    payload_json    TEXT NOT NULL,
    field_hlcs_json TEXT NOT NULL DEFAULT '{}',
    idx_text_1      TEXT,
    idx_num_1       REAL,
    idx_ts_1        INTEGER,
    hlc_ts          TEXT NOT NULL,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    deleted_at      INTEGER,
    PRIMARY KEY (island_id, entity, record_id)
);

CREATE INDEX IF NOT EXISTS idx_records_ts_1
    ON records (island_id, entity, deleted_at, idx_ts_1 DESC);

CREATE INDEX IF NOT EXISTS idx_records_num_1
    ON records (island_id, entity, deleted_at, idx_num_1);

CREATE INDEX IF NOT EXISTS idx_records_text_1
    ON records (island_id, entity, deleted_at, idx_text_1);

CREATE TABLE IF NOT EXISTS oplog (
    op_id        TEXT PRIMARY KEY,
    island_id    TEXT NOT NULL,
    hlc_ts       TEXT NOT NULL,
    op_kind      TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    synced_at    INTEGER
);

CREATE INDEX IF NOT EXISTS idx_oplog_island_sync_hlc
    ON oplog (island_id, synced_at, hlc_ts);
"#;

/// Schema v2 additions (cross-device E2EE sync): new tables. New columns on v1 tables
/// (`records.deleted_hlc`, `revisions.hlc_ts|device_id|rollback_target_rev_id`) are added
/// conditionally by [`migrate_to_v2`] because SQLite has no `ADD COLUMN IF NOT EXISTS`.
pub const SCHEMA_V2_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS sync_applied_ops (
    op_id      TEXT PRIMARY KEY,
    island_id  TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    hlc_ts     TEXT NOT NULL,
    applied_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_pending_ops (
    op_id        TEXT PRIMARY KEY,
    island_id    TEXT NOT NULL,
    device_id    TEXT NOT NULL,
    hlc_ts       TEXT NOT NULL,
    op_kind      TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    reason       TEXT NOT NULL,
    received_at  INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sync_pending_island_hlc
    ON sync_pending_ops (island_id, hlc_ts ASC, op_id ASC);

CREATE TABLE IF NOT EXISTS revision_branches (
    branch_rev_id   TEXT PRIMARY KEY REFERENCES revisions(rev_id),
    island_id       TEXT NOT NULL REFERENCES islands(island_id),
    base_rev_id     TEXT,
    hlc_ts          TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    summary         TEXT NOT NULL,
    status          TEXT NOT NULL,
    diagnostic_json TEXT,
    detected_at     INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_revision_branches_island_status
    ON revision_branches (island_id, status);

CREATE TABLE IF NOT EXISTS sync_downloaded_blobs (
    blob_name   TEXT PRIMARY KEY,
    etag        TEXT,
    size_bytes  INTEGER,
    status      TEXT NOT NULL DEFAULT 'ingested',
    ingested_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_device_state (
    device_id     TEXT PRIMARY KEY,
    last_push_seq INTEGER NOT NULL DEFAULT 0,
    updated_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

/// Schema v3 additions (local-first Shaper Memory with field-level HLC LWW & soft-delete tombstones).
pub const SCHEMA_V3_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS shaper_memories (
    memory_id       TEXT PRIMARY KEY,
    category        TEXT NOT NULL,
    key_slug        TEXT NOT NULL,
    content         TEXT NOT NULL,
    enabled         INTEGER NOT NULL DEFAULT 1,
    hlc_ts          TEXT NOT NULL,
    field_hlcs_json TEXT NOT NULL DEFAULT '{}',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    deleted_at      INTEGER,
    deleted_hlc     TEXT
);

CREATE INDEX IF NOT EXISTS idx_shaper_memories_active_cat
    ON shaper_memories (deleted_at, enabled, category, updated_at DESC);
"#;

/// Schema v4 additions (local-only cross-island capability grants, reminder fire deduplication,
/// and per-island/global reminder preferences). None of these tables enter E2EE sync blobs.
pub const SCHEMA_V4_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS cross_island_grants (
    source_island_id  TEXT NOT NULL,
    target_island_id  TEXT NOT NULL,
    capability        TEXT NOT NULL,
    granted_at        INTEGER NOT NULL,
    revoked_at        INTEGER,
    note              TEXT,
    PRIMARY KEY (source_island_id, target_island_id, capability)
);

CREATE INDEX IF NOT EXISTS idx_cross_island_grants_active
    ON cross_island_grants (source_island_id, revoked_at);

CREATE TABLE IF NOT EXISTS reminder_fire_log (
    dedup_key         TEXT PRIMARY KEY,
    island_id         TEXT NOT NULL,
    reminder_id       TEXT NOT NULL,
    fired_at          INTEGER NOT NULL,
    window_bucket     TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_reminder_fire_island_time
    ON reminder_fire_log (island_id, fired_at DESC);

CREATE TABLE IF NOT EXISTS island_reminder_prefs (
    scope_id          TEXT PRIMARY KEY,
    enabled           INTEGER NOT NULL DEFAULT 1,
    quiet_start_min   INTEGER,
    quiet_end_min     INTEGER,
    updated_at        INTEGER NOT NULL
);
"#;

/// Schema v5 additions (local-only content-addressed media attachments and reference tracking).
/// Neither table ever enters E2EE sync blobs.
pub const SCHEMA_V5_DDL: &str = r#"
CREATE TABLE IF NOT EXISTS media_attachments (
    attachment_id  TEXT PRIMARY KEY,
    mime_type      TEXT NOT NULL,
    byte_size      INTEGER NOT NULL,
    thumb_bytes    INTEGER NOT NULL,
    width          INTEGER NOT NULL,
    height         INTEGER NOT NULL,
    rel_path       TEXT NOT NULL,
    thumb_path     TEXT NOT NULL,
    created_at     INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS attachment_refs (
    island_id      TEXT NOT NULL,
    entity         TEXT NOT NULL,
    record_id      TEXT NOT NULL,
    field_name     TEXT NOT NULL,
    attachment_id  TEXT NOT NULL REFERENCES media_attachments(attachment_id) ON DELETE CASCADE,
    created_at     INTEGER NOT NULL,
    PRIMARY KEY (island_id, entity, record_id, field_name)
);

CREATE INDEX IF NOT EXISTS idx_attachment_refs_att
    ON attachment_refs (attachment_id);
CREATE INDEX IF NOT EXISTS idx_attachment_refs_island
    ON attachment_refs (island_id);
"#;

/// Configure required SQLite pragmas (WAL, Foreign Keys, busy timeout), run base DDL, then migrate.
pub(crate) fn initialize_connection(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;",
    )?;
    conn.execute_batch(SCHEMA_DDL)?;
    migrate_to_v2(conn)?;
    migrate_to_v3(conn)?;
    migrate_to_v4(conn)?;
    migrate_to_v5(conn)?;
    migrate_to_v6(conn)?;
    migrate_to_v7(conn)?;
    migrate_to_v8(conn)?;
    migrate_to_v9(conn)?;
    Ok(())
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(names.iter().any(|n| n == column))
}

fn add_column_if_missing(conn: &Connection, table: &str, column: &str, decl: &str) -> Result<()> {
    if !column_exists(conn, table, column)? {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl};"))?;
    }
    Ok(())
}

/// Idempotent, backward-compatible migration `v1 -> v2` gated by `PRAGMA user_version`.
pub(crate) fn migrate_to_v2(conn: &Connection) -> Result<()> {
    const V2: i64 = 2;
    let version: i64 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
    if version >= V2 {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> Result<()> {
        add_column_if_missing(conn, "records", "deleted_hlc", "TEXT")?;
        conn.execute_batch(
            "UPDATE records SET deleted_hlc = hlc_ts WHERE deleted_at IS NOT NULL AND deleted_hlc IS NULL;",
        )?;

        add_column_if_missing(conn, "revisions", "hlc_ts", "TEXT")?;
        add_column_if_missing(conn, "revisions", "device_id", "TEXT")?;
        add_column_if_missing(conn, "revisions", "rollback_target_rev_id", "TEXT")?;
        conn.execute_batch(SCHEMA_V2_DDL)?;

        // Backfill revision metadata from the legacy `oplog` (`revision_commit` carries `rev_id`).
        conn.execute_batch(
            "UPDATE revisions
                SET hlc_ts = (
                    SELECT o.hlc_ts FROM oplog o
                    WHERE o.op_kind = 'revision_commit'
                      AND json_extract(o.payload_json, '$.rev_id') = revisions.rev_id
                    LIMIT 1)
              WHERE hlc_ts IS NULL;
             UPDATE revisions
                SET rollback_target_rev_id = (
                    SELECT json_extract(o.payload_json, '$.rollback_target_rev_id') FROM oplog o
                    WHERE o.op_kind = 'revision_commit'
                      AND json_extract(o.payload_json, '$.rev_id') = revisions.rev_id
                    LIMIT 1)
              WHERE rollback_target_rev_id IS NULL;",
        )?;
        // Residual rows (no oplog coverage) get a synthetic, strictly ordered legacy HLC.
        let orphans: Vec<(String, i64)> = {
            let mut stmt =
                conn.prepare("SELECT rev_id, created_at FROM revisions WHERE hlc_ts IS NULL")?;
            let rows = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            rows
        };
        for (rev_id, created_at) in orphans {
            conn.execute(
                "UPDATE revisions SET hlc_ts = ?1 WHERE rev_id = ?2",
                params![format!("{:016}-0000-legacy", created_at.max(0)), rev_id],
            )?;
        }
        let with_hlc: Vec<(String, String)> = {
            let mut stmt =
                conn.prepare("SELECT rev_id, hlc_ts FROM revisions WHERE device_id IS NULL")?;
            let rows = stmt
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            rows
        };
        for (rev_id, hlc_ts) in with_hlc {
            let node = HlcClock::parse(&hlc_ts)
                .map(|(_, _, node)| node.to_string())
                .unwrap_or_else(|| "legacy".to_string());
            conn.execute(
                "UPDATE revisions SET device_id = ?1 WHERE rev_id = ?2",
                params![node, rev_id],
            )?;
        }

        conn.execute_batch(&format!("PRAGMA user_version = {V2};"))?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT;")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// Idempotent, backward-compatible migration `v2 -> v3` gated by `PRAGMA user_version`.
/// Adds the independent `shaper_memories` table inside an atomic `BEGIN IMMEDIATE` transaction
/// without modifying any existing v1/v2 tables or columns.
pub(crate) fn migrate_to_v3(conn: &Connection) -> Result<()> {
    const V3: i64 = 3;
    let version: i64 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
    if version >= V3 {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> Result<()> {
        conn.execute_batch(SCHEMA_V3_DDL)?;
        conn.execute_batch(&format!("PRAGMA user_version = {V3};"))?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT;")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// Idempotent, backward-compatible migration `v3 -> v4` gated by `PRAGMA user_version`.
/// Adds local-only `cross_island_grants`, `reminder_fire_log`, and `island_reminder_prefs` tables
/// inside an atomic `BEGIN IMMEDIATE` transaction without modifying any existing v1/v2/v3 tables.
pub(crate) fn migrate_to_v4(conn: &Connection) -> Result<()> {
    const V4: i64 = 4;
    let version: i64 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
    if version >= V4 {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> Result<()> {
        conn.execute_batch(SCHEMA_V4_DDL)?;
        conn.execute_batch(&format!("PRAGMA user_version = {V4};"))?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT;")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// Idempotent, backward-compatible migration `v4 -> v5` gated by `PRAGMA user_version`.
/// Adds local-only `media_attachments` and `attachment_refs` tables plus `islands.sort_order`
/// inside an atomic `BEGIN IMMEDIATE` transaction without breaking any existing v1/v2/v3/v4 data.
pub(crate) fn migrate_to_v5(conn: &Connection) -> Result<()> {
    const V5: i64 = 5;
    let version: i64 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
    if version >= V5 {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> Result<()> {
        add_column_if_missing(conn, "islands", "sort_order", "INTEGER NOT NULL DEFAULT 0")?;
        // Preserve existing pre-v5 visual order (`updated_at DESC, island_id ASC`) as 0, 1, 2, ...
        let existing_ids: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT island_id FROM islands ORDER BY updated_at DESC, island_id ASC")?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            rows
        };
        for (idx, island_id) in existing_ids.iter().enumerate() {
            conn.execute(
                "UPDATE islands SET sort_order = ?1 WHERE island_id = ?2",
                params![idx as i64, island_id],
            )?;
        }

        conn.execute_batch(SCHEMA_V5_DDL)?;
        conn.execute_batch(&format!("PRAGMA user_version = {V5};"))?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT;")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// Idempotent, backward-compatible migration `v5 -> v6` gated by `PRAGMA user_version`.
/// Adds local-only `mcp_island_permissions`, `mcp_audit_log`, and `theme_packs` tables
/// inside an atomic `BEGIN IMMEDIATE` transaction without modifying any existing v1–v5 tables.
pub(crate) fn migrate_to_v6(conn: &Connection) -> Result<()> {
    const V6: i64 = 6;
    let version: i64 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
    if version >= V6 {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> Result<()> {
        conn.execute_batch(crate::local_v6::SCHEMA_V6_DDL)?;
        conn.execute_batch(&format!("PRAGMA user_version = {V6};"))?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT;")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// Idempotent, backward-compatible migration `v6 -> v7` gated by `PRAGMA user_version`.
/// Adds local-only `agent_sessions`, `agent_messages`, `agent_todos`, and `agent_one_shot_reminders`
/// tables inside an atomic `BEGIN IMMEDIATE` transaction without modifying any existing v1–v6 tables.
pub(crate) fn migrate_to_v7(conn: &Connection) -> Result<()> {
    const V7: i64 = 7;
    let version: i64 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
    if version >= V7 {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> Result<()> {
        conn.execute_batch(crate::local_v7::SCHEMA_V7_DDL)?;
        conn.execute_batch(&format!("PRAGMA user_version = {V7};"))?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT;")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// Idempotent, backward-compatible migration `v7 -> v8` gated by `PRAGMA user_version`.
/// Adds local-only `agent_routines`, `agent_routine_runs`, and `today_space_pins` tables
/// inside an atomic `BEGIN IMMEDIATE` transaction without modifying any existing v1–v7 tables.
pub(crate) fn migrate_to_v8(conn: &Connection) -> Result<()> {
    const V8: i64 = 8;
    let version: i64 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
    if version >= V8 {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> Result<()> {
        conn.execute_batch(crate::local_v8::SCHEMA_V8_DDL)?;
        conn.execute_batch(&format!("PRAGMA user_version = {V8};"))?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT;")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// Idempotent, backward-compatible migration `v8 -> v9` gated by `PRAGMA user_version`.
/// Adds local-only `mcp_panel_requests` table inside an atomic `BEGIN IMMEDIATE` transaction
/// without modifying any existing v1–v8 tables.
pub(crate) fn migrate_to_v9(conn: &Connection) -> Result<()> {
    const V9: i64 = 9;
    let version: i64 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;
    if version >= V9 {
        return Ok(());
    }

    conn.execute_batch("BEGIN IMMEDIATE;")?;
    let result = (|| -> Result<()> {
        conn.execute_batch(crate::local_v9::SCHEMA_V9_DDL)?;
        conn.execute_batch(&format!("PRAGMA user_version = {V9};"))?;
        Ok(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT;")?;
            Ok(())
        }
        Err(err) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(err)
        }
    }
}

/// Configure foreign keys on a freshly cloned in-memory database (schema already cloned by Backup).
pub(crate) fn configure_cloned_memory_connection(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_chain_advances_user_version_step_by_step_v1_v2_v3_v4_v5() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        conn.execute_batch(SCHEMA_DDL).unwrap();

        let ver = |c: &Connection| -> i64 {
            c.query_row("PRAGMA user_version;", [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(ver(&conn), 0);

        migrate_to_v2(&conn).unwrap();
        assert_eq!(ver(&conn), 2);

        migrate_to_v3(&conn).unwrap();
        assert_eq!(
            ver(&conn),
            3,
            "migrate_to_v3 must write fixed V3=3, not SCHEMA_VERSION"
        );

        migrate_to_v4(&conn).unwrap();
        assert_eq!(
            ver(&conn),
            4,
            "migrate_to_v4 must write fixed V4=4, not SCHEMA_VERSION"
        );

        migrate_to_v5(&conn).unwrap();
        assert_eq!(
            ver(&conn),
            5,
            "migrate_to_v5 must write fixed V5=5, not SCHEMA_VERSION"
        );

        migrate_to_v6(&conn).unwrap();
        assert_eq!(
            ver(&conn),
            6,
            "migrate_to_v6 must write fixed V6=6, not SCHEMA_VERSION"
        );

        migrate_to_v7(&conn).unwrap();
        assert_eq!(ver(&conn), 7);

        migrate_to_v8(&conn).unwrap();
        assert_eq!(ver(&conn), 8);

        migrate_to_v9(&conn).unwrap();
        assert_eq!(ver(&conn), 9);
        assert_eq!(SCHEMA_VERSION, 9);

        // Verify foreign key integrity.
        let fk_issues: i64 = conn
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check;", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(fk_issues, 0);

        // Re-running all migrations is idempotent.
        migrate_to_v2(&conn).unwrap();
        migrate_to_v3(&conn).unwrap();
        migrate_to_v4(&conn).unwrap();
        migrate_to_v5(&conn).unwrap();
        migrate_to_v6(&conn).unwrap();
        migrate_to_v7(&conn).unwrap();
        migrate_to_v8(&conn).unwrap();
        migrate_to_v9(&conn).unwrap();
        assert_eq!(ver(&conn), 9);
    }
}
