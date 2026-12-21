//! Local-only content-addressed media attachments (SQLite Schema v5) and delayed tombstone GC.
//!
//! Security & privacy invariants (Design v2 §2.3 & §3.2):
//! - `media_attachments` and `attachment_refs` are strictly local-only and never enter E2EE sync.
//! - `attachment_id` is strictly a 64-character lowercase ASCII hex SHA-256 digest (`^[a-f0-9]{64}$`).
//! - Only magic-byte-sniffed `image/jpeg`, `image/png`, and `image/webp` are accepted (never SVG/GIF/HTML).
//! - Every filesystem read/write/delete rejects symlinks and enforces canonical containment inside
//!   `attachments_root`.
//! - Writes are atomic: temp file -> `sync_all()` -> `rename` -> `INSERT OR IGNORE`.
//! - `soft_delete_record` retains `attachment_refs` and disk files so 4s Undo Toast, Time Machine
//!   rollback, and HLC conflict resurrection never lose photos. Only explicit delayed GC (after
//!   grace period) or `delete_island` (commit-then-unlink) removes files from disk.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Result, StorageError};
use crate::HolmStorage;

/// Maximum accepted raw input byte size before compression (12 MiB).
pub const MAX_RAW_ATTACHMENT_BYTES: usize = 12 * 1024 * 1024;
/// Maximum stored main image byte size (1.5 MiB).
pub const MAX_MAIN_IMAGE_BYTES: usize = 1_572_864;
/// Maximum stored JPEG thumbnail byte size (120 KiB).
pub const MAX_THUMB_IMAGE_BYTES: usize = 122_880;
/// Soft storage budget per island (200 MiB).
pub const MAX_ISLAND_MEDIA_BYTES: i64 = 200 * 1024 * 1024;
/// Soft global storage budget across all islands (1 GiB).
pub const MAX_GLOBAL_MEDIA_BYTES: i64 = 1024 * 1024 * 1024;
/// Default grace period before soft-deleted record attachments may be garbage-collected (7 days).
pub const ATTACHMENT_GC_GRACE_MS: i64 = 7 * 24 * 3600 * 1000;
/// Age threshold after which orphaned `*.tmp.*` staging files are swept (10 minutes).
pub const STALE_TMP_FILE_AGE_MS: i64 = 10 * 60 * 1000;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Metadata row stored in `media_attachments`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaAttachmentMeta {
    pub attachment_id: String,
    pub mime_type: String,
    pub byte_size: i64,
    pub thumb_bytes: i64,
    pub width: i64,
    pub height: i64,
    pub rel_path: String,
    pub thumb_path: String,
    pub created_at: i64,
}

/// Summary returned by [`HolmStorage::gc_orphan_attachments`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentGcReport {
    pub removed_refs: usize,
    pub removed_metadata: usize,
    pub removed_files: usize,
    pub removed_tmp_files: usize,
    pub skipped_paths: Vec<String>,
}

/// Disk usage summary for local-only media attachments.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaUsageSummary {
    pub total_bytes: i64,
    pub island_bytes: i64,
    pub attachment_count: i64,
    pub island_soft_limit_exceeded: bool,
    pub global_soft_limit_exceeded: bool,
}

/// Validates raw user-selected image bytes against the 12 MiB cap and magic-byte allowlist
/// before compression/storage. Rejects empty payloads, > 12 MiB inputs, SVG, GIF, HTML, and unknown formats.
#[allow(dead_code)] // Re-export via holm-storage/src/lib.rs during Integrator wiring.
pub fn validate_raw_attachment_bytes(bytes: &[u8]) -> Result<(&'static str, &'static str)> {
    if bytes.is_empty() || bytes.len() > MAX_RAW_ATTACHMENT_BYTES {
        return Err(StorageError::InvalidArgument(format!(
            "raw attachment size {} out of bounds (1..={MAX_RAW_ATTACHMENT_BYTES})",
            bytes.len()
        )));
    }
    sniff_allowed_image_mime(bytes).ok_or_else(|| {
        StorageError::InvalidArgument(
            "unsupported image format (only JPEG/PNG/WebP allowed)".to_string(),
        )
    })
}

/// Outcome returned by `delete_island_with_orphans` and `delete_island_rows_with_orphans`.
///
/// Callers holding `attachments_root` MUST unlink `orphan_paths` only **after** the SQLite
/// transaction has committed (via [`unlink_safe_paths`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteIslandOutcome {
    pub deleted: bool,
    pub orphan_paths: Vec<String>,
}

/// Strictly validates that `id` is a 64-character lowercase ASCII hex SHA-256 string.
#[must_use]
pub fn is_valid_attachment_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Computes the canonical lowercase hex SHA-256 attachment ID for raw bytes.
#[must_use]
pub fn compute_attachment_id(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Sniffs magic bytes for the strict allowed image MIME whitelist.
/// Returns `(mime_type, file_extension)`. Rejects SVG, GIF, HTML, and unknown formats.
#[must_use]
pub fn sniff_allowed_image_mime(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some(("image/jpeg", "jpg"));
    }
    if bytes.len() >= 8 && bytes[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(("image/png", "png"));
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(("image/webp", "webp"));
    }
    None
}

