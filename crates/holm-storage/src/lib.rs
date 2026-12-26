mod attachments_v5;
mod error;
mod export;
mod hlc;
mod local_v4;
mod local_v6;
mod local_v7;
mod local_v8;
mod local_v9;
mod memory;
mod records;
mod revisions;
mod schema;
mod seed;
mod sync;
mod types;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::backup::Backup;
use rusqlite::{Connection, OpenFlags, OptionalExtension};

pub use attachments_v5::{
    attachment_rel_paths, compute_attachment_id, is_valid_attachment_id,
    resolve_safe_attachment_path, sniff_allowed_image_mime, unlink_safe_paths, write_file_atomic,
    AttachmentGcReport, DeleteIslandOutcome, MediaAttachmentMeta, ATTACHMENT_GC_GRACE_MS,
    MAX_MAIN_IMAGE_BYTES, MAX_RAW_ATTACHMENT_BYTES, MAX_THUMB_IMAGE_BYTES, STALE_TMP_FILE_AGE_MS,
};
pub use error::{Result, StorageError};
pub use hlc::{compare_hlc, HlcClock, SEED_HLC};
pub use local_v4::{
    CrossIslandCapability, CrossIslandGrant, IslandReminderPrefs, ReminderFireLogEntry,
    GLOBAL_REMINDER_SCOPE_ID,
};
pub use local_v6::{
    McpAuditLogEntry, McpIslandPermission, NewMcpAuditLogEntry, StoredThemePack,
    MAX_MCP_AUDIT_LOG_ROWS, SCHEMA_V6_DDL,
};
pub use local_v7::{
    AgentMessageRow, AgentOneShotReminderRow, AgentSessionRow, AgentTodoRow, NewAgentMessage,
    MAX_AGENT_SESSIONS_PER_SCOPE, MAX_AGENT_UI_META_BYTES, SCHEMA_V7_DDL,
};
pub use local_v8::{
    validate_routine_widget_json, AgentRoutineRow, AgentRoutineRunRow, NewAgentRoutineRun,
    TodaySpacePinRow, UpsertAgentRoutine, MAX_ROUTINE_WIDGET_JSON_BYTES, SCHEMA_V8_DDL,
};
pub use local_v9::{
    McpPanelRequestRow, NewMcpPanelRequest, MAX_MCP_PANEL_PAYLOAD_BYTES,
    MAX_MCP_PANEL_RESPONSE_BYTES, MAX_PENDING_MCP_PANEL_REQUESTS, MAX_RESOLVED_MCP_PANEL_REQUESTS,
    MCP_PANEL_QUEUE_FULL_PREFIX, SCHEMA_V9_DDL,
};
pub use memory::{
    validate_memory_input, MemoryCategory, MemorySyncTx, ShaperMemory, GLOBAL_PREFS_ISLAND_ID,
    MAX_MEMORY_CONTENT_CHARS, MAX_MEMORY_KEY_SLUG_CHARS, META_MEMORY_SYNC_V2_RESCAN_DONE,
};
pub use records::{BatchMutationOp, BatchMutationOutcome, BatchMutationUndoEntry};
pub use schema::{
    SCHEMA_DDL, SCHEMA_V2_DDL, SCHEMA_V3_DDL, SCHEMA_V4_DDL, SCHEMA_V5_DDL, SCHEMA_VERSION,
};
pub use seed::{deterministic_seed_ids, SeedIds};
pub use sync::{
    blob_status, branch_status, DownloadedBlob, PendingOp, RevisionBranch, RevisionMeta,
    SyncRecord, SyncTx,
};
pub use types::{
    op_kind, IndexSlotBinding, IslandExport, IslandRow, OplogEntry, RecordFilter, RevisionRow,
    StoredRecord,
};

use hlc::MonotonicUlid;
use schema::{configure_cloned_memory_connection, initialize_connection};

pub(crate) struct StorageInner {
    pub(crate) conn: Connection,
    pub(crate) clock: HlcClock,
    pub(crate) ulid: MonotonicUlid,
}

/// Thread-safe (`Send + Sync`) SQLite WAL hybrid storage engine for Holm.
pub struct HolmStorage {
    inner: Mutex<StorageInner>,
    attachments_root: Option<PathBuf>,
}

