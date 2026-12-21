//! Flat Mozilla UniFFI 0.29 bindings for local-only content-addressed media attachments (SQLite v5).
//!
//! Security & privacy invariants (Design v2 §2.3 & §3.2):
//! - Zero network access; attachments never enter E2EE sync blobs.
//! - `attachment_id` is strictly a 64-character lowercase hex SHA-256 digest (`^[a-f0-9]{64}$`).
//! - Magic-byte sniffed allowlist (`image/jpeg`, `image/png`, `image/webp`); thumbnails must be JPEG.
//! - Every filesystem read/write/delete enforces symlink rejection and canonical containment.
//! - Soft-deleted records retain attachments until `grace_ms` expires so 4s Undo Toast never loses photos.
//!
//! Integrator wiring: add `pub mod media; pub use media::*;` in `crates/holm-ffi/src/lib.rs`.

use std::path::Path;

use holm_storage::{AttachmentGcReport, MediaAttachmentMeta};

use crate::{HolmEngine, HolmFfiError};

/// Flat UniFFI metadata row for a locally stored media attachment.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMediaAttachmentMeta {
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

impl From<MediaAttachmentMeta> for FfiMediaAttachmentMeta {
    fn from(v: MediaAttachmentMeta) -> Self {
        Self {
            attachment_id: v.attachment_id,
            mime_type: v.mime_type,
            byte_size: v.byte_size,
            thumb_bytes: v.thumb_bytes,
            width: v.width,
            height: v.height,
            rel_path: v.rel_path,
            thumb_path: v.thumb_path,
            created_at: v.created_at,
        }
    }
}

/// Flat UniFFI binary payload returned when reading a verified local attachment.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMediaReadResult {
    pub attachment_id: String,
    pub mime_type: String,
    pub is_thumb: bool,
    pub bytes: Vec<u8>,
}

/// Flat UniFFI report returned by delayed media attachment garbage collection.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAttachmentGcReport {
    pub removed_refs: u64,
    pub removed_metadata: u64,
    pub removed_files: u64,
    pub removed_tmp_files: u64,
    pub skipped_paths: Vec<String>,
}

impl From<AttachmentGcReport> for FfiAttachmentGcReport {
    fn from(v: AttachmentGcReport) -> Self {
        Self {
            removed_refs: v.removed_refs as u64,
            removed_metadata: v.removed_metadata as u64,
            removed_files: v.removed_files as u64,
            removed_tmp_files: v.removed_tmp_files as u64,
            skipped_paths: v.skipped_paths,
        }
    }
}

/// Flat UniFFI disk usage summary for local media storage.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMediaUsageSummary {
    pub total_bytes: i64,
    pub island_bytes: i64,
    pub attachment_count: i64,
    pub island_soft_limit_exceeded: bool,
    pub global_soft_limit_exceeded: bool,
}

#[uniffi::export]
impl HolmEngine {
    /// Atomically validates, writes (`tmp -> fsync -> rename`), and indexes a local media attachment
    /// and its JPEG thumbnail under `attachments_root`.
    #[allow(clippy::too_many_arguments)]
    pub fn save_media_attachment(
        &self,
        attachments_root: String,
        main_bytes: Vec<u8>,
        thumb_bytes: Vec<u8>,
        width: u32,
        height: u32,
        now_ms: i64,
    ) -> Result<FfiMediaAttachmentMeta, HolmFfiError> {
        let storage = self.lock_storage()?;
        let meta = storage.store_media_attachment_files(
            Path::new(&attachments_root),
            &main_bytes,
            &thumb_bytes,
            width,
            height,
            now_ms,
        )?;
        Ok(meta.into())
    }