/// Builds canonical relative paths `("attachments/<h2>/<id>.<ext>", "attachments/<h2>/<id>.thumb.jpg")`.
pub fn attachment_rel_paths(attachment_id: &str, ext: &str) -> Result<(String, String)> {
    if !is_valid_attachment_id(attachment_id) {
        return Err(StorageError::InvalidArgument(
            "attachment_id must be 64 lowercase hex characters".to_string(),
        ));
    }
    if !matches!(ext, "jpg" | "png" | "webp") {
        return Err(StorageError::InvalidArgument(format!(
            "unsupported attachment extension: {ext}"
        )));
    }
    let shard = &attachment_id[..2];
    let main_rel = format!("attachments/{shard}/{attachment_id}.{ext}");
    let thumb_rel = format!("attachments/{shard}/{attachment_id}.thumb.jpg");
    Ok((main_rel, thumb_rel))
}

fn validate_rel_path_syntax(rel_path: &str) -> Result<()> {
    if rel_path.is_empty() || rel_path.contains('\\') || !rel_path.starts_with("attachments/") {
        return Err(StorageError::InvalidArgument(format!(
            "invalid attachment relative path: {rel_path}"
        )));
    }
    for comp in Path::new(rel_path).components() {
        match comp {
            Component::Normal(_) => {}
            _ => {
                return Err(StorageError::InvalidArgument(format!(
                    "attachment path must not contain traversal or root components: {rel_path}"
                )));
            }
        }
    }
    Ok(())
}

/// Resolves `rel_path` strictly within `attachments_root`, rejecting path traversal and symlinks.
pub fn resolve_safe_attachment_path(root: &Path, rel_path: &str) -> Result<PathBuf> {
    validate_rel_path_syntax(rel_path)?;
    if !root.exists() {
        fs::create_dir_all(root).map_err(|e| {
            StorageError::InvalidArgument(format!("failed to create attachments root: {e}"))
        })?;
    }
    let root_meta = fs::symlink_metadata(root).map_err(|e| {
        StorageError::InvalidArgument(format!("failed to stat attachments root: {e}"))
    })?;
    if root_meta.file_type().is_symlink() {
        return Err(StorageError::InvalidArgument(
            "attachments root must not be a symlink".to_string(),
        ));
    }
    let canonical_root = fs::canonicalize(root).map_err(|e| {
        StorageError::InvalidArgument(format!("failed to canonicalize attachments root: {e}"))
    })?;

    let mut cur = canonical_root.clone();
    let comps: Vec<Component<'_>> = Path::new(rel_path).components().collect();
    for (idx, comp) in comps.iter().enumerate() {
        let Component::Normal(seg) = comp else {
            return Err(StorageError::InvalidArgument(
                "invalid path component".to_string(),
            ));
        };
        cur.push(seg);
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err(StorageError::InvalidArgument(format!(
                    "refusing to traverse or operate on symlink: {rel_path}"
                )));
            }
            let is_last = idx + 1 == comps.len();
            if !is_last && !meta.is_dir() {
                return Err(StorageError::InvalidArgument(format!(
                    "expected directory along attachment path: {rel_path}"
                )));
            }
        }
    }

    if !cur.starts_with(&canonical_root) {
        return Err(StorageError::InvalidArgument(format!(
            "attachment path escapes root: {rel_path}"
        )));
    }
    Ok(cur)
}

/// Atomically writes `bytes` to `target` inside `root` (`tmp -> sync_all -> rename`), refusing symlinks.
pub fn write_file_atomic(root: &Path, rel_path: &str, bytes: &[u8]) -> Result<PathBuf> {
    let target = resolve_safe_attachment_path(root, rel_path)?;
    let parent = target.parent().ok_or_else(|| {
        StorageError::InvalidArgument("attachment target has no parent directory".to_string())
    })?;
    fs::create_dir_all(parent).map_err(|e| {
        StorageError::InvalidArgument(format!("failed to create attachment shard directory: {e}"))
    })?;
    // Re-verify parent containment and non-symlink after creation.
    let canonical_root = fs::canonicalize(root).map_err(|e| {
        StorageError::InvalidArgument(format!("failed to canonicalize attachments root: {e}"))
    })?;
    let parent_meta = fs::symlink_metadata(parent).map_err(|e| {
        StorageError::InvalidArgument(format!("failed to stat attachment shard directory: {e}"))
    })?;
    if parent_meta.file_type().is_symlink() {
        return Err(StorageError::InvalidArgument(
            "attachment shard directory must not be a symlink".to_string(),
        ));
    }
    let canonical_parent = fs::canonicalize(parent).map_err(|e| {
        StorageError::InvalidArgument(format!("failed to canonicalize shard directory: {e}"))
    })?;
    if !canonical_parent.starts_with(&canonical_root) {
        return Err(StorageError::InvalidArgument(
            "attachment shard directory escapes root".to_string(),
        ));
    }

    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| StorageError::InvalidArgument("invalid target file name".to_string()))?;
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = canonical_parent.join(format!("{file_name}.tmp.{}.{seq}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp_path, &target)?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(StorageError::InvalidArgument(format!(
            "failed to atomically write attachment: {err}"
        )));
    }
    Ok(target)
}