impl HolmStorage {
    /// Open or create a file-backed Holm SQLite database in WAL mode. Reuses the persisted
    /// `device_id` of an existing database (or generates and persists a random one).
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        Self::open_with_node_id(path, None)
    }

    /// Open or create a file-backed Holm SQLite database with an explicit HLC `node_id`.
    pub fn open_with_node_id<P: AsRef<Path>>(path: P, node_id: Option<&str>) -> Result<Self> {
        let p = path.as_ref();
        let conn = Connection::open(p)?;
        // `rel_path` values in `media_attachments` already begin with `"attachments/"`,
        // so store the database parent directory (base dir) rather than `parent/attachments`
        // to avoid double-prefixing `attachments/attachments/...`.
        let default_base_dir = p.parent().and_then(|parent| {
            if parent.as_os_str().is_empty() {
                None
            } else {
                Some(parent.to_path_buf())
            }
        });
        let mut storage = Self::from_connection(conn, node_id)?;
        storage.attachments_root = default_base_dir;
        Ok(storage)
    }

    /// Returns the base directory containing the SQLite database and sibling `attachments/`
    /// folder for file-backed databases, if any. Relative attachment paths already start with
    /// `"attachments/"`.
    pub fn attachments_root(&self) -> Option<&Path> {
        self.attachments_root.as_deref()
    }

    /// Open a fresh in-memory Holm SQLite database (ideal for tests and ephemeral sandboxes).
    pub fn open_in_memory() -> Result<Self> {
        Self::open_in_memory_with_node_id(None)
    }

    /// Open a fresh in-memory Holm SQLite database with an explicit HLC `node_id`.
    pub fn open_in_memory_with_node_id(node_id: Option<&str>) -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::from_connection(conn, node_id)
    }

    /// Open an existing file-backed Holm SQLite database in strict read-only mode
    /// (`SQLITE_OPEN_READ_ONLY`, `PRAGMA query_only = ON`, `busy_timeout = 5000`).
    /// Never runs DDL, migrations, or writes to `sync_meta` (for `holm-cli` read-only tools).
    pub fn open_read_only<P: AsRef<Path>>(path: P) -> Result<Self> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA query_only = ON;",
        )?;
        let device_id = read_device_id_if_present(&conn)?.unwrap_or_else(|| "readonly".to_string());
        let mut clock = HlcClock::new(device_id);
        seed_clock_from_existing_tables(&conn, &mut clock)?;
        Ok(Self {
            inner: Mutex::new(StorageInner {
                conn,
                clock,
                ulid: MonotonicUlid::default(),
            }),
            attachments_root: None,
        })
    }

    fn from_connection(conn: Connection, node_id: Option<&str>) -> Result<Self> {
        initialize_connection(&conn)?;
        let device_id = resolve_and_persist_device_id(&conn, node_id)?;
        let mut clock = HlcClock::new(device_id);
        seed_clock_from_db(&conn, &mut clock)?;
        Ok(Self {
            inner: Mutex::new(StorageInner {
                conn,
                clock,
                ulid: MonotonicUlid::default(),
            }),
            attachments_root: None,
        })
    }

    pub(crate) fn lock_inner(&self) -> Result<MutexGuard<'_, StorageInner>> {
        self.inner.lock().map_err(|_| StorageError::LockPoisoned)
    }

    /// Query the active SQLite `journal_mode` pragma (e.g. `"wal"` for file DBs, `"memory"` for `:memory:`).
    pub fn journal_mode(&self) -> Result<String> {
        let inner = self.lock_inner()?;
        let mode: String = inner
            .conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))?;
        Ok(mode)
    }

    /// Check whether SQLite `foreign_keys` enforcement is currently enabled.
    pub fn foreign_keys_enabled(&self) -> Result<bool> {
        let inner = self.lock_inner()?;
        let enabled: i64 = inner
            .conn
            .query_row("PRAGMA foreign_keys;", [], |row| row.get(0))?;
        Ok(enabled != 0)
    }

    /// Gate 3 page-level shadow clone: copies the entire database via SQLite Online Backup API
    /// (`rusqlite::backup::Backup`) into a fresh, isolated `:memory:` `HolmStorage` instance.
    pub fn clone_to_memory(&self) -> Result<HolmStorage> {
        let inner = self.lock_inner()?;
        let mut dst_conn = Connection::open_in_memory()?;
        {
            let backup = Backup::new(&inner.conn, &mut dst_conn)?;
            backup.run_to_completion(100, Duration::ZERO, None)?;
        }
        configure_cloned_memory_connection(&dst_conn)?;
        Ok(HolmStorage {
            inner: Mutex::new(StorageInner {
                conn: dst_conn,
                clock: inner.clock.clone(),
                ulid: inner.ulid.clone(),
            }),
            attachments_root: None,
        })
    }

    /// Return the current node identifier used by this storage instance's HLC clock.
    pub fn node_id(&self) -> Result<String> {
        let inner = self.lock_inner()?;
        Ok(inner.clock.node_id().to_string())
    }
}