    /// Reads verified attachment bytes (main image or JPEG thumbnail) from `attachments_root`,
    /// rejecting invalid IDs, symlinks, and path escapes.
    pub fn read_media_attachment(
        &self,
        attachments_root: String,
        attachment_id: String,
        thumb: bool,
    ) -> Result<Option<FfiMediaReadResult>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let Some((bytes, mime_type)) = storage.read_media_attachment_bytes(
            Path::new(&attachments_root),
            &attachment_id,
            thumb,
        )?
        else {
            return Ok(None);
        };
        Ok(Some(FfiMediaReadResult {
            attachment_id,
            mime_type,
            is_thumb: thumb,
            bytes,
        }))
    }

    /// Resolves the canonical on-disk path for a stored attachment or its thumbnail,
    /// returning `None` if missing and rejecting symlinks or path escapes.
    pub fn get_media_attachment_path(
        &self,
        attachments_root: String,
        attachment_id: String,
        thumb: bool,
    ) -> Result<Option<String>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let resolved = storage.resolve_media_attachment_path(
            Path::new(&attachments_root),
            &attachment_id,
            thumb,
        )?;
        Ok(resolved.map(|p| p.to_string_lossy().into_owned()))
    }

    /// Binds a record field to an indexed 64-hex `attachment_id` in `attachment_refs`.
    #[allow(clippy::too_many_arguments)]
    pub fn bind_media_attachment(
        &self,
        island_id: String,
        entity: String,
        record_id: String,
        field_name: String,
        attachment_id: String,
        now_ms: i64,
    ) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        storage.bind_attachment_ref(
            &island_id,
            &entity,
            &record_id,
            &field_name,
            &attachment_id,
            now_ms,
        )?;
        Ok(())
    }

    /// Runs delayed tombstone GC for soft-deleted and unreferenced local media attachments
    /// older than `grace_ms`, unlinking files strictly after the SQLite transaction commits.
    pub fn gc_expired_attachments(
        &self,
        attachments_root: String,
        now_ms: i64,
        grace_ms: i64,
    ) -> Result<FfiAttachmentGcReport, HolmFfiError> {
        let storage = self.lock_storage()?;
        let report =
            storage.gc_orphan_attachments(Path::new(&attachments_root), now_ms, grace_ms)?;
        Ok(report.into())
    }

    /// Returns total and per-island local media disk usage and soft-limit indicators.
    pub fn get_media_usage(
        &self,
        island_id: Option<String>,
    ) -> Result<FfiMediaUsageSummary, HolmFfiError> {
        let storage = self.lock_storage()?;
        let summary = storage.get_media_usage(island_id.as_deref())?;
        Ok(FfiMediaUsageSummary {
            total_bytes: summary.total_bytes,
            island_bytes: summary.island_bytes,
            attachment_count: summary.attachment_count,
            island_soft_limit_exceeded: summary.island_soft_limit_exceeded,
            global_soft_limit_exceeded: summary.global_soft_limit_exceeded,
        })
    }

    /// Permanently deletes an island inside a single atomic transaction and unlinks orphaned local
    /// media files strictly post-commit under `attachments_root`, returning any skipped paths.
    pub fn delete_island_with_attachments(
        &self,
        island_id: String,
        attachments_root: String,
        now_ms: i64,
    ) -> Result<Vec<String>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let skipped = storage.delete_island_with_attachments(
            Path::new(&attachments_root),
            &island_id,
            now_ms,
        )?;
        Ok(skipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const MIN_JPEG: &[u8] = &[
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01,
    ];

    fn temp_root(label: &str) -> String {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("holm_ffi_media_{label}_{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir.to_string_lossy().into_owned()
    }

    #[test]
    fn media_ffi_save_read_bind_usage_and_gc_round_trip() {
        let engine = HolmEngine::open_in_memory().unwrap();
        let root = temp_root("round_trip");

        // Reject SVG upload
        assert!(engine
            .save_media_attachment(
                root.clone(),
                b"<svg xmlns='http://www.w3.org/2000/svg'></svg>".to_vec(),
                MIN_JPEG.to_vec(),
                100,
                100,
                1_000,
            )
            .is_err());

        let saved = engine
            .save_media_attachment(
                root.clone(),
                MIN_JPEG.to_vec(),
                MIN_JPEG.to_vec(),
                320,
                240,
                1_000,
            )
            .unwrap();
        assert_eq!(saved.attachment_id.len(), 64);

        let read_main = engine
            .read_media_attachment(root.clone(), saved.attachment_id.clone(), false)
            .unwrap()
            .expect("read main");
        assert_eq!(read_main.bytes, MIN_JPEG);
        assert_eq!(read_main.mime_type, "image/jpeg");

        let path = engine
            .get_media_attachment_path(root.clone(), saved.attachment_id.clone(), true)
            .unwrap();
        assert!(path.is_some());

        // Traversal ID rejected
        assert!(engine
            .read_media_attachment(root.clone(), "../escape".to_string(), false)
            .is_err());

        let usage = engine.get_media_usage(None).unwrap();
        assert_eq!(usage.attachment_count, 1);

        let gc = engine
            .gc_expired_attachments(
                root.clone(),
                1_000 + holm_storage::ATTACHMENT_GC_GRACE_MS + 1,
                holm_storage::ATTACHMENT_GC_GRACE_MS,
            )
            .unwrap();
        assert_eq!(gc.removed_metadata, 1);
        assert_eq!(gc.removed_files, 2);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_island_with_attachments_removes_orphaned_files_post_commit() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base_dir = std::env::temp_dir().join(format!("holm_ffi_del_island_{nanos}"));
        std::fs::create_dir_all(&base_dir).unwrap();
        let db_path = base_dir.join("holm.sqlite");

        let engine = HolmEngine::open(db_path.to_string_lossy().into_owned()).unwrap();
        let seed_json = include_str!("../../../seeds/habit_pulse.json");
        let island_id = engine.install_seed_if_empty(seed_json.to_string()).unwrap();

        // Production layout: `attachments_root` is the DB parent directory `base_dir`, and
        // `rel_path` starts with `"attachments/"`, storing files at `<base_dir>/attachments/<shard>/<sha>.<ext>`.
        let saved = engine
            .save_media_attachment(
                base_dir.to_string_lossy().into_owned(),
                MIN_JPEG.to_vec(),
                MIN_JPEG.to_vec(),
                320,
                240,
                1_000,
            )
            .unwrap();
        assert!(saved.rel_path.starts_with("attachments/"));
        let main_file = base_dir.join(&saved.rel_path);
        let thumb_file = base_dir.join(&saved.thumb_path);
        assert!(main_file.exists(), "expected file at {main_file:?}");
        assert!(thumb_file.exists(), "expected thumb at {thumb_file:?}");
        assert!(
            !base_dir.join("attachments").join("attachments").exists(),
            "must not create double-prefixed attachments/attachments directory"
        );

        engine
            .bind_media_attachment(
                island_id.clone(),
                "habit".to_string(),
                "rec_1".to_string(),
                "note".to_string(),
                saved.attachment_id.clone(),
                1_000,
            )
            .unwrap();

        // Deleting via default `delete_island` must unlink `<db_parent>/attachments/...` post-commit.
        engine.delete_island(island_id, 2_000).unwrap();
        assert!(!main_file.exists(), "main image leaked after delete_island");
        assert!(
            !thumb_file.exists(),
            "thumb image leaked after delete_island"
        );
        assert_eq!(engine.get_media_usage(None).unwrap().attachment_count, 0);

        // Also test explicit `delete_island_with_attachments` with a custom base directory.
        let custom_dir = base_dir.join("custom_store");
        std::fs::create_dir_all(&custom_dir).unwrap();
        let island_id2 = engine.install_seed_if_empty(seed_json.to_string()).unwrap();
        let saved2 = engine
            .save_media_attachment(
                custom_dir.to_string_lossy().into_owned(),
                MIN_JPEG.to_vec(),
                MIN_JPEG.to_vec(),
                320,
                240,
                3_000,
            )
            .unwrap();
        engine
            .bind_media_attachment(
                island_id2.clone(),
                "habit".to_string(),
                "rec_2".to_string(),
                "note".to_string(),
                saved2.attachment_id,
                3_000,
            )
            .unwrap();
        let skipped = engine
            .delete_island_with_attachments(
                island_id2,
                custom_dir.to_string_lossy().into_owned(),
                4_000,
            )
            .unwrap();
        assert!(skipped.is_empty(), "unexpected skipped paths: {skipped:?}");
        assert!(!custom_dir.join(&saved2.rel_path).exists());
        assert!(!custom_dir.join(&saved2.thumb_path).exists());

        // Symlink escape safety: unlink_safe_paths must skip symlinks pointing outside root.
        #[cfg(unix)]
        {
            let outside_file = base_dir.join("keep_outside.jpg");
            std::fs::write(&outside_file, MIN_JPEG).unwrap();
            let sym_root = base_dir.join("sym_store");
            let shard_dir = sym_root.join("attachments").join("aa");
            std::fs::create_dir_all(&shard_dir).unwrap();
            let sym_rel = "attachments/aa/escaped.jpg".to_string();
            std::os::unix::fs::symlink(&outside_file, sym_root.join(&sym_rel)).unwrap();
            let skipped_sym =
                holm_storage::unlink_safe_paths(&sym_root, std::slice::from_ref(&sym_rel));
            assert_eq!(skipped_sym, vec![sym_rel]);
            assert!(
                outside_file.exists(),
                "outside symlink target must not be deleted"
            );
        }

        let _ = std::fs::remove_dir_all(&base_dir);
    }
}