/// Safely unlinks a list of relative attachment paths after a DB transaction commits.
/// Rejects symlinks and path escapes; returns any paths that failed or were skipped.
#[must_use]
pub fn unlink_safe_paths(root: &Path, rel_paths: &[String]) -> Vec<String> {
    let mut skipped = Vec::new();
    for rel in rel_paths {
        match resolve_safe_attachment_path(root, rel) {
            Ok(path) => match fs::symlink_metadata(&path) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    skipped.push(rel.clone());
                }
                Ok(meta) if meta.is_file() => {
                    if fs::remove_file(&path).is_err() {
                        skipped.push(rel.clone());
                    }
                }
                Ok(_) => skipped.push(rel.clone()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => skipped.push(rel.clone()),
            },
            Err(_) => skipped.push(rel.clone()),
        }
    }
    skipped
}

/// Extracts every standalone 64-character hex attachment digest (lowercased) from `text`.
pub(crate) fn extract_hex64_attachment_ids(
    text: &str,
    out: &mut std::collections::HashSet<String>,
) {
    for tok in text.split(|c: char| !c.is_ascii_hexdigit()) {
        if tok.len() == 64 && tok.bytes().all(|b| b.is_ascii_hexdigit()) {
            out.insert(tok.to_ascii_lowercase());
        }
    }
}

/// Collects all 64-hex attachment IDs referenced inside an island's stored `revisions.ir_json`.
/// Must be called **before** `DELETE FROM revisions WHERE island_id = ?1`.
pub(crate) fn collect_island_ir_attachment_ids_conn(
    conn: &Connection,
    island_id: &str,
) -> Result<Vec<String>> {
    let mut ids = std::collections::HashSet::new();
    let mut stmt = conn.prepare(
        "SELECT r.ir_json
         FROM revisions r
         WHERE r.island_id = ?1",
    )?;
    let rows = stmt.query_map(params![island_id], |row| row.get::<_, String>(0))?;
    for row in rows {
        let ir_json = row?;
        extract_hex64_attachment_ids(&ir_json, &mut ids);
    }
    Ok(ids.into_iter().collect())
}

/// Collects all 64-hex attachment IDs referenced inside the current HEAD `revisions.ir_json`
/// of every surviving island (optionally excluding `exclude_island_id`).
pub(crate) fn collect_active_ir_attachment_ids_conn(
    conn: &Connection,
    exclude_island_id: Option<&str>,
) -> Result<std::collections::HashSet<String>> {
    let mut ids = std::collections::HashSet::new();
    let mut stmt = conn.prepare(
        "SELECT r.ir_json
         FROM islands i
         JOIN revisions r ON r.rev_id = i.head_rev_id
         WHERE (?1 IS NULL OR i.island_id != ?1)",
    )?;
    let rows = stmt.query_map(params![exclude_island_id], |row| row.get::<_, String>(0))?;
    for row in rows {
        let ir_json = row?;
        extract_hex64_attachment_ids(&ir_json, &mut ids);
    }
    Ok(ids)
}