const META_LOCAL_DEVICE_ID: &str = "local_device_id";

/// Resolve the HLC `node_id` / sync `device_id`: explicit argument wins and is persisted; otherwise
/// the previously persisted one is reused; otherwise a random one is generated and persisted.
fn resolve_and_persist_device_id(conn: &Connection, node_id: Option<&str>) -> Result<String> {
    let explicit = node_id.map(str::trim).filter(|id| !id.is_empty());
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM sync_meta WHERE key = ?1",
            [META_LOCAL_DEVICE_ID],
            |row| row.get(0),
        )
        .optional()?;
    let device_id = match (explicit, stored) {
        (Some(id), _) => id.to_string(),
        (None, Some(id)) => id,
        (None, None) => HlcClock::default().node_id().to_string(),
    };
    conn.execute(
        "INSERT INTO sync_meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![META_LOCAL_DEVICE_ID, device_id],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO sync_device_state (device_id, last_push_seq, updated_at)
         VALUES (?1, 0, 0)",
        [&device_id],
    )?;
    Ok(device_id)
}

fn table_has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Ok(false);
    }
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(names.iter().any(|n| n == column))
}

fn read_device_id_if_present(conn: &Connection) -> Result<Option<String>> {
    if !table_has_column(conn, "sync_meta", "value")? {
        return Ok(None);
    }
    Ok(conn
        .query_row(
            "SELECT value FROM sync_meta WHERE key = ?1",
            [META_LOCAL_DEVICE_ID],
            |row| row.get(0),
        )
        .optional()?)
}

const HLC_CLOCK_SOURCES: &[(&str, &str)] = &[
    ("records", "hlc_ts"),
    ("records", "deleted_hlc"),
    ("oplog", "hlc_ts"),
    ("revisions", "hlc_ts"),
    ("sync_applied_ops", "hlc_ts"),
    ("sync_pending_ops", "hlc_ts"),
    ("shaper_memories", "hlc_ts"),
    ("shaper_memories", "deleted_hlc"),
];

/// Observe the maximum HLC of every table that carries one so cold-start ticks never go backwards.
fn seed_clock_from_db(conn: &Connection, clock: &mut HlcClock) -> Result<()> {
    for (table, column) in HLC_CLOCK_SOURCES {
        let max_hlc: Option<String> = conn
            .query_row(&format!("SELECT MAX({column}) FROM {table}"), [], |row| {
                row.get(0)
            })
            .optional()?
            .flatten();
        if let Some(hlc) = max_hlc {
            clock.observe(&hlc);
        }
    }
    Ok(())
}

/// Observe existing HLC columns only (safe on legacy v1/v2 databases opened read-only).
fn seed_clock_from_existing_tables(conn: &Connection, clock: &mut HlcClock) -> Result<()> {
    for (table, column) in HLC_CLOCK_SOURCES {
        if !table_has_column(conn, table, column)? {
            continue;
        }
        let max_hlc: Option<String> = conn
            .query_row(&format!("SELECT MAX({column}) FROM {table}"), [], |row| {
                row.get(0)
            })
            .optional()?
            .flatten();
        if let Some(hlc) = max_hlc {
            clock.observe(&hlc);
        }
    }
    Ok(())
}