/// Removes `attachment_refs` owned by `island_id` and deletes any `media_attachments` rows that
/// become unreferenced (checking both `attachment_refs` AND surviving islands' `revisions.ir_json`).
/// Must be executed inside the same SQLite transaction as `DELETE FROM islands`.
///
/// `ir_candidates` must be collected via [`collect_island_ir_attachment_ids_conn`] before
/// `DELETE FROM revisions WHERE island_id = ?1`.
///
/// Returns relative file paths to be unlinked **after** the transaction commits.
pub(crate) fn collect_and_delete_island_attachments_conn(
    conn: &Connection,
    island_id: &str,
    ir_candidates: &[String],
) -> Result<Vec<String>> {
    let mut candidate_set: std::collections::HashSet<String> = {
        let mut stmt = conn
            .prepare("SELECT DISTINCT attachment_id FROM attachment_refs WHERE island_id = ?1")?;
        let rows = stmt
            .query_map(params![island_id], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows.into_iter().collect()
    };
    for id in ir_candidates {
        candidate_set.insert(id.clone());
    }

    if candidate_set.is_empty() {
        return Ok(Vec::new());
    }

    conn.execute(
        "DELETE FROM attachment_refs WHERE island_id = ?1",
        params![island_id],
    )?;

    let surviving_ir_ids = collect_active_ir_attachment_ids_conn(conn, Some(island_id))?;
    let surviving_agent_ids =
        crate::local_v7::collect_active_agent_message_attachment_ids_conn(conn, Some(island_id))?;

    let mut orphan_paths = Vec::new();
    for att_id in candidate_set {
        let still_ref_in_records: bool = conn
            .query_row(
                "SELECT 1 FROM attachment_refs WHERE attachment_id = ?1 LIMIT 1",
                params![&att_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        let lower_id = att_id.to_ascii_lowercase();
        let still_ref_in_ir = surviving_ir_ids.contains(&lower_id);
        let still_ref_in_agent = surviving_agent_ids.contains(&lower_id);
        if !still_ref_in_records && !still_ref_in_ir && !still_ref_in_agent {
            if let Some((rel_path, thumb_path)) = conn
                .query_row(
                    "SELECT rel_path, thumb_path FROM media_attachments WHERE attachment_id = ?1",
                    params![&att_id],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                )
                .optional()?
            {
                orphan_paths.push(rel_path);
                orphan_paths.push(thumb_path);
                conn.execute(
                    "DELETE FROM media_attachments WHERE attachment_id = ?1",
                    params![&att_id],
                )?;
            }
        }
    }
    Ok(orphan_paths)
}

fn map_media_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MediaAttachmentMeta> {
    Ok(MediaAttachmentMeta {
        attachment_id: row.get(0)?,
        mime_type: row.get(1)?,
        byte_size: row.get(2)?,
        thumb_bytes: row.get(3)?,
        width: row.get(4)?,
        height: row.get(5)?,
        rel_path: row.get(6)?,
        thumb_path: row.get(7)?,
        created_at: row.get(8)?,
    })
}

fn sweep_stale_tmp_files(root: &Path, now_ms: i64) -> usize {
    let base = root.join("attachments");
    if !base.is_dir() {
        return 0;
    }
    if let Ok(meta) = fs::symlink_metadata(&base) {
        if meta.file_type().is_symlink() {
            return 0;
        }
    }
    let mut removed = 0;
    let Ok(shards) = fs::read_dir(&base) else {
        return 0;
    };
    for shard in shards.flatten() {
        let shard_path = shard.path();
        let Ok(shard_meta) = fs::symlink_metadata(&shard_path) else {
            continue;
        };
        if shard_meta.file_type().is_symlink() || !shard_meta.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&shard_path) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.contains(".tmp.") {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            let modified_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or_else(|| {
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0)
                });
            if now_ms.saturating_sub(modified_ms) >= STALE_TMP_FILE_AGE_MS
                && fs::remove_file(&path).is_ok()
            {
                removed += 1;
            }
        }
    }
    removed
}

impl HolmStorage {
    /// Atomically validates, writes to disk (`tmp -> fsync -> rename`), and indexes a local media
    /// attachment in `media_attachments`.
    #[allow(clippy::too_many_arguments)]
    pub fn store_media_attachment_files(
        &self,
        root: &Path,
        main_bytes: &[u8],
        thumb_bytes: &[u8],
        width: u32,
        height: u32,
        now_ms: i64,
    ) -> Result<MediaAttachmentMeta> {
        if main_bytes.is_empty() || main_bytes.len() > MAX_MAIN_IMAGE_BYTES {
            return Err(StorageError::InvalidArgument(format!(
                "main attachment size {} out of bounds (1..={MAX_MAIN_IMAGE_BYTES})",
                main_bytes.len()
            )));
        }
        if thumb_bytes.is_empty() || thumb_bytes.len() > MAX_THUMB_IMAGE_BYTES {
            return Err(StorageError::InvalidArgument(format!(
                "thumbnail size {} out of bounds (1..={MAX_THUMB_IMAGE_BYTES})",
                thumb_bytes.len()
            )));
        }
        let (mime_type, ext) = sniff_allowed_image_mime(main_bytes).ok_or_else(|| {
            StorageError::InvalidArgument(
                "unsupported main attachment format (only JPEG/PNG/WebP allowed)".to_string(),
            )
        })?;
        let Some(("image/jpeg", _)) = sniff_allowed_image_mime(thumb_bytes) else {
            return Err(StorageError::InvalidArgument(
                "thumbnail must be a valid JPEG image".to_string(),
            ));
        };

        let attachment_id = compute_attachment_id(main_bytes);
        let (rel_path, thumb_path) = attachment_rel_paths(&attachment_id, ext)?;

        write_file_atomic(root, &rel_path, main_bytes)?;
        write_file_atomic(root, &thumb_path, thumb_bytes)?;

        let meta = MediaAttachmentMeta {
            attachment_id,
            mime_type: mime_type.to_string(),
            byte_size: main_bytes.len() as i64,
            thumb_bytes: thumb_bytes.len() as i64,
            width: i64::from(width),
            height: i64::from(height),
            rel_path,
            thumb_path,
            created_at: now_ms,
        };
        self.upsert_media_attachment(&meta)?;
        Ok(meta)
    }

    /// Inserts or ignores a `media_attachments` metadata row.
    pub fn upsert_media_attachment(&self, meta: &MediaAttachmentMeta) -> Result<()> {
        if !is_valid_attachment_id(&meta.attachment_id) {
            return Err(StorageError::InvalidArgument(
                "attachment_id must be 64 lowercase hex characters".to_string(),
            ));
        }
        validate_rel_path_syntax(&meta.rel_path)?;
        validate_rel_path_syntax(&meta.thumb_path)?;
        let inner = self.lock_inner()?;
        inner.conn.execute(
            "INSERT OR IGNORE INTO media_attachments
             (attachment_id, mime_type, byte_size, thumb_bytes, width, height, rel_path, thumb_path, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                meta.attachment_id,
                meta.mime_type,
                meta.byte_size,
                meta.thumb_bytes,
                meta.width,
                meta.height,
                meta.rel_path,
                meta.thumb_path,
                meta.created_at,
            ],
        )?;
        Ok(())
    }

    /// Looks up a single `media_attachments` row by validated 64-hex `attachment_id`.
    pub fn get_media_attachment(&self, attachment_id: &str) -> Result<Option<MediaAttachmentMeta>> {
        if !is_valid_attachment_id(attachment_id) {
            return Err(StorageError::InvalidArgument(
                "attachment_id must be 64 lowercase hex characters".to_string(),
            ));
        }
        let inner = self.lock_inner()?;
        let row = inner
            .conn
            .query_row(
                "SELECT attachment_id, mime_type, byte_size, thumb_bytes, width, height, rel_path, thumb_path, created_at
                 FROM media_attachments WHERE attachment_id = ?1",
                params![attachment_id],
                map_media_row,
            )
            .optional()?;
        Ok(row)
    }

    /// Safely resolves the on-disk path for an attachment (or its thumbnail), refusing symlinks.
    pub fn resolve_media_attachment_path(
        &self,
        root: &Path,
        attachment_id: &str,
        thumb: bool,
    ) -> Result<Option<PathBuf>> {
        let Some(meta) = self.get_media_attachment(attachment_id)? else {
            return Ok(None);
        };
        let rel = if thumb {
            &meta.thumb_path
        } else {
            &meta.rel_path
        };
        let path = resolve_safe_attachment_path(root, rel)?;
        if path.is_file() {
            Ok(Some(path))
        } else {
            Ok(None)
        }
    }

    /// Binds a record field to an indexed `attachment_id` in `attachment_refs`.
    pub fn bind_attachment_ref(
        &self,
        island_id: &str,
        entity: &str,
        record_id: &str,
        field_name: &str,
        attachment_id: &str,
        now_ms: i64,
    ) -> Result<()> {
        if !is_valid_attachment_id(attachment_id) {
            return Err(StorageError::InvalidArgument(
                "attachment_id must be 64 lowercase hex characters".to_string(),
            ));
        }
        let inner = self.lock_inner()?;
        inner.conn.execute(
            "INSERT INTO attachment_refs
             (island_id, entity, record_id, field_name, attachment_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(island_id, entity, record_id, field_name)
             DO UPDATE SET attachment_id = excluded.attachment_id, created_at = excluded.created_at",
            params![island_id, entity, record_id, field_name, attachment_id, now_ms],
        )?;
        Ok(())
    }

    /// Lists `(field_name, attachment_id)` pairs bound to a specific record.
    pub fn list_attachment_refs_for_record(
        &self,
        island_id: &str,
        entity: &str,
        record_id: &str,
    ) -> Result<Vec<(String, String)>> {
        let inner = self.lock_inner()?;
        let mut stmt = inner.conn.prepare(
            "SELECT field_name, attachment_id FROM attachment_refs
             WHERE island_id = ?1 AND entity = ?2 AND record_id = ?3
             ORDER BY field_name ASC",
        )?;
        let rows = stmt
            .query_map(params![island_id, entity, record_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Delayed tombstone GC for local media attachments.
    ///
    /// Preserves:
    /// - Any attachment referenced by an active record (`deleted_at IS NULL`).
    /// - Any attachment referenced by a soft-deleted record within `grace_ms` (supports 4s Undo
    ///   Toast, Time Machine rollback, and HLC conflict resurrection).
    /// - Any newly created unreferenced `media_attachments` row within `grace_ms` (avoids racing
    ///   in-flight uploads before `bind_attachment_ref`).
    ///
    /// Unlinks orphan files strictly **after** committing the SQLite transaction.
    pub fn gc_orphan_attachments(
        &self,
        root: &Path,
        now_ms: i64,
        grace_ms: i64,
    ) -> Result<AttachmentGcReport> {
        let cutoff_ms = now_ms.saturating_sub(grace_ms.max(0));
        let (removed_refs, removed_metadata, orphan_paths) = {
            let mut inner = self.lock_inner()?;
            let tx = inner.conn.transaction()?;

            // 1. Delete refs whose owning record is soft-deleted past grace period, OR physically missing
            //    and the ref itself is older than grace period.
            let removed_refs = tx.execute(
                "DELETE FROM attachment_refs
                 WHERE EXISTS (
                     SELECT 1 FROM records r
                     WHERE r.island_id = attachment_refs.island_id
                       AND r.entity = attachment_refs.entity
                       AND r.record_id = attachment_refs.record_id
                       AND r.deleted_at IS NOT NULL
                       AND r.deleted_at <= ?1
                 )
                 OR (
                     NOT EXISTS (
                         SELECT 1 FROM records r
                         WHERE r.island_id = attachment_refs.island_id
                           AND r.entity = attachment_refs.entity
                           AND r.record_id = attachment_refs.record_id
                     )
                     AND attachment_refs.created_at <= ?1
                 )",
                params![cutoff_ms],
            )?;

            // 2. Collect and delete unreferenced media_attachments older than cutoff_ms,
            //    preserving any attachment referenced by `attachment_refs`, any surviving
            //    island's current HEAD `revisions.ir_json`, or any active `agent_messages.ui_meta_json`.
            let active_ir_ids = collect_active_ir_attachment_ids_conn(&tx, None)?;
            let active_agent_ids =
                crate::local_v7::collect_active_agent_message_attachment_ids_conn(&tx, None)?;
            let orphans: Vec<(String, String, String)> = {
                let mut stmt = tx.prepare(
                    "SELECT m.attachment_id, m.rel_path, m.thumb_path
                     FROM media_attachments m
                     WHERE m.created_at <= ?1
                       AND NOT EXISTS (
                           SELECT 1 FROM attachment_refs a
                           WHERE a.attachment_id = m.attachment_id
                       )",
                )?;
                let rows = stmt
                    .query_map(params![cutoff_ms], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    })?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                rows.into_iter()
                    .filter(|(att_id, _, _)| {
                        let lower = att_id.to_ascii_lowercase();
                        !active_ir_ids.contains(&lower) && !active_agent_ids.contains(&lower)
                    })
                    .collect()
            };

            let mut paths = Vec::with_capacity(orphans.len() * 2);
            for (att_id, rel_path, thumb_path) in &orphans {
                tx.execute(
                    "DELETE FROM media_attachments WHERE attachment_id = ?1",
                    params![att_id],
                )?;
                paths.push(rel_path.clone());
                paths.push(thumb_path.clone());
            }

            tx.commit()?;
            (removed_refs, orphans.len(), paths)
        };

        // 3. Unlink files strictly after SQLite commit.
        let skipped_paths = unlink_safe_paths(root, &orphan_paths);
        let removed_files = orphan_paths.len().saturating_sub(skipped_paths.len());
        let removed_tmp_files = sweep_stale_tmp_files(root, now_ms);

        Ok(AttachmentGcReport {
            removed_refs,
            removed_metadata,
            removed_files,
            removed_tmp_files,
            skipped_paths,
        })
    }

    /// Collects all distinct 64-hex attachment IDs referenced by an island's `attachment_refs`
    /// and its current HEAD `revisions.ir_json`, sorted deterministically.
    pub fn list_island_attachment_ids(&self, island_id: &str) -> Result<Vec<String>> {
        let inner = self.lock_inner()?;
        let mut ids = std::collections::BTreeSet::new();
        {
            let mut stmt = inner.conn.prepare(
                "SELECT DISTINCT attachment_id FROM attachment_refs WHERE island_id = ?1",
            )?;
            let rows = stmt.query_map(params![island_id], |row| row.get::<_, String>(0))?;
            for row in rows {
                let id = row?;
                if is_valid_attachment_id(&id) {
                    ids.insert(id);
                }
            }
        }
        if let Some(ir_json) = inner
            .conn
            .query_row(
                "SELECT r.ir_json
                 FROM islands i
                 JOIN revisions r ON r.rev_id = i.head_rev_id
                 WHERE i.island_id = ?1",
                params![island_id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            let mut ir_ids = std::collections::HashSet::new();
            extract_hex64_attachment_ids(&ir_json, &mut ir_ids);
            ids.extend(ir_ids);
        }
        Ok(ids.into_iter().collect())
    }

    /// Reads verified attachment bytes (main image or JPEG thumbnail) from `root`, rejecting
    /// invalid IDs, symlinks, canonical path escapes, and oversized files.
    pub fn read_media_attachment_bytes(
        &self,
        root: &Path,
        attachment_id: &str,
        thumb: bool,
    ) -> Result<Option<(Vec<u8>, String)>> {
        let Some(meta) = self.get_media_attachment(attachment_id)? else {
            return Ok(None);
        };
        let rel = if thumb {
            &meta.thumb_path
        } else {
            &meta.rel_path
        };
        let max_bytes = if thumb {
            MAX_THUMB_IMAGE_BYTES
        } else {
            MAX_MAIN_IMAGE_BYTES
        };
        let path = resolve_safe_attachment_path(root, rel)?;
        let file_meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(StorageError::InvalidArgument(format!(
                    "failed to stat attachment file: {e}"
                )));
            }
        };
        if file_meta.file_type().is_symlink() || !file_meta.is_file() {
            return Err(StorageError::InvalidArgument(
                "attachment target must be a regular non-symlink file".to_string(),
            ));
        }
        if file_meta.len() > max_bytes as u64 {
            return Err(StorageError::InvalidArgument(format!(
                "attachment file size {} exceeds limit {max_bytes}",
                file_meta.len()
            )));
        }
        let bytes = fs::read(&path).map_err(|e| {
            StorageError::InvalidArgument(format!("failed to read attachment file: {e}"))
        })?;
        let mime = if thumb {
            "image/jpeg".to_string()
        } else {
            meta.mime_type
        };
        Ok(Some((bytes, mime)))
    }

    /// Alias for [`Self::gc_orphan_attachments`] matching the WS-D FFI surface.
    pub fn gc_expired_attachments(
        &self,
        root: &Path,
        now_ms: i64,
        grace_ms: i64,
    ) -> Result<AttachmentGcReport> {
        self.gc_orphan_attachments(root, now_ms, grace_ms)
    }

    /// Computes total local media disk usage (main + thumbnail bytes) and soft-limit status.
    pub fn get_media_usage(&self, island_id: Option<&str>) -> Result<MediaUsageSummary> {
        let inner = self.lock_inner()?;
        let (total_bytes, attachment_count): (i64, i64) = inner.conn.query_row(
            "SELECT COALESCE(SUM(byte_size + thumb_bytes), 0), COUNT(*) FROM media_attachments",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let island_bytes: i64 = if let Some(iid) = island_id {
            inner.conn.query_row(
                "SELECT COALESCE(SUM(m.byte_size + m.thumb_bytes), 0)
                 FROM media_attachments m
                 WHERE m.attachment_id IN (
                     SELECT DISTINCT attachment_id FROM attachment_refs WHERE island_id = ?1
                 )",
                params![iid],
                |r| r.get(0),
            )?
        } else {
            0
        };
        Ok(MediaUsageSummary {
            total_bytes,
            island_bytes,
            attachment_count,
            island_soft_limit_exceeded: island_bytes > MAX_ISLAND_MEDIA_BYTES,
            global_soft_limit_exceeded: total_bytes > MAX_GLOBAL_MEDIA_BYTES,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_JPEG: &[u8] = &[
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01,
    ];
    const SAMPLE_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
    ];

    fn make_temp_root(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("holm_att_v5_{label}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn raw_validation_enforces_size_and_magic_bytes() {
        assert!(validate_raw_attachment_bytes(&[]).is_err());
        assert_eq!(
            validate_raw_attachment_bytes(SAMPLE_JPEG).unwrap(),
            ("image/jpeg", "jpg")
        );
        assert_eq!(
            validate_raw_attachment_bytes(SAMPLE_PNG).unwrap(),
            ("image/png", "png")
        );
        assert!(validate_raw_attachment_bytes(b"<svg></svg>").is_err());
        assert!(validate_raw_attachment_bytes(b"GIF89a\x01\x00").is_err());
        let oversized = vec![0xFFu8; MAX_RAW_ATTACHMENT_BYTES + 1];
        assert!(validate_raw_attachment_bytes(&oversized).is_err());
    }

    #[test]
    fn read_media_attachment_bytes_and_usage_summary_work() {
        let root = make_temp_root("read_usage");
        let storage = HolmStorage::open_in_memory().unwrap();
        storage
            .create_island("isl_media", "Media", "{}", "init", 100)
            .unwrap();

        let meta = storage
            .store_media_attachment_files(&root, SAMPLE_PNG, SAMPLE_JPEG, 640, 480, 1_000)
            .unwrap();
        storage
            .bind_attachment_ref(
                "isl_media",
                "photo",
                "rec_1",
                "cover",
                &meta.attachment_id,
                1_000,
            )
            .unwrap();

        let (main_bytes, main_mime) = storage
            .read_media_attachment_bytes(&root, &meta.attachment_id, false)
            .unwrap()
            .expect("main bytes");
        assert_eq!(main_bytes, SAMPLE_PNG);
        assert_eq!(main_mime, "image/png");

        let (thumb_bytes, thumb_mime) = storage
            .read_media_attachment_bytes(&root, &meta.attachment_id, true)
            .unwrap()
            .expect("thumb bytes");
        assert_eq!(thumb_bytes, SAMPLE_JPEG);
        assert_eq!(thumb_mime, "image/jpeg");

        let usage = storage.get_media_usage(Some("isl_media")).unwrap();
        assert_eq!(usage.attachment_count, 1);
        assert_eq!(
            usage.total_bytes,
            (SAMPLE_PNG.len() + SAMPLE_JPEG.len()) as i64
        );
        assert_eq!(usage.island_bytes, usage.total_bytes);
        assert!(!usage.island_soft_limit_exceeded);
        assert!(!usage.global_soft_limit_exceeded);

        // Missing or bad ID behavior
        assert!(storage
            .read_media_attachment_bytes(&root, "bad-id", false)
            .is_err());
        assert!(storage
            .read_media_attachment_bytes(&root, &"b".repeat(64), false)
            .unwrap()
            .is_none());

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn read_media_attachment_bytes_rejects_symlink_replacement() {
        let root = make_temp_root("read_symlink");
        let outside = root.join("outside.jpg");
        fs::write(&outside, SAMPLE_JPEG).unwrap();

        let storage = HolmStorage::open_in_memory().unwrap();
        let meta = storage
            .store_media_attachment_files(&root, SAMPLE_JPEG, SAMPLE_JPEG, 10, 10, 1_000)
            .unwrap();
        let target = root.join(&meta.rel_path);
        fs::remove_file(&target).unwrap();
        std::os::unix::fs::symlink(&outside, &target).unwrap();

        assert!(storage
            .read_media_attachment_bytes(&root, &meta.attachment_id, false)
            .is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gc_expired_attachments_cleans_stale_tmp_and_orphans() {
        let root = make_temp_root("gc_alias");
        let storage = HolmStorage::open_in_memory().unwrap();
        let meta = storage
            .store_media_attachment_files(&root, SAMPLE_JPEG, SAMPLE_JPEG, 100, 100, 1_000)
            .unwrap();

        let report = storage
            .gc_expired_attachments(
                &root,
                1_000 + ATTACHMENT_GC_GRACE_MS + 10,
                ATTACHMENT_GC_GRACE_MS,
            )
            .unwrap();
        assert_eq!(report.removed_metadata, 1);
        assert_eq!(report.removed_files, 2);
        assert!(!root.join(&meta.rel_path).exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gc_and_delete_respect_ir_only_base_attachment_id() {
        let root = make_temp_root("ir_pinboard_gc");
        let storage = HolmStorage::open_in_memory().unwrap();

        let exclusive_meta = storage
            .store_media_attachment_files(&root, SAMPLE_PNG, SAMPLE_JPEG, 800, 600, 1_000)
            .unwrap();
        let shared_meta = storage
            .store_media_attachment_files(&root, SAMPLE_JPEG, SAMPLE_JPEG, 640, 480, 1_000)
            .unwrap();

        let ir_a = serde_json::json!({
            "pinboard": {
                "base_attachment_id": exclusive_meta.attachment_id,
                "shared_base": shared_meta.attachment_id,
            }
        })
        .to_string();
        let ir_b = serde_json::json!({
            "pinboard": {
                "base_attachment_id": shared_meta.attachment_id,
            }
        })
        .to_string();

        storage
            .create_island("isl_a", "Island A", &ir_a, "init", 1_000)
            .unwrap();
        storage
            .create_island("isl_b", "Island B", &ir_b, "init", 1_000)
            .unwrap();

        // 1. GC past grace period must NOT delete either IR-referenced attachment.
        let gc_report = storage
            .gc_expired_attachments(
                &root,
                1_000 + ATTACHMENT_GC_GRACE_MS + 100,
                ATTACHMENT_GC_GRACE_MS,
            )
            .unwrap();
        assert_eq!(gc_report.removed_metadata, 0);
        assert!(root.join(&exclusive_meta.rel_path).exists());
        assert!(root.join(&shared_meta.rel_path).exists());

        // 2. Deleting isl_a reclaims exclusive_meta while preserving shared_meta still in isl_b IR.
        let del_outcome = storage.delete_island_with_orphans("isl_a", 2_000).unwrap();
        assert!(del_outcome.deleted);
        let _ = unlink_safe_paths(&root, &del_outcome.orphan_paths);
        assert!(storage
            .get_media_attachment(&exclusive_meta.attachment_id)
            .unwrap()
            .is_none());
        assert!(!root.join(&exclusive_meta.rel_path).exists());
        assert!(storage
            .get_media_attachment(&shared_meta.attachment_id)
            .unwrap()
            .is_some());
        assert!(root.join(&shared_meta.rel_path).exists());

        // 3. Deleting isl_b finally reclaims shared_meta.
        let del_b = storage.delete_island_with_orphans("isl_b", 3_000).unwrap();
        let _ = unlink_safe_paths(&root, &del_b.orphan_paths);
        assert!(storage
            .get_media_attachment(&shared_meta.attachment_id)
            .unwrap()
            .is_none());
        assert!(!root.join(&shared_meta.rel_path).exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gc_and_delete_protect_cover_and_creative_canvas_attachments() {
        let root = make_temp_root("ir_v10_cover_canvas_gc");
        let storage = HolmStorage::open_in_memory().unwrap();

        let cover_meta = storage
            .store_media_attachment_files(&root, SAMPLE_PNG, SAMPLE_JPEG, 512, 512, 1_000)
            .unwrap();
        let sketch_base_meta = storage
            .store_media_attachment_files(&root, SAMPLE_PNG, SAMPLE_JPEG, 640, 480, 1_000)
            .unwrap();

        let ir_json = serde_json::json!({
            "ir_version": "1.0",
            "meta": {
                "island_id": "v10_cover",
                "name": "Cover Test",
                "icon": "sparkles",
                "accent": "teal",
                "cover_attachment_id": cover_meta.attachment_id
            },
            "schema": { "entities": {} },
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "Home",
                    "children": [{
                        "id": "canvas_1",
                        "type": "creative_canvas",
                        "canvas_kind": "native_sketch",
                        "base_attachment_id": sketch_base_meta.attachment_id
                    }]
                }
            }
        })
        .to_string();

        storage
            .create_island("v10_cover", "Cover Test", &ir_json, "init", 1_000)
            .unwrap();

        let gc_report = storage
            .gc_expired_attachments(
                &root,
                1_000 + ATTACHMENT_GC_GRACE_MS + 1_000,
                ATTACHMENT_GC_GRACE_MS,
            )
            .unwrap();
        assert_eq!(gc_report.removed_metadata, 0);
        assert!(root.join(&cover_meta.rel_path).exists());
        assert!(root.join(&sketch_base_meta.rel_path).exists());

        let del = storage
            .delete_island_with_orphans("v10_cover", 2_000)
            .unwrap();
        assert!(del.deleted);
        let _ = unlink_safe_paths(&root, &del.orphan_paths);
        assert!(storage
            .get_media_attachment(&cover_meta.attachment_id)
            .unwrap()
            .is_none());
        assert!(storage
            .get_media_attachment(&sketch_base_meta.attachment_id)
            .unwrap()
            .is_none());

        let _ = fs::remove_dir_all(&root);
    }
}
