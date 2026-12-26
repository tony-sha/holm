//! Zero-network bidirectional Markdown / Obsidian interoperability engine for Holm v0.5.0.
//!
//! Strictly pure Rust (`std` + workspace deps already in `holm-runtime`, zero YAML crates):
//! - Flat YAML Frontmatter subset (anchors `&`, aliases `*`, and custom tags `!` are rejected).
//! - Preserves `tags` (frontmatter array + inline `#标签`), `[[wikilinks]]`, emoji, multiline body,
//!   special quotes/colons, and same-name H1 headings losslessly.
//! - Defends against path traversal, symlink files/subdirectories (including Unix `O_NOFOLLOW`),
//!   oversized files (> 512 KiB), and directory bombs (> 2,000 files or > 32 MiB total).
//! - Writes atomically via `*.holm.tmp` -> `sync_all()` -> `rename()`, never overwriting unrelated
//!   user notes without a matching `holm_record_id`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use holm_ir::{EntitySpec, FieldType, HolmValue};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::import::strip_utf8_bom;

/// Maximum single Markdown file size accepted (512 KiB).
pub const MAX_MD_FILE_BYTES: usize = 512 * 1024;

/// Maximum number of Markdown files scanned in a single folder.
pub const MAX_MD_FILES: usize = 2_000;

/// Maximum cumulative size of all Markdown files scanned in a single folder (32 MiB).
pub const MAX_MD_TOTAL_BYTES: usize = 32 * 1024 * 1024;

/// Maximum frontmatter section size in bytes (64 KiB).
pub const MAX_FRONTMATTER_BYTES: usize = 64 * 1024;

/// Maximum number of keys allowed in one YAML frontmatter header.
pub const MAX_FRONTMATTER_KEYS: usize = 256;

/// Maximum number of items allowed in a flat YAML array.
pub const MAX_FRONTMATTER_ARRAY_ITEMS: usize = 1_024;

/// Index manifest filename written alongside exported Markdown notes.
pub const HOLM_INDEX_FILENAME: &str = "_holm_index.json";

/// Friendly Chinese error message for non-UTF-8 Markdown files.
pub const NON_UTF8_MD_ERROR_MESSAGE: &str =
    "检测到非 UTF-8 编码的 Markdown 文件，请将其另存为 UTF-8 编码后重试";

/// Conflict resolution strategy for bidirectional Markdown/Obsidian sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkdownConflictPolicy {
    PreferFile,
    PreferHolm,
    Skip,
}

/// Errors returned by the Markdown interoperability engine.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MarkdownError {
    #[error("路径不安全，已拦截越界访问：{path}")]
    PathTraversal { path: String },

    #[error("出于安全考虑，已拒绝符号链接路径：{path}")]
    SymlinkRejected { path: String },

    #[error("目标不是有效目录：{path}")]
    InvalidDirectory { path: String },

    #[error("文件 {path} 超过大小上限（{actual} 字节 > {max} 字节）")]
    FileTooLarge {
        path: String,
        actual: usize,
        max: usize,
    },

    #[error("目录 Markdown 文件数量超过上限（{actual} 个 > {max} 个）")]
    TooManyFiles { actual: usize, max: usize },

    #[error("目录 Markdown 文件总大小超过上限（{actual} 字节 > {max} 字节）")]
    TotalSizeExceeded { actual: usize, max: usize },

    #[error("YAML Frontmatter 包含受禁语法（{reason}）：{path}")]
    ForbiddenYamlConstruct { path: String, reason: String },

    #[error("YAML Frontmatter 格式无效（第 {line} 行）：{message}")]
    MalformedFrontmatter { line: usize, message: String },

    #[error("{NON_UTF8_MD_ERROR_MESSAGE}：{path}")]
    NonUtf8File { path: String },

    #[error("拒绝覆盖非 Holm 托管的用户笔记：{path}")]
    UnrelatedFileProtected { path: String },

    #[error("文件读写失败（{path}）：{message}")]
    Io { path: String, message: String },

    #[error("索引文件解析失败：{message}")]
    IndexCorrupt { message: String },
}

/// Flat scalar/array value allowed in Holm's restricted YAML Frontmatter subset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FrontmatterValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    StringArray(Vec<String>),
}

impl FrontmatterValue {
    /// Converts a frontmatter value to a readable single-string representation for table/schema use.
    #[must_use]
    pub fn to_display_string(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Bool(b) => b.to_string(),
            Self::Int(i) => i.to_string(),
            Self::Float(f) => {
                if f.fract() == 0.0 && f.abs() < 1e15 {
                    format!("{f:.0}")
                } else {
                    format!("{f}")
                }
            }
            Self::String(s) => s.clone(),
            Self::StringArray(items) => items.join(", "),
        }
    }

    /// Converts a frontmatter value into a JSON value for record payload persistence.
    #[must_use]
    pub fn to_json_value(&self) -> serde_json::Value {
        match self {
            Self::Null => serde_json::Value::Null,
            Self::Bool(b) => serde_json::Value::Bool(*b),
            Self::Int(i) => serde_json::Value::Number((*i).into()),
            Self::Float(f) => serde_json::Number::from_f64(*f)
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null),
            Self::String(s) => serde_json::Value::String(s.clone()),
            Self::StringArray(items) => serde_json::Value::Array(
                items
                    .iter()
                    .map(|s| serde_json::Value::String(s.clone()))
                    .collect(),
            ),
        }
    }

    /// Converts a JSON value from storage into a restricted flat frontmatter value.
    #[must_use]
    pub fn from_json_value(val: &serde_json::Value) -> Option<Self> {
        match val {
            serde_json::Value::Null => Some(Self::Null),
            serde_json::Value::Bool(b) => Some(Self::Bool(*b)),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Some(Self::Int(i))
                } else {
                    n.as_f64().filter(|f| f.is_finite()).map(Self::Float)
                }
            }
            serde_json::Value::String(s) => Some(Self::String(s.clone())),
            serde_json::Value::Array(arr) => {
                let mut strings = Vec::with_capacity(arr.len());
                for item in arr {
                    match item {
                        serde_json::Value::String(s) => strings.push(s.clone()),
                        serde_json::Value::Number(n) => strings.push(n.to_string()),
                        serde_json::Value::Bool(b) => strings.push(b.to_string()),
                        _ => return None,
                    }
                }
                Some(Self::StringArray(strings))
            }
            serde_json::Value::Object(_) => None,
        }
    }
}

/// Extracted Obsidian `[[target]]` or `[[target|alias]]` wikilink.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WikiLink {
    pub target: String,
    pub alias: Option<String>,
}

/// Parsed representation of one Markdown/Obsidian note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedMarkdownNote {
    pub rel_path: String,
    pub frontmatter: BTreeMap<String, FrontmatterValue>,
    /// Keys that contained complex nested YAML and were preserved safely as skipped warnings.
    pub skipped_keys: Vec<String>,
    pub body: String,
    /// Union of frontmatter `tags` and inline `#tags` from body (deduplicated, order preserved).
    pub tags: Vec<String>,
    pub wikilinks: Vec<WikiLink>,
    pub raw_hash: String,
}

impl ParsedMarkdownNote {
    #[must_use]
    pub fn holm_record_id(&self) -> Option<&str> {
        match self.frontmatter.get("holm_record_id") {
            Some(FrontmatterValue::String(s)) if !s.trim().is_empty() => Some(s.trim()),
            _ => None,
        }
    }

    #[must_use]
    pub fn holm_island_id(&self) -> Option<&str> {
        match self.frontmatter.get("holm_island_id") {
            Some(FrontmatterValue::String(s)) if !s.trim().is_empty() => Some(s.trim()),
            _ => None,
        }
    }

    #[must_use]
    pub fn holm_entity(&self) -> Option<&str> {
        match self.frontmatter.get("holm_entity") {
            Some(FrontmatterValue::String(s)) if !s.trim().is_empty() => Some(s.trim()),
            _ => None,
        }
    }

    #[must_use]
    pub fn inferred_title(&self) -> String {
        for key in ["title", "name", "标题", "名称"] {
            if let Some(val) = self.frontmatter.get(key) {
                let s = val.to_display_string();
                if !s.trim().is_empty() {
                    return s.trim().to_string();
                }
            }
        }
        for line in self.body.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("# ") {
                if !rest.trim().is_empty() {
                    return rest.trim().to_string();
                }
            }
        }
        Path::new(&self.rel_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("note")
            .to_string()
    }
}

/// Persisted entry inside `_holm_index.json` tracking last synced hashes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkdownIndexEntry {
    pub record_id: String,
    pub rel_path: String,
    pub holm_hash: String,
    pub file_hash: String,
    pub holm_updated_at: i64,
    #[serde(default)]
    pub generated_h1: bool,
    #[serde(default)]
    pub title_field: Option<String>,
    #[serde(default)]
    pub body_field: Option<String>,
}

/// Manifest stored as `_holm_index.json` at the sync root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkdownIndex {
    pub version: u32,
    pub island_id: String,
    pub entity: String,
    pub updated_at_ms: i64,
    pub entries: BTreeMap<String, MarkdownIndexEntry>,
}

impl MarkdownIndex {
    #[must_use]
    pub fn new(island_id: &str, entity: &str, now_ms: i64) -> Self {
        Self {
            version: 1,
            island_id: island_id.to_string(),
            entity: entity.to_string(),
            updated_at_ms: now_ms,
            entries: BTreeMap::new(),
        }
    }
}

/// Minimal storage-agnostic record representation for bidirectional sync.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncRecordData {
    pub record_id: String,
    pub updated_at: i64,
    pub fields: BTreeMap<String, serde_json::Value>,
}

/// One record upsert produced by bidirectional sync for the caller to persist in SQLite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkdownRecordUpsert {
    /// `None` when importing a brand-new external Obsidian note.
    pub existing_record_id: Option<String>,
    pub rel_path: String,
    pub fields: BTreeMap<String, serde_json::Value>,
    pub body: String,
    pub tags: Vec<String>,
    pub wikilinks: Vec<WikiLink>,
    pub skipped_keys: Vec<String>,
}

/// Outcome report of a Markdown export or bidirectional sync run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkdownSyncReport {
    pub exported_count: u32,
    pub imported_count: u32,
    pub updated_count: u32,
    pub skipped_count: u32,
    pub conflict_paths: Vec<String>,
    pub warnings: Vec<String>,
}

/// Full result returned by [`sync_markdown_folder`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkdownSyncOutcome {
    pub report: MarkdownSyncReport,
    pub upserts_to_holm: Vec<MarkdownRecordUpsert>,
    pub index: MarkdownIndex,
}

/// Result of reading a Markdown folder safely (used by `schema_infer.rs` and sync).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkdownFolderData {
    pub notes: Vec<ParsedMarkdownNote>,
    pub skipped_count: u32,
    pub warnings: Vec<String>,
}

// ---------------------------------------------------------------------------
// Path security & atomic file IO (traversal + symlink + O_NOFOLLOW)
// ---------------------------------------------------------------------------

/// Validate a relative path string to block traversal, absolute prefixes, NUL, and backslashes.
pub fn validate_relative_path(rel: &str) -> Result<PathBuf, MarkdownError> {
    if rel.is_empty() || rel.contains('\0') || rel.contains('\\') {
        return Err(MarkdownError::PathTraversal {
            path: rel.to_string(),
        });
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(MarkdownError::PathTraversal {
            path: rel.to_string(),
        });
    }
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                if s.is_empty() || s.contains('\0') {
                    return Err(MarkdownError::PathTraversal {
                        path: rel.to_string(),
                    });
                }
                clean.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(MarkdownError::PathTraversal {
                    path: rel.to_string(),
                });
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(MarkdownError::PathTraversal {
            path: rel.to_string(),
        });
    }
    Ok(clean)
}

/// Validate and canonicalize the sync root directory, rejecting symlink roots and traversal strings.
pub fn validate_sync_root(root: &Path) -> Result<PathBuf, MarkdownError> {
    let raw = root.to_string_lossy().to_string();
    if raw.is_empty() || raw.contains('\0') {
        return Err(MarkdownError::PathTraversal { path: raw });
    }
    // Reject explicit parent-dir components even before canonicalization.
    for comp in root.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(MarkdownError::PathTraversal { path: raw });
        }
    }
    let meta = fs::symlink_metadata(root).map_err(|err| MarkdownError::Io {
        path: raw.clone(),
        message: err.to_string(),
    })?;
    if meta.file_type().is_symlink() {
        return Err(MarkdownError::SymlinkRejected { path: raw });
    }
    if !meta.is_dir() {
        return Err(MarkdownError::InvalidDirectory { path: raw });
    }
    let canonical = fs::canonicalize(root).map_err(|err| MarkdownError::Io {
        path: raw.clone(),
        message: err.to_string(),
    })?;
    Ok(canonical)
}

/// Resolve `rel` strictly inside `canonical_root`, checking every ancestor for symlinks.
fn resolve_safe_child_path(canonical_root: &Path, rel: &str) -> Result<PathBuf, MarkdownError> {
    let clean_rel = validate_relative_path(rel)?;
    let mut current = canonical_root.to_path_buf();
    for comp in clean_rel.components() {
        current.push(comp);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(MarkdownError::SymlinkRejected {
                        path: current.to_string_lossy().to_string(),
                    });
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(MarkdownError::Io {
                    path: current.to_string_lossy().to_string(),
                    message: err.to_string(),
                });
            }
        }
    }
    // Verify parent directory canonicalizes strictly within canonical_root.
    if let Some(parent) = current.parent() {
        if parent.exists() {
            let canon_parent = fs::canonicalize(parent).map_err(|err| MarkdownError::Io {
                path: parent.to_string_lossy().to_string(),
                message: err.to_string(),
            })?;
            if !canon_parent.starts_with(canonical_root) {
                return Err(MarkdownError::PathTraversal {
                    path: rel.to_string(),
                });
            }
        }
    }
    Ok(current)
}

fn open_options_nofollow(opts: &mut OpenOptions) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
        const O_NOFOLLOW: i32 = 0x0100;
        #[cfg(all(
            any(target_os = "linux", target_os = "android"),
            any(target_arch = "aarch64", target_arch = "arm")
        ))]
        const O_NOFOLLOW: i32 = 0x8000;
        #[cfg(all(
            any(target_os = "linux", target_os = "android"),
            any(target_arch = "x86_64", target_arch = "x86")
        ))]
        const O_NOFOLLOW: i32 = 0x20000;
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "freebsd",
            all(
                any(target_os = "linux", target_os = "android"),
                any(
                    target_arch = "aarch64",
                    target_arch = "arm",
                    target_arch = "x86_64",
                    target_arch = "x86"
                )
            )
        )))]
        const O_NOFOLLOW: i32 = 0;
        if O_NOFOLLOW != 0 {
            opts.custom_flags(O_NOFOLLOW);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = opts;
    }
}

/// Read raw bytes from a file inside `canonical_root` with `O_NOFOLLOW`, symlink rejection, and size cap.
fn read_file_safe(
    path: &Path,
    canonical_root: &Path,
    max_bytes: usize,
) -> Result<Vec<u8>, MarkdownError> {
    let display = path.to_string_lossy().to_string();
    let meta = fs::symlink_metadata(path).map_err(|err| MarkdownError::Io {
        path: display.clone(),
        message: err.to_string(),
    })?;
    if meta.file_type().is_symlink() {
        return Err(MarkdownError::SymlinkRejected { path: display });
    }
    if !meta.is_file() {
        return Err(MarkdownError::Io {
            path: display,
            message: "不是常规文件".to_string(),
        });
    }
    let canon = fs::canonicalize(path).map_err(|err| MarkdownError::Io {
        path: display.clone(),
        message: err.to_string(),
    })?;
    if !canon.starts_with(canonical_root) {
        return Err(MarkdownError::PathTraversal { path: display });
    }
    if meta.len() > max_bytes as u64 {
        return Err(MarkdownError::FileTooLarge {
            path: display,
            actual: usize::try_from(meta.len()).unwrap_or(usize::MAX),
            max: max_bytes,
        });
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    open_options_nofollow(&mut opts);
    let mut file = opts.open(path).map_err(|err| MarkdownError::Io {
        path: display.clone(),
        message: err.to_string(),
    })?;
    let mut buf = Vec::new();
    std::io::Read::by_ref(&mut file)
        .take((max_bytes as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(|err| MarkdownError::Io {
            path: display.clone(),
            message: err.to_string(),
        })?;
    if buf.len() > max_bytes {
        return Err(MarkdownError::FileTooLarge {
            path: display,
            actual: buf.len(),
            max: max_bytes,
        });
    }
    Ok(buf)
}

/// Atomically write bytes inside `canonical_root` using `*.holm.tmp` -> `sync_all()` -> `rename()`.
fn write_file_atomic(
    canonical_root: &Path,
    rel_path: &str,
    content: &[u8],
) -> Result<PathBuf, MarkdownError> {
    let target = resolve_safe_child_path(canonical_root, rel_path)?;
    if let Some(parent) = target.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent).map_err(|err| MarkdownError::Io {
                path: parent.to_string_lossy().to_string(),
                message: err.to_string(),
            })?;
        }
        let canon_parent = fs::canonicalize(parent).map_err(|err| MarkdownError::Io {
            path: parent.to_string_lossy().to_string(),
            message: err.to_string(),
        })?;
        if !canon_parent.starts_with(canonical_root) {
            return Err(MarkdownError::PathTraversal {
                path: rel_path.to_string(),
            });
        }
    }

    let tmp_name = format!(
        "{}.holm.tmp",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("note")
    );
    let tmp_path = target.with_file_name(tmp_name);
    let tmp_display = tmp_path.to_string_lossy().to_string();

    // Refuse symlink temp path if pre-planted.
    if let Ok(meta) = fs::symlink_metadata(&tmp_path) {
        if meta.file_type().is_symlink() {
            return Err(MarkdownError::SymlinkRejected { path: tmp_display });
        }
    }

    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    open_options_nofollow(&mut opts);

    let mut file = opts.open(&tmp_path).map_err(|err| MarkdownError::Io {
        path: tmp_display.clone(),
        message: err.to_string(),
    })?;
    if let Err(err) = file
        .write_all(content)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(MarkdownError::Io {
            path: tmp_display,
            message: err.to_string(),
        });
    }
    drop(file);

    // Final symlink check on target right before atomic rename.
    if let Ok(meta) = fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() {
            let _ = fs::remove_file(&tmp_path);
            return Err(MarkdownError::SymlinkRejected {
                path: target.to_string_lossy().to_string(),
            });
        }
    }

    fs::rename(&tmp_path, &target).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        MarkdownError::Io {
            path: target.to_string_lossy().to_string(),
            message: err.to_string(),
        }
    })?;

    Ok(target)
}

// ---------------------------------------------------------------------------
// Slug & collision-free filename generation
// ---------------------------------------------------------------------------

/// Build a safe filesystem slug preserving CJK, ASCII alnum, and emoji while blocking path chars.
#[must_use]
pub fn sanitize_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in raw.trim().chars() {
        let forbidden = matches!(
            ch,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' | '\r' | '\n' | '\t'
        ) || ch.is_control();
        if forbidden || ch.is_whitespace() || ch == '.' {
            if !out.is_empty() && !last_dash {
                out.push('-');
                last_dash = true;
            }
        } else {
            out.push(ch);
            last_dash = false;
        }
        if out.chars().count() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches(['-', '_', ' ']);
    if trimmed.is_empty() {
        "note".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Extract a deterministic lowercase short suffix from a record ID (last 8 chars for ULID entropy).
#[must_use]
pub fn short_record_id(record_id: &str) -> String {
    let alnum: String = record_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if alnum.is_empty() {
        return simple_sha256_hex(record_id.as_bytes())[..8].to_string();
    }
    let len = alnum.len();
    if len <= 8 {
        alnum
    } else {
        alnum[len - 8..].to_string()
    }
}

/// Generate a collision-free relative `.md` filename `<slug>-<short_id>.md`.
#[must_use]
pub fn allocate_note_filename(
    title: &str,
    record_id: &str,
    used_paths: &mut BTreeSet<String>,
) -> String {
    let slug = sanitize_slug(title);
    let short_id = short_record_id(record_id);
    let candidate = format!("{slug}-{short_id}.md");
    if used_paths.insert(candidate.clone()) {
        return candidate;
    }
    let full_id: String = record_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let fallback = format!("{slug}-{full_id}.md");
    if used_paths.insert(fallback.clone()) {
        return fallback;
    }
    let hash_suffix = &simple_sha256_hex(record_id.as_bytes())[..12];
    let final_name = format!("{slug}-{hash_suffix}.md");
    used_paths.insert(final_name.clone());
    final_name
}

// ---------------------------------------------------------------------------
// Restricted YAML Frontmatter parser & serializer
// ---------------------------------------------------------------------------

/// Split a UTF-8 Markdown document into `(optional_frontmatter_body, markdown_body)`.
fn split_frontmatter(text: &str) -> Result<(Option<&str>, &str), MarkdownError> {
    let clean = strip_utf8_bom(text);
    let after_open = if let Some(rest) = clean.strip_prefix("---\r\n") {
        rest
    } else if let Some(rest) = clean.strip_prefix("---\n") {
        rest
    } else {
        return Ok((None, clean));
    };

    let mut offset = 0usize;
    for raw_line in after_open.split_inclusive('\n') {
        let stripped = raw_line.trim_end_matches(['\r', '\n']);
        if stripped == "---" || stripped == "..." {
            let fm = &after_open[..offset];
            if fm.len() > MAX_FRONTMATTER_BYTES {
                return Err(MarkdownError::ForbiddenYamlConstruct {
                    path: "<frontmatter>".to_string(),
                    reason: format!("Frontmatter 超过 {MAX_FRONTMATTER_BYTES} 字节上限"),
                });
            }
            let body = &after_open[offset + raw_line.len()..];
            return Ok((Some(fm), body));
        }
        offset += raw_line.len();
    }
    // Check final line without trailing newline.
    let tail = &after_open[offset..];
    if tail.trim_end_matches('\r') == "---" {
        let fm = &after_open[..offset];
        return Ok((Some(fm), ""));
    }

    // No closing delimiter found: treat entire content as plain Markdown body.
    Ok((None, clean))
}

fn contains_forbidden_yaml_token(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Quoted strings may legally contain `&`, `*`, `!`.
    if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        return None;
    }
    if trimmed.starts_with('!') {
        return Some("禁止自定义 YAML tag (`!`)");
    }
    if trimmed.starts_with('&') {
        return Some("禁止 YAML anchor (`&`)");
    }
    if trimmed.starts_with('*') {
        return Some("禁止 YAML alias (`*`)");
    }
    // Check unquoted flow tokens after whitespace (e.g., `val &anchor`, `[ *a ]`).
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let chars: Vec<char> = trimmed.chars().collect();
    for i in 0..chars.len() {
        let ch = chars[i];
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                if i + 1 < chars.len() && chars[i + 1] == '\'' {
                    continue;
                }
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '&' | '*' | '!' => {
                let prev_is_delim = i == 0
                    || chars[i - 1].is_whitespace()
                    || matches!(chars[i - 1], '[' | ',' | ':');
                let next_is_name = i + 1 < chars.len()
                    && (chars[i + 1].is_ascii_alphanumeric()
                        || chars[i + 1] == '_'
                        || chars[i + 1] == '!');
                if prev_is_delim && next_is_name {
                    return Some(match ch {
                        '&' => "禁止 YAML anchor (`&`)",
                        '*' => "禁止 YAML alias (`*`)",
                        _ => "禁止自定义 YAML tag (`!`)",
                    });
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_double_quoted_yaml(raw: &str, line_no: usize) -> Result<String, MarkdownError> {
    let inner = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or_else(|| MarkdownError::MalformedFrontmatter {
            line: line_no,
            message: "双引号字符串未闭合".to_string(),
        })?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('0') => {
                    return Err(MarkdownError::MalformedFrontmatter {
                        line: line_no,
                        message: "不允许在字符串中出现 NUL 转义".to_string(),
                    });
                }
                Some('u') => {
                    let mut hex = String::with_capacity(4);
                    for _ in 0..4 {
                        if let Some(h) = chars.next() {
                            hex.push(h);
                        }
                    }
                    let code = u32::from_str_radix(&hex, 16).map_err(|_| {
                        MarkdownError::MalformedFrontmatter {
                            line: line_no,
                            message: format!("无效的 Unicode 转义：\\u{hex}"),
                        }
                    })?;
                    let decoded = char::from_u32(code).ok_or_else(|| {
                        MarkdownError::MalformedFrontmatter {
                            line: line_no,
                            message: format!("无效的 Unicode 码点：\\u{hex}"),
                        }
                    })?;
                    out.push(decoded);
                }
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn parse_single_quoted_yaml(raw: &str, line_no: usize) -> Result<String, MarkdownError> {
    let inner = raw
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .ok_or_else(|| MarkdownError::MalformedFrontmatter {
            line: line_no,
            message: "单引号字符串未闭合".to_string(),
        })?;
    Ok(inner.replace("''", "'"))
}

fn strip_inline_yaml_comment(raw: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let bytes = raw.as_bytes();
    for (idx, ch) in raw.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '#' if idx > 0 && bytes[idx - 1].is_ascii_whitespace() => {
                return raw[..idx].trim_end();
            }
            _ => {}
        }
    }
    raw.trim_end()
}

fn parse_yaml_scalar(
    raw: &str,
    path: &str,
    line_no: usize,
) -> Result<FrontmatterValue, MarkdownError> {
    let cleaned = strip_inline_yaml_comment(raw).trim();
    if let Some(reason) = contains_forbidden_yaml_token(cleaned) {
        return Err(MarkdownError::ForbiddenYamlConstruct {
            path: path.to_string(),
            reason: reason.to_string(),
        });
    }
    if cleaned.is_empty() || cleaned == "null" || cleaned == "~" {
        return Ok(FrontmatterValue::Null);
    }
    if cleaned.starts_with('"') {
        return Ok(FrontmatterValue::String(parse_double_quoted_yaml(
            cleaned, line_no,
        )?));
    }
    if cleaned.starts_with('\'') {
        return Ok(FrontmatterValue::String(parse_single_quoted_yaml(
            cleaned, line_no,
        )?));
    }
    if cleaned == "true" {
        return Ok(FrontmatterValue::Bool(true));
    }
    if cleaned == "false" {
        return Ok(FrontmatterValue::Bool(false));
    }
    // Preserve ISO dates/timestamps and strings with leading zero codes (like "0123") as strings.
    let looks_like_leading_zero_code = cleaned.len() > 1
        && cleaned.starts_with('0')
        && cleaned.bytes().all(|b| b.is_ascii_digit());
    if !looks_like_leading_zero_code {
        if let Ok(i) = cleaned.parse::<i64>() {
            return Ok(FrontmatterValue::Int(i));
        }
        if let Ok(f) = cleaned.parse::<f64>() {
            if f.is_finite() {
                return Ok(FrontmatterValue::Float(f));
            }
        }
    }
    Ok(FrontmatterValue::String(cleaned.to_string()))
}

fn parse_inline_yaml_array(
    raw: &str,
    path: &str,
    line_no: usize,
) -> Result<Vec<String>, MarkdownError> {
    let inner = raw
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| MarkdownError::MalformedFrontmatter {
            line: line_no,
            message: "数组语法缺少闭合 `]`".to_string(),
        })?;
    if inner.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    for ch in inner.chars() {
        if in_double {
            cur.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            cur.push(ch);
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_double = true;
                cur.push(ch);
            }
            '\'' => {
                in_single = true;
                cur.push(ch);
            }
            ',' => {
                let item = std::mem::take(&mut cur);
                let trimmed = item.trim();
                if !trimmed.is_empty() {
                    if let Some(reason) = contains_forbidden_yaml_token(trimmed) {
                        return Err(MarkdownError::ForbiddenYamlConstruct {
                            path: path.to_string(),
                            reason: reason.to_string(),
                        });
                    }
                    let val = parse_yaml_scalar(trimmed, path, line_no)?;
                    items.push(val.to_display_string());
                }
            }
            _ => cur.push(ch),
        }
        if items.len() >= MAX_FRONTMATTER_ARRAY_ITEMS {
            return Err(MarkdownError::ForbiddenYamlConstruct {
                path: path.to_string(),
                reason: format!("数组元素超过 {MAX_FRONTMATTER_ARRAY_ITEMS} 上限"),
            });
        }
    }
    let tail = cur.trim();
    if !tail.is_empty() {
        if let Some(reason) = contains_forbidden_yaml_token(tail) {
            return Err(MarkdownError::ForbiddenYamlConstruct {
                path: path.to_string(),
                reason: reason.to_string(),
            });
        }
        let val = parse_yaml_scalar(tail, path, line_no)?;
        items.push(val.to_display_string());
    }
    Ok(items)
}

/// Parse the restricted flat YAML frontmatter subset into key-value pairs and skipped nested keys.
pub fn parse_frontmatter(
    fm: &str,
    path: &str,
) -> Result<(BTreeMap<String, FrontmatterValue>, Vec<String>), MarkdownError> {
    let mut map = BTreeMap::new();
    let mut skipped_keys = Vec::new();
    let lines: Vec<&str> = fm.lines().collect();
    let mut idx = 0usize;

    while idx < lines.len() {
        let raw_line = lines[idx];
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            idx += 1;
            continue;
        }
        if let Some(reason) = contains_forbidden_yaml_token(trimmed) {
            return Err(MarkdownError::ForbiddenYamlConstruct {
                path: path.to_string(),
                reason: reason.to_string(),
            });
        }
        // Top-level key must not be indented.
        if raw_line.starts_with([' ', '\t']) {
            idx += 1;
            continue;
        }
        let Some((raw_key, raw_rest)) = raw_line.split_once(':') else {
            return Err(MarkdownError::MalformedFrontmatter {
                line: line_no,
                message: format!("无法解析键名：`{trimmed}`"),
            });
        };
        let key = raw_key.trim().trim_matches(['"', '\'']).to_string();
        if key.is_empty() {
            return Err(MarkdownError::MalformedFrontmatter {
                line: line_no,
                message: "Frontmatter 键名不能为空".to_string(),
            });
        }
        if map.len() + skipped_keys.len() >= MAX_FRONTMATTER_KEYS {
            return Err(MarkdownError::ForbiddenYamlConstruct {
                path: path.to_string(),
                reason: format!("Frontmatter 键数量超过 {MAX_FRONTMATTER_KEYS} 上限"),
            });
        }

        let rest = strip_inline_yaml_comment(raw_rest).trim();
        if let Some(reason) = contains_forbidden_yaml_token(rest) {
            return Err(MarkdownError::ForbiddenYamlConstruct {
                path: path.to_string(),
                reason: reason.to_string(),
            });
        }

        if rest.is_empty() {
            // Look ahead: block sequence (`- item`), nested mapping (`  k: v`), or null.
            let mut items = Vec::new();
            let mut is_nested_map = false;
            let mut j = idx + 1;
            while j < lines.len() {
                let next_raw = lines[j];
                let next_trim = next_raw.trim();
                if next_trim.is_empty() || next_trim.starts_with('#') {
                    j += 1;
                    continue;
                }
                if !next_raw.starts_with([' ', '\t'])
                    && !next_trim.starts_with("- ")
                    && next_trim != "-"
                {
                    break;
                }
                if let Some(reason) = contains_forbidden_yaml_token(next_trim) {
                    return Err(MarkdownError::ForbiddenYamlConstruct {
                        path: path.to_string(),
                        reason: reason.to_string(),
                    });
                }
                if let Some(after_dash) = next_trim.strip_prefix("- ") {
                    let val = parse_yaml_scalar(after_dash, path, j + 1)?;
                    if items.len() >= MAX_FRONTMATTER_ARRAY_ITEMS {
                        return Err(MarkdownError::ForbiddenYamlConstruct {
                            path: path.to_string(),
                            reason: format!("数组元素超过 {MAX_FRONTMATTER_ARRAY_ITEMS} 上限"),
                        });
                    }
                    items.push(val.to_display_string());
                } else if next_trim == "-" {
                    items.push(String::new());
                } else {
                    is_nested_map = true;
                }
                j += 1;
            }
            if is_nested_map {
                skipped_keys.push(key);
            } else if !items.is_empty() {
                map.insert(key, FrontmatterValue::StringArray(items));
            } else {
                map.insert(key, FrontmatterValue::Null);
            }
            idx = j;
            continue;
        }

        if rest.starts_with('{') {
            // Nested inline YAML mapping: preserve as skipped key without crashing.
            skipped_keys.push(key);
            idx += 1;
            continue;
        }

        if rest.starts_with('[') {
            let arr = parse_inline_yaml_array(rest, path, line_no)?;
            map.insert(key, FrontmatterValue::StringArray(arr));
            idx += 1;
            continue;
        }

        // Block folded/literal strings (`|` or `>`): collect indented lines into a multiline string.
        if rest == "|" || rest == "|-" || rest == ">" || rest == ">-" {
            let mut block_lines = Vec::new();
            let mut j = idx + 1;
            let mut indent: Option<usize> = None;
            while j < lines.len() {
                let next_raw = lines[j];
                if next_raw.trim().is_empty() {
                    block_lines.push(String::new());
                    j += 1;
                    continue;
                }
                let leading_spaces = next_raw.chars().take_while(|c| *c == ' ').count();
                if leading_spaces == 0 {
                    break;
                }
                let base = *indent.get_or_insert(leading_spaces);
                let slice_at = leading_spaces.min(base);
                block_lines.push(next_raw[slice_at..].to_string());
                j += 1;
            }
            let joined = if rest.starts_with('>') {
                block_lines.join(" ")
            } else {
                block_lines.join("\n")
            };
            map.insert(key, FrontmatterValue::String(joined));
            idx = j;
            continue;
        }

        let val = parse_yaml_scalar(rest, path, line_no)?;
        map.insert(key, val);
        idx += 1;
    }

    Ok((map, skipped_keys))
}

fn yaml_quote_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn format_yaml_scalar_value(val: &FrontmatterValue) -> String {
    match val {
        FrontmatterValue::Null => "null".to_string(),
        FrontmatterValue::Bool(b) => b.to_string(),
        FrontmatterValue::Int(i) => i.to_string(),
        FrontmatterValue::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{f:.0}")
            } else {
                format!("{f}")
            }
        }
        FrontmatterValue::String(s) => {
            let needs_quotes = s.is_empty()
                || s != s.trim()
                || matches!(s.as_str(), "true" | "false" | "null" | "~")
                || s.parse::<f64>().is_ok()
                || s.chars().any(|c| {
                    matches!(
                        c,
                        ':' | '#'
                            | '"'
                            | '\''
                            | '\n'
                            | '\r'
                            | '\t'
                            | '['
                            | ']'
                            | '{'
                            | '}'
                            | '&'
                            | '*'
                            | '!'
                            | '|'
                            | '>'
                            | ','
                    )
                });
            if needs_quotes {
                yaml_quote_string(s)
            } else {
                s.clone()
            }
        }
        FrontmatterValue::StringArray(items) => {
            if items.is_empty() {
                "[]".to_string()
            } else {
                let mut block = String::new();
                for item in items {
                    block.push_str("\n  - ");
                    block.push_str(&format_yaml_scalar_value(&FrontmatterValue::String(
                        item.clone(),
                    )));
                }
                block
            }
        }
    }
}

/// Serialize a flat frontmatter map cleanly as Obsidian-compatible YAML Frontmatter.
#[must_use]
pub fn serialize_frontmatter(map: &BTreeMap<String, FrontmatterValue>) -> String {
    let mut out = String::from("---\n");
    // Emit Holm metadata keys first for readability.
    let priority = ["holm_island_id", "holm_entity", "holm_record_id", "title"];
    let mut written = BTreeSet::new();
    for key in priority {
        if let Some(val) = map.get(key) {
            out.push_str(key);
            out.push(':');
            match val {
                FrontmatterValue::StringArray(items) if !items.is_empty() => {
                    out.push_str(&format_yaml_scalar_value(val));
                }
                _ => {
                    out.push(' ');
                    out.push_str(&format_yaml_scalar_value(val));
                }
            }
            out.push('\n');
            written.insert(key);
        }
    }
    for (key, val) in map {
        if written.contains(key.as_str()) {
            continue;
        }
        out.push_str(key);
        out.push(':');
        match val {
            FrontmatterValue::StringArray(items) if !items.is_empty() => {
                out.push_str(&format_yaml_scalar_value(val));
            }
            _ => {
                out.push(' ');
                out.push_str(&format_yaml_scalar_value(val));
            }
        }
        out.push('\n');
    }
    out.push_str("---\n");
    out
}

// ---------------------------------------------------------------------------
// Tag & [[wikilink]] extraction
// ---------------------------------------------------------------------------

/// Extract Obsidian `[[target]]` and `[[target|alias]]` links outside code blocks.
#[must_use]
pub fn extract_wikilinks(body: &str) -> Vec<WikiLink> {
    let mut links = Vec::new();
    let mut in_fence = false;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let mut rest = line;
        while let Some(start) = rest.find("[[") {
            let after_start = &rest[start + 2..];
            let Some(end) = after_start.find("]]") else {
                break;
            };
            let inside = after_start[..end].trim();
            if !inside.is_empty() && !inside.contains('\n') {
                let (target, alias) = match inside.split_once('|') {
                    Some((t, a)) => {
                        let t_trim = t.trim().to_string();
                        let a_trim = a.trim().to_string();
                        (
                            t_trim,
                            if a_trim.is_empty() {
                                None
                            } else {
                                Some(a_trim)
                            },
                        )
                    }
                    None => (inside.to_string(), None),
                };
                if !target.is_empty() {
                    links.push(WikiLink { target, alias });
                }
            }
            rest = &after_start[end + 2..];
        }
    }
    links
}

/// Extract inline `#tags` / `#标签` outside fenced code blocks, inline backticks, and Markdown headings.
#[must_use]
pub fn extract_inline_tags(body: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut tags = Vec::new();
    let mut in_fence = false;

    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let mut in_code = false;
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '`' {
                in_code = !in_code;
                i += 1;
                continue;
            }
            if !in_code && ch == '#' {
                let prev_ok = i == 0
                    || chars[i - 1].is_whitespace()
                    || matches!(chars[i - 1], ',' | '，' | ';' | '；' | '(' | '（');
                let next_ok =
                    i + 1 < chars.len() && !chars[i + 1].is_whitespace() && chars[i + 1] != '#';
                if prev_ok && next_ok {
                    let mut j = i + 1;
                    while j < chars.len() {
                        let c = chars[j];
                        let is_tag_char = c.is_alphanumeric()
                            || matches!(c, '_' | '-' | '/')
                            || (!c.is_ascii() && !c.is_whitespace() && !is_cjk_punct(c));
                        if is_tag_char {
                            j += 1;
                        } else {
                            break;
                        }
                    }
                    let tag: String = chars[i + 1..j].iter().collect();
                    // Ignore pure digits (e.g. `#123`) as tags.
                    if !tag.is_empty()
                        && !tag.chars().all(|c| c.is_ascii_digit())
                        && seen.insert(tag.clone())
                    {
                        tags.push(tag);
                    }
                    i = j;
                    continue;
                }
            }
            i += 1;
        }
    }
    tags
}

fn is_cjk_punct(c: char) -> bool {
    matches!(
        c,
        '，' | '。'
            | '！'
            | '？'
            | '；'
            | '：'
            | '、'
            | '“'
            | '”'
            | '‘'
            | '’'
            | '（'
            | '）'
            | '【'
            | '】'
            | '《'
            | '》'
            | '·'
            | '—'
            | '…'
            | '」'
            | '「'
    )
}

fn merge_tags(frontmatter: &BTreeMap<String, FrontmatterValue>, body: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    if let Some(fm_tags) = frontmatter.get("tags") {
        match fm_tags {
            FrontmatterValue::StringArray(items) => {
                for item in items {
                    let clean = item.trim().trim_start_matches('#').to_string();
                    if !clean.is_empty() && seen.insert(clean.clone()) {
                        out.push(clean);
                    }
                }
            }
            FrontmatterValue::String(single) => {
                for part in single.split([',', '，']) {
                    let clean = part.trim().trim_start_matches('#').to_string();
                    if !clean.is_empty() && seen.insert(clean.clone()) {
                        out.push(clean);
                    }
                }
            }
            _ => {}
        }
    }
    for tag in extract_inline_tags(body) {
        if seen.insert(tag.clone()) {
            out.push(tag);
        }
    }
    out
}

/// Parse a Markdown document from UTF-8 text (stripping BOM if present).
pub fn parse_markdown_note(
    rel_path: &str,
    raw_text: &str,
) -> Result<ParsedMarkdownNote, MarkdownError> {
    let clean = strip_utf8_bom(raw_text);
    let raw_hash = simple_sha256_hex(clean.as_bytes());
    let (fm_opt, body) = split_frontmatter(clean)?;
    let (frontmatter, skipped_keys) = match fm_opt {
        Some(fm) => parse_frontmatter(fm, rel_path)?,
        None => (BTreeMap::new(), Vec::new()),
    };
    let tags = merge_tags(&frontmatter, body);
    let wikilinks = extract_wikilinks(body);
    Ok(ParsedMarkdownNote {
        rel_path: rel_path.to_string(),
        frontmatter,
        skipped_keys,
        body: body.to_string(),
        tags,
        wikilinks,
        raw_hash,
    })
}

// ---------------------------------------------------------------------------
// Folder walking with strict security & bomb limits
// ---------------------------------------------------------------------------

/// Safely scan all `.md` files inside `root`, rejecting symlink files/subdirectories,
/// enforcing `MAX_MD_FILE_BYTES`, `MAX_MD_FILES`, `MAX_MD_TOTAL_BYTES`, and friendly UTF-8 errors.
pub fn read_markdown_folder(root: &Path) -> Result<MarkdownFolderData, MarkdownError> {
    let canonical_root = validate_sync_root(root)?;
    let mut notes = Vec::new();
    let mut warnings = Vec::new();
    let mut skipped_count = 0u32;
    let mut total_bytes = 0usize;

    let mut stack = vec![canonical_root.clone()];
    while let Some(dir) = stack.pop() {
        let read_dir = fs::read_dir(&dir).map_err(|err| MarkdownError::Io {
            path: dir.to_string_lossy().to_string(),
            message: err.to_string(),
        })?;
        let mut entries = Vec::new();
        for item in read_dir {
            let entry = item.map_err(|err| MarkdownError::Io {
                path: dir.to_string_lossy().to_string(),
                message: err.to_string(),
            })?;
            entries.push(entry);
        }
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();
            let display = path.to_string_lossy().to_string();
            let meta = fs::symlink_metadata(&path).map_err(|err| MarkdownError::Io {
                path: display.clone(),
                message: err.to_string(),
            })?;
            if meta.file_type().is_symlink() {
                return Err(MarkdownError::SymlinkRejected { path: display });
            }
            if meta.is_dir() {
                // Skip hidden directories (e.g. `.obsidian`, `.git`, `.trash`) cleanly after symlink check.
                if file_name.starts_with('.') {
                    continue;
                }
                let canon_sub = fs::canonicalize(&path).map_err(|err| MarkdownError::Io {
                    path: display.clone(),
                    message: err.to_string(),
                })?;
                if !canon_sub.starts_with(&canonical_root) {
                    return Err(MarkdownError::PathTraversal { path: display });
                }
                stack.push(canon_sub);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            // Skip Holm internal temp/index files and non-.md files.
            if file_name == HOLM_INDEX_FILENAME || file_name.ends_with(".holm.tmp") {
                continue;
            }
            let is_md = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("md"));
            if !is_md {
                continue;
            }

            if notes.len() >= MAX_MD_FILES {
                return Err(MarkdownError::TooManyFiles {
                    actual: notes.len() + 1,
                    max: MAX_MD_FILES,
                });
            }
            let file_len = usize::try_from(meta.len()).unwrap_or(usize::MAX);
            if file_len > MAX_MD_FILE_BYTES {
                skipped_count += 1;
                warnings.push(format!(
                    "已跳过超大文件 `{file_name}`（{} KiB > {} KiB 上限）",
                    file_len / 1024,
                    MAX_MD_FILE_BYTES / 1024
                ));
                continue;
            }
            if total_bytes.saturating_add(file_len) > MAX_MD_TOTAL_BYTES {
                return Err(MarkdownError::TotalSizeExceeded {
                    actual: total_bytes.saturating_add(file_len),
                    max: MAX_MD_TOTAL_BYTES,
                });
            }

            let rel_path = path
                .strip_prefix(&canonical_root)
                .map_err(|_| MarkdownError::PathTraversal {
                    path: display.clone(),
                })?
                .to_string_lossy()
                .replace('\\', "/");

            let bytes = read_file_safe(&path, &canonical_root, MAX_MD_FILE_BYTES)?;
            if bytes.contains(&0) {
                skipped_count += 1;
                warnings.push(format!("已跳过二进制文件 `{rel_path}`"));
                continue;
            }
            let text = std::str::from_utf8(&bytes).map_err(|_| MarkdownError::NonUtf8File {
                path: rel_path.clone(),
            })?;
            total_bytes += bytes.len();

            let parsed = parse_markdown_note(&rel_path, text)?;
            if !parsed.skipped_keys.is_empty() {
                warnings.push(format!(
                    "笔记 `{rel_path}` 中存在复杂嵌套字段已跳过：{}",
                    parsed.skipped_keys.join("、")
                ));
            }
            notes.push(parsed);
        }
    }

    Ok(MarkdownFolderData {
        notes,
        skipped_count,
        warnings,
    })
}

// ---------------------------------------------------------------------------
// Export & Bidirectional Sync
// ---------------------------------------------------------------------------

fn detect_title_and_body_fields(spec: &EntitySpec) -> (Option<String>, Option<String>) {
    let title_candidates = ["title", "name", "heading", "标题", "名称"];
    let title_field = title_candidates
        .iter()
        .find(|c| spec.fields.contains_key(**c))
        .map(|s| (*s).to_string())
        .or_else(|| {
            spec.fields
                .iter()
                .find(|(_, fs)| fs.field_type == FieldType::Text && fs.deprecated_at.is_none())
                .map(|(k, _)| k.clone())
        });

    let body_candidates = [
        "body",
        "content",
        "note",
        "notes",
        "memo",
        "description",
        "正文",
        "备注",
        "内容",
    ];
    let body_field = body_candidates
        .iter()
        .find(|c| spec.fields.contains_key(**c) && Some(**c) != title_field.as_deref())
        .map(|s| (*s).to_string());

    (title_field, body_field)
}

fn canonical_record_hash(record: &SyncRecordData) -> String {
    let encoded = serde_json::to_vec(&record.fields).unwrap_or_default();
    simple_sha256_hex(&encoded)
}

fn render_record_markdown(
    island_id: &str,
    entity: &str,
    record: &SyncRecordData,
    title_field: Option<&str>,
    body_field: Option<&str>,
) -> (String, bool) {
    let mut fm = BTreeMap::new();
    fm.insert(
        "holm_island_id".to_string(),
        FrontmatterValue::String(island_id.to_string()),
    );
    fm.insert(
        "holm_entity".to_string(),
        FrontmatterValue::String(entity.to_string()),
    );
    fm.insert(
        "holm_record_id".to_string(),
        FrontmatterValue::String(record.record_id.clone()),
    );

    let title_str = title_field
        .and_then(|tf| record.fields.get(tf))
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .unwrap_or_default();

    let body_str = body_field
        .and_then(|bf| record.fields.get(bf))
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .unwrap_or_default();

    for (k, v) in &record.fields {
        if Some(k.as_str()) == body_field {
            continue;
        }
        if let Some(fv) = FrontmatterValue::from_json_value(v) {
            fm.insert(k.clone(), fv);
        }
    }

    let mut content = serialize_frontmatter(&fm);
    let mut generated_h1 = false;
    if !title_str.trim().is_empty() {
        let heading = format!("# {}", title_str.trim());
        let body_starts_with_same_h1 = body_str.starts_with(&heading)
            && body_str[heading.len()..]
                .chars()
                .next()
                .is_none_or(|c| c == '\n' || c == '\r');
        if !body_starts_with_same_h1 {
            content.push_str(&heading);
            content.push_str("\n\n");
            generated_h1 = true;
        }
    }
    content.push_str(&body_str);
    if !content.ends_with('\n') && !body_str.is_empty() {
        content.push('\n');
    }
    (content, generated_h1)
}

fn note_to_fields(
    note: &ParsedMarkdownNote,
    entry: Option<&MarkdownIndexEntry>,
    title_field: Option<&str>,
    body_field: Option<&str>,
    spec: &EntitySpec,
) -> BTreeMap<String, serde_json::Value> {
    let mut out = BTreeMap::new();
    for (k, v) in &note.frontmatter {
        if matches!(
            k.as_str(),
            "holm_island_id" | "holm_entity" | "holm_record_id"
        ) {
            continue;
        }
        if spec.fields.contains_key(k) || k == "tags" {
            out.insert(k.clone(), v.to_json_value());
        }
    }
    // Preserve merged tags (frontmatter + inline `#tags`) if schema has `tags`.
    if spec.fields.contains_key("tags") && !note.tags.is_empty() {
        out.insert(
            "tags".to_string(),
            serde_json::Value::Array(
                note.tags
                    .iter()
                    .map(|t| serde_json::Value::String(t.clone()))
                    .collect(),
            ),
        );
    }
    // Recover body cleanly without accidentally stripping a user's real same-name H1.
    let mut clean_body = note.body.as_str();
    let generated_h1 = entry.is_some_and(|e| e.generated_h1);
    if generated_h1 {
        if let Some(rest) = clean_body.strip_prefix("# ") {
            if let Some(nl) = rest.find('\n') {
                let after = &rest[nl + 1..];
                clean_body = after
                    .strip_prefix('\n')
                    .or_else(|| after.strip_prefix("\r\n"))
                    .unwrap_or(after);
            } else {
                clean_body = "";
            }
        }
    }
    // Trim a single synthetic trailing newline added on export ONLY if body didn't originally end with one.
    if let Some(bf) = body_field {
        let val = clean_body.trim_end_matches('\n');
        out.insert(bf.to_string(), serde_json::Value::String(val.to_string()));
    } else if !clean_body.trim().is_empty() && spec.fields.contains_key("note") {
        out.insert(
            "note".to_string(),
            serde_json::Value::String(clean_body.trim_end_matches('\n').to_string()),
        );
    }
    if let Some(tf) = title_field {
        if !out.contains_key(tf) {
            out.insert(
                tf.to_string(),
                serde_json::Value::String(note.inferred_title()),
            );
        }
    }
    out
}

fn load_index(canonical_root: &Path) -> Result<Option<MarkdownIndex>, MarkdownError> {
    let idx_path = canonical_root.join(HOLM_INDEX_FILENAME);
    if !idx_path.exists() {
        return Ok(None);
    }
    let bytes = read_file_safe(&idx_path, canonical_root, MAX_MD_FILE_BYTES * 8)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| MarkdownError::IndexCorrupt {
        message: "索引文件不是合法 UTF-8".to_string(),
    })?;
    let parsed: MarkdownIndex =
        serde_json::from_str(strip_utf8_bom(text)).map_err(|e| MarkdownError::IndexCorrupt {
            message: e.to_string(),
        })?;
    Ok(Some(parsed))
}

fn save_index(canonical_root: &Path, index: &MarkdownIndex) -> Result<(), MarkdownError> {
    let json = serde_json::to_vec_pretty(index).map_err(|e| MarkdownError::IndexCorrupt {
        message: e.to_string(),
    })?;
    let _ = write_file_atomic(canonical_root, HOLM_INDEX_FILENAME, &json)?;
    Ok(())
}

/// Export all provided records into `root_dir` as collision-free `.md` files + `_holm_index.json`.
pub fn export_records_to_markdown_folder(
    root_dir: &Path,
    island_id: &str,
    entity: &str,
    spec: &EntitySpec,
    records: &[SyncRecordData],
    now_ms: i64,
) -> Result<MarkdownSyncReport, MarkdownError> {
    let canonical_root = validate_sync_root(root_dir)?;
    let (title_field, body_field) = detect_title_and_body_fields(spec);
    let mut index = load_index(&canonical_root)?
        .unwrap_or_else(|| MarkdownIndex::new(island_id, entity, now_ms));
    index.island_id = island_id.to_string();
    index.entity = entity.to_string();
    index.updated_at_ms = now_ms;

    let mut used_paths: BTreeSet<String> =
        index.entries.values().map(|e| e.rel_path.clone()).collect();
    let mut report = MarkdownSyncReport::default();

    for rec in records {
        let title_hint = title_field
            .as_deref()
            .and_then(|tf| rec.fields.get(tf))
            .and_then(|v| v.as_str())
            .unwrap_or("note");
        let rel_path = if let Some(existing) = index.entries.get(&rec.record_id) {
            existing.rel_path.clone()
        } else {
            allocate_note_filename(title_hint, &rec.record_id, &mut used_paths)
        };

        let target = resolve_safe_child_path(&canonical_root, &rel_path)?;
        // Never silently overwrite an unrelated user note lacking `holm_record_id`.
        if target.exists() {
            let existing_bytes = read_file_safe(&target, &canonical_root, MAX_MD_FILE_BYTES)?;
            let existing_text =
                std::str::from_utf8(&existing_bytes).map_err(|_| MarkdownError::NonUtf8File {
                    path: rel_path.clone(),
                })?;
            let existing_note = parse_markdown_note(&rel_path, existing_text)?;
            if existing_note.holm_record_id() != Some(rec.record_id.as_str()) {
                return Err(MarkdownError::UnrelatedFileProtected { path: rel_path });
            }
        }

        let (rendered, generated_h1) = render_record_markdown(
            island_id,
            entity,
            rec,
            title_field.as_deref(),
            body_field.as_deref(),
        );
        let file_hash = simple_sha256_hex(rendered.as_bytes());
        let holm_hash = canonical_record_hash(rec);
        let _ = write_file_atomic(&canonical_root, &rel_path, rendered.as_bytes())?;

        index.entries.insert(
            rec.record_id.clone(),
            MarkdownIndexEntry {
                record_id: rec.record_id.clone(),
                rel_path,
                holm_hash,
                file_hash,
                holm_updated_at: rec.updated_at,
                generated_h1,
                title_field: title_field.clone(),
                body_field: body_field.clone(),
            },
        );
        report.exported_count += 1;
    }

    save_index(&canonical_root, &index)?;
    Ok(report)
}

/// Perform 3-way bidirectional sync between `records` in Holm and `.md` files in `root_dir`.
///
/// Leaves untouched files strictly untouched (0 unnecessary writes).
pub fn sync_markdown_folder(
    root_dir: &Path,
    island_id: &str,
    entity: &str,
    spec: &EntitySpec,
    records: &[SyncRecordData],
    policy: MarkdownConflictPolicy,
    now_ms: i64,
) -> Result<MarkdownSyncOutcome, MarkdownError> {
    let canonical_root = validate_sync_root(root_dir)?;
    let folder = read_markdown_folder(&canonical_root)?;
    let (title_field, body_field) = detect_title_and_body_fields(spec);

    let mut index = load_index(&canonical_root)?
        .unwrap_or_else(|| MarkdownIndex::new(island_id, entity, now_ms));
    index.updated_at_ms = now_ms;

    let mut report = MarkdownSyncReport {
        skipped_count: folder.skipped_count,
        warnings: folder.warnings,
        ..MarkdownSyncReport::default()
    };
    let mut upserts_to_holm = Vec::new();

    let records_by_id: BTreeMap<&str, &SyncRecordData> =
        records.iter().map(|r| (r.record_id.as_str(), r)).collect();

    let mut notes_by_id: BTreeMap<String, &ParsedMarkdownNote> = BTreeMap::new();
    let mut unmanaged_notes: Vec<&ParsedMarkdownNote> = Vec::new();
    let mut used_paths: BTreeSet<String> =
        folder.notes.iter().map(|n| n.rel_path.clone()).collect();

    for note in &folder.notes {
        if let Some(rec_id) = note.holm_record_id() {
            if let Some(note_island) = note.holm_island_id() {
                if note_island != island_id {
                    report.skipped_count += 1;
                    report
                        .warnings
                        .push(format!("跳过属于其他小岛的笔记：`{}`", note.rel_path));
                    continue;
                }
            }
            notes_by_id.insert(rec_id.to_string(), note);
        } else {
            unmanaged_notes.push(note);
        }
    }

    // 1. Reconcile records existing in Holm.
    for rec in records {
        let holm_hash = canonical_record_hash(rec);
        let idx_entry = index.entries.get(&rec.record_id).cloned();
        let disk_note = notes_by_id.remove(&rec.record_id);

        match (idx_entry, disk_note) {
            (Some(entry), Some(note)) => {
                let holm_changed = holm_hash != entry.holm_hash;
                let file_changed = note.raw_hash != entry.file_hash;
                if !holm_changed && !file_changed {
                    // Unchanged on both sides: strictly 0 writes.
                    continue;
                } else if holm_changed && !file_changed {
                    let (rendered, generated_h1) = render_record_markdown(
                        island_id,
                        entity,
                        rec,
                        title_field.as_deref(),
                        body_field.as_deref(),
                    );
                    let new_file_hash = simple_sha256_hex(rendered.as_bytes());
                    let _ =
                        write_file_atomic(&canonical_root, &entry.rel_path, rendered.as_bytes())?;
                    index.entries.insert(
                        rec.record_id.clone(),
                        MarkdownIndexEntry {
                            holm_hash,
                            file_hash: new_file_hash,
                            holm_updated_at: rec.updated_at,
                            generated_h1,
                            ..entry
                        },
                    );
                    report.exported_count += 1;
                } else if !holm_changed && file_changed {
                    let fields = note_to_fields(
                        note,
                        Some(&entry),
                        title_field.as_deref(),
                        body_field.as_deref(),
                        spec,
                    );
                    upserts_to_holm.push(MarkdownRecordUpsert {
                        existing_record_id: Some(rec.record_id.clone()),
                        rel_path: note.rel_path.clone(),
                        fields,
                        body: note.body.clone(),
                        tags: note.tags.clone(),
                        wikilinks: note.wikilinks.clone(),
                        skipped_keys: note.skipped_keys.clone(),
                    });
                    index.entries.insert(
                        rec.record_id.clone(),
                        MarkdownIndexEntry {
                            file_hash: note.raw_hash.clone(),
                            ..entry
                        },
                    );
                    report.imported_count += 1;
                    report.updated_count += 1;
                } else {
                    // True 3-way conflict: both Holm and the Markdown file changed!
                    report.conflict_paths.push(note.rel_path.clone());
                    match policy {
                        MarkdownConflictPolicy::PreferFile => {
                            let fields = note_to_fields(
                                note,
                                Some(&entry),
                                title_field.as_deref(),
                                body_field.as_deref(),
                                spec,
                            );
                            upserts_to_holm.push(MarkdownRecordUpsert {
                                existing_record_id: Some(rec.record_id.clone()),
                                rel_path: note.rel_path.clone(),
                                fields,
                                body: note.body.clone(),
                                tags: note.tags.clone(),
                                wikilinks: note.wikilinks.clone(),
                                skipped_keys: note.skipped_keys.clone(),
                            });
                            index.entries.insert(
                                rec.record_id.clone(),
                                MarkdownIndexEntry {
                                    file_hash: note.raw_hash.clone(),
                                    ..entry
                                },
                            );
                            report.imported_count += 1;
                            report.updated_count += 1;
                        }
                        MarkdownConflictPolicy::PreferHolm => {
                            let (rendered, generated_h1) = render_record_markdown(
                                island_id,
                                entity,
                                rec,
                                title_field.as_deref(),
                                body_field.as_deref(),
                            );
                            let new_file_hash = simple_sha256_hex(rendered.as_bytes());
                            let _ = write_file_atomic(
                                &canonical_root,
                                &entry.rel_path,
                                rendered.as_bytes(),
                            )?;
                            index.entries.insert(
                                rec.record_id.clone(),
                                MarkdownIndexEntry {
                                    holm_hash,
                                    file_hash: new_file_hash,
                                    holm_updated_at: rec.updated_at,
                                    generated_h1,
                                    ..entry
                                },
                            );
                            report.exported_count += 1;
                            report.updated_count += 1;
                        }
                        MarkdownConflictPolicy::Skip => {
                            report.skipped_count += 1;
                        }
                    }
                }
            }
            (None, Some(note)) => {
                // Record exists in both Holm and disk without prior index entry: treat as conflict.
                report.conflict_paths.push(note.rel_path.clone());
                match policy {
                    MarkdownConflictPolicy::PreferFile => {
                        let fields = note_to_fields(
                            note,
                            None,
                            title_field.as_deref(),
                            body_field.as_deref(),
                            spec,
                        );
                        upserts_to_holm.push(MarkdownRecordUpsert {
                            existing_record_id: Some(rec.record_id.clone()),
                            rel_path: note.rel_path.clone(),
                            fields,
                            body: note.body.clone(),
                            tags: note.tags.clone(),
                            wikilinks: note.wikilinks.clone(),
                            skipped_keys: note.skipped_keys.clone(),
                        });
                        report.imported_count += 1;
                    }
                    MarkdownConflictPolicy::PreferHolm => {
                        let (rendered, generated_h1) = render_record_markdown(
                            island_id,
                            entity,
                            rec,
                            title_field.as_deref(),
                            body_field.as_deref(),
                        );
                        let new_file_hash = simple_sha256_hex(rendered.as_bytes());
                        let _ = write_file_atomic(
                            &canonical_root,
                            &note.rel_path,
                            rendered.as_bytes(),
                        )?;
                        index.entries.insert(
                            rec.record_id.clone(),
                            MarkdownIndexEntry {
                                record_id: rec.record_id.clone(),
                                rel_path: note.rel_path.clone(),
                                holm_hash,
                                file_hash: new_file_hash,
                                holm_updated_at: rec.updated_at,
                                generated_h1,
                                title_field: title_field.clone(),
                                body_field: body_field.clone(),
                            },
                        );
                        report.exported_count += 1;
                    }
                    MarkdownConflictPolicy::Skip => {
                        report.skipped_count += 1;
                    }
                }
            }
            (_, None) => {
                // New record in Holm (or file removed on disk): write new collision-free file.
                let title_hint = title_field
                    .as_deref()
                    .and_then(|tf| rec.fields.get(tf))
                    .and_then(|v| v.as_str())
                    .unwrap_or("note");
                let rel_path = allocate_note_filename(title_hint, &rec.record_id, &mut used_paths);
                let (rendered, generated_h1) = render_record_markdown(
                    island_id,
                    entity,
                    rec,
                    title_field.as_deref(),
                    body_field.as_deref(),
                );
                let new_file_hash = simple_sha256_hex(rendered.as_bytes());
                let _ = write_file_atomic(&canonical_root, &rel_path, rendered.as_bytes())?;
                index.entries.insert(
                    rec.record_id.clone(),
                    MarkdownIndexEntry {
                        record_id: rec.record_id.clone(),
                        rel_path,
                        holm_hash,
                        file_hash: new_file_hash,
                        holm_updated_at: rec.updated_at,
                        generated_h1,
                        title_field: title_field.clone(),
                        body_field: body_field.clone(),
                    },
                );
                report.exported_count += 1;
            }
        }
    }

    // 2. Managed notes on disk whose `record_id` is absent from current Holm records.
    for (rec_id, note) in notes_by_id {
        if !records_by_id.contains_key(rec_id.as_str()) {
            let fields = note_to_fields(
                note,
                None,
                title_field.as_deref(),
                body_field.as_deref(),
                spec,
            );
            upserts_to_holm.push(MarkdownRecordUpsert {
                existing_record_id: None,
                rel_path: note.rel_path.clone(),
                fields,
                body: note.body.clone(),
                tags: note.tags.clone(),
                wikilinks: note.wikilinks.clone(),
                skipped_keys: note.skipped_keys.clone(),
            });
            report.imported_count += 1;
        }
    }

    // 3. New unmanaged Obsidian notes (never silently overwritten on disk).
    for note in unmanaged_notes {
        let fields = note_to_fields(
            note,
            None,
            title_field.as_deref(),
            body_field.as_deref(),
            spec,
        );
        upserts_to_holm.push(MarkdownRecordUpsert {
            existing_record_id: None,
            rel_path: note.rel_path.clone(),
            fields,
            body: note.body.clone(),
            tags: note.tags.clone(),
            wikilinks: note.wikilinks.clone(),
            skipped_keys: note.skipped_keys.clone(),
        });
        report.imported_count += 1;
    }

    save_index(&canonical_root, &index)?;
    Ok(MarkdownSyncOutcome {
        report,
        upserts_to_holm,
        index,
    })
}

/// Convert a Holm `HolmValue` into a `serde_json::Value` for sync export.
#[must_use]
pub fn holm_value_to_sync_json(val: &HolmValue) -> serde_json::Value {
    match val {
        HolmValue::Null => serde_json::Value::Null,
        HolmValue::Bool(b) => serde_json::Value::Bool(*b),
        HolmValue::Int(i) => serde_json::Value::Number((*i).into()),
        HolmValue::Float(f) => serde_json::Number::from_f64(*f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        HolmValue::Text(s) => serde_json::Value::String(s.clone()),
        HolmValue::TimestampMs(ms) => serde_json::Value::Number((*ms).into()),
    }
}

// ---------------------------------------------------------------------------
// Compact pure-Rust SHA-256 (FIPS 180-4) for zero-dep deterministic hashing
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// Compute a lowercase hex SHA-256 digest without pulling external crypto crates.
#[must_use]
pub fn simple_sha256_hex(input: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (input.len() as u64) * 8;
    let mut padded = input.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_ir::FieldSpec;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("holm_md_test_{label}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn note_entity_spec() -> EntitySpec {
        let mut fields = BTreeMap::new();
        for (k, ft) in [
            ("title", FieldType::Text),
            ("body", FieldType::Text),
            ("tags", FieldType::Text),
            ("category", FieldType::Text),
            ("rating", FieldType::Number),
        ] {
            fields.insert(
                k.to_string(),
                FieldSpec {
                    field_type: ft,
                    required: false,
                    default: None,
                    min: None,
                    max: None,
                    enum_values: None,
                    enum_labels: None,
                    index_slot: None,
                    deprecated_at: None,
                    system: false,
                },
            );
        }
        EntitySpec {
            label: Some("笔记".to_string()),
            fields,
        }
    }

    #[test]
    fn tc_v050_09_roundtrip_10_notes_with_emoji_duplicates_h1_tags_wikilinks() {
        let dir = make_temp_dir("tc09");
        let spec = note_entity_spec();

        let records: Vec<SyncRecordData> = (0..10)
            .map(|i| {
                let mut fields = BTreeMap::new();
                // Duplicate titles to test collision-free `<slug>-<short_id>.md`.
                let title = if i < 3 {
                    "咖啡笔记 ☕".to_string()
                } else {
                    format!("读书摘录 {i}: \"光与影\"")
                };
                let body = if i == 0 {
                    // Same-name H1 inside the user's actual body!
                    "# 咖啡笔记 ☕\n\n第一行正文 #手冲 #咖啡/浅烘\n第二行引用 [[埃塞俄比亚|耶加雪菲]] 与 [[器具清单]]。\n特殊引号 \"hello\" : colon".to_string()
                } else {
                    format!("多行正文 #{i}段\n包含 emoji 🌿✨ 与 [[关联笔记_{i}]]\n#标签_{i} \"quoted: yes\"")
                };
                fields.insert("title".to_string(), serde_json::json!(title));
                fields.insert("body".to_string(), serde_json::json!(body));
                fields.insert("tags".to_string(), serde_json::json!(["生活", "灵感"]));
                fields.insert("category".to_string(), serde_json::json!("日常"));
                fields.insert("rating".to_string(), serde_json::json!(i + 1));
                SyncRecordData {
                    record_id: format!("01JABCDEFGH0000000000000{i:02}"),
                    updated_at: 1_766_200_000_000 + i as i64,
                    fields,
                }
            })
            .collect();

        let export_report = export_records_to_markdown_folder(
            &dir,
            "island_md",
            "note",
            &spec,
            &records,
            1_766_200_000_000,
        )
        .unwrap();
        assert_eq!(export_report.exported_count, 10);

        // Ensure 10 distinct `.md` files + `_holm_index.json` and zero `.tmp` leftovers.
        let mut md_files = Vec::new();
        let mut has_index = false;
        let mut has_tmp = false;
        for entry in fs::read_dir(&dir).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().to_string();
            if name == HOLM_INDEX_FILENAME {
                has_index = true;
            } else if name.ends_with(".holm.tmp") {
                has_tmp = true;
            } else if name.ends_with(".md") {
                md_files.push(name);
            }
        }
        assert_eq!(md_files.len(), 10);
        assert!(has_index);
        assert!(!has_tmp);

        // Re-import via sync and verify 0 changes and 0 data loss.
        let folder = read_markdown_folder(&dir).unwrap();
        assert_eq!(folder.notes.len(), 10);
        let note0 = folder
            .notes
            .iter()
            .find(|n| n.holm_record_id() == Some(records[0].record_id.as_str()))
            .unwrap();
        assert!(note0.tags.contains(&"生活".to_string()));
        assert!(note0.tags.contains(&"手冲".to_string()));
        assert!(note0.tags.contains(&"咖啡/浅烘".to_string()));
        assert_eq!(note0.wikilinks.len(), 2);
        assert_eq!(note0.wikilinks[0].target, "埃塞俄比亚");
        assert_eq!(note0.wikilinks[0].alias.as_deref(), Some("耶加雪菲"));
        assert!(note0.body.starts_with("# 咖啡笔记 ☕"));
        assert!(note0.body.contains("特殊引号 \"hello\" : colon"));

        let noop = sync_markdown_folder(
            &dir,
            "island_md",
            "note",
            &spec,
            &records,
            MarkdownConflictPolicy::Skip,
            1_766_200_000_100,
        )
        .unwrap();
        assert_eq!(noop.report.exported_count, 0);
        assert_eq!(noop.report.imported_count, 0);
        assert!(noop.report.conflict_paths.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tc_v050_10_bidirectional_conflict_three_policies() {
        let dir = make_temp_dir("tc10");
        let spec = note_entity_spec();

        let mut records: Vec<SyncRecordData> = (0..10)
            .map(|i| {
                let mut fields = BTreeMap::new();
                fields.insert("title".to_string(), serde_json::json!(format!("条目 {i}")));
                fields.insert(
                    "body".to_string(),
                    serde_json::json!(format!("原始内容 {i}")),
                );
                SyncRecordData {
                    record_id: format!("01JCONFLICT000000000000{i:02}"),
                    updated_at: 1_766_200_000_000,
                    fields,
                }
            })
            .collect();

        export_records_to_markdown_folder(&dir, "isl", "note", &spec, &records, 1_766_200_000_000)
            .unwrap();

        // Modify record 0 on BOTH sides.
        let idx = load_index(&validate_sync_root(&dir).unwrap())
            .unwrap()
            .unwrap();
        let entry0 = idx.entries.get(&records[0].record_id).unwrap();
        let path0 = dir.join(&entry0.rel_path);
        let modified_disk = fs::read_to_string(&path0)
            .unwrap()
            .replace("原始内容 0", "文件端修改 0");
        fs::write(&path0, modified_disk).unwrap();

        records[0]
            .fields
            .insert("body".to_string(), serde_json::json!("Holm 端修改 0"));

        // Policy 1: Skip -> 0 writes, 1 conflict, untouched 9 have 0 writes.
        let skip_res = sync_markdown_folder(
            &dir,
            "isl",
            "note",
            &spec,
            &records,
            MarkdownConflictPolicy::Skip,
            1_766_200_000_200,
        )
        .unwrap();
        assert_eq!(skip_res.report.conflict_paths.len(), 1);
        assert_eq!(skip_res.report.skipped_count, 1);
        assert_eq!(skip_res.report.exported_count, 0);
        assert_eq!(skip_res.report.imported_count, 0);
        assert!(skip_res.upserts_to_holm.is_empty());

        // Policy 2: PreferFile -> produces upsert with file body.
        let saved_idx = fs::read(dir.join(HOLM_INDEX_FILENAME)).unwrap();
        let file_res = sync_markdown_folder(
            &dir,
            "isl",
            "note",
            &spec,
            &records,
            MarkdownConflictPolicy::PreferFile,
            1_766_200_000_300,
        )
        .unwrap();
        assert_eq!(file_res.report.conflict_paths.len(), 1);
        assert_eq!(file_res.upserts_to_holm.len(), 1);
        assert_eq!(
            file_res.upserts_to_holm[0].fields["body"],
            serde_json::json!("文件端修改 0")
        );

        // Policy 3: PreferHolm (from the same conflict snapshot) -> overwrites file atomically with Holm body.
        fs::write(dir.join(HOLM_INDEX_FILENAME), saved_idx).unwrap();
        let holm_res = sync_markdown_folder(
            &dir,
            "isl",
            "note",
            &spec,
            &records,
            MarkdownConflictPolicy::PreferHolm,
            1_766_200_000_400,
        )
        .unwrap();
        assert_eq!(holm_res.report.conflict_paths.len(), 1);
        assert_eq!(holm_res.report.exported_count, 1);
        assert!(fs::read_to_string(&path0)
            .unwrap()
            .contains("Holm 端修改 0"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn tc_v050_11_blocks_traversal_and_symlinks() {
        use std::os::unix::fs::symlink;

        assert!(matches!(
            validate_relative_path("../../etc/passwd"),
            Err(MarkdownError::PathTraversal { .. })
        ));
        assert!(matches!(
            validate_relative_path("a\\b.md"),
            Err(MarkdownError::PathTraversal { .. })
        ));

        let root = make_temp_dir("tc11_root");
        let outside = make_temp_dir("tc11_out");
        let secret = outside.join("secret.md");
        fs::write(&secret, "SECRET").unwrap();

        // Symlink root itself.
        let link_root = std::env::temp_dir().join(format!(
            "holm_md_link_root_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        symlink(&outside, &link_root).unwrap();
        assert!(matches!(
            validate_sync_root(&link_root),
            Err(MarkdownError::SymlinkRejected { .. })
        ));
        let _ = fs::remove_file(&link_root);

        // Embedded symlink file inside root.
        let embedded_file = root.join("evil.md");
        symlink(&secret, &embedded_file).unwrap();
        assert!(matches!(
            read_markdown_folder(&root),
            Err(MarkdownError::SymlinkRejected { .. })
        ));
        let _ = fs::remove_file(&embedded_file);

        // Embedded symlink subdirectory inside root.
        let embedded_dir = root.join("sub");
        symlink(&outside, &embedded_dir).unwrap();
        assert!(matches!(
            read_markdown_folder(&root),
            Err(MarkdownError::SymlinkRejected { .. })
        ));

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn tc_v050_12_blocks_bombs_and_forbidden_yaml() {
        let dir = make_temp_dir("tc12");

        // 1. Oversized single file (600 KiB > 512 KiB) is safely skipped with warning.
        let big = vec![b'a'; 600 * 1024];
        fs::write(dir.join("huge.md"), big).unwrap();
        fs::write(dir.join("ok.md"), "---\ntitle: 正常\n---\n内容\n").unwrap();
        let data = read_markdown_folder(&dir).unwrap();
        assert_eq!(data.notes.len(), 1);
        assert_eq!(data.skipped_count, 1);
        assert!(!data.warnings.is_empty());

        // 2. YAML anchor / alias / custom tag rejected immediately.
        assert!(matches!(
            parse_markdown_note("bomb.md", "---\na: &anchor [lol]\nb: *anchor\n---\n"),
            Err(MarkdownError::ForbiddenYamlConstruct { .. })
        ));
        assert!(matches!(
            parse_markdown_note("tag.md", "---\na: !custom foo\n---\n"),
            Err(MarkdownError::ForbiddenYamlConstruct { .. })
        ));

        // 3. BOM stripping + non-UTF-8 friendly error.
        let bom_note =
            parse_markdown_note("bom.md", "\u{FEFF}---\ntitle: \"BOM: ok\"\n---\n正文\n").unwrap();
        assert_eq!(bom_note.inferred_title(), "BOM: ok");
        let gbk_dir = make_temp_dir("tc12_gbk");
        fs::write(gbk_dir.join("bad.md"), b"\xc3\xfb\xb3\xc6").unwrap();
        assert!(matches!(
            read_markdown_folder(&gbk_dir),
            Err(MarkdownError::NonUtf8File { .. })
        ));

        // 4. More than MAX_MD_FILES rejected cleanly.
        let bomb_dir = make_temp_dir("tc12_many");
        for i in 0..=MAX_MD_FILES {
            fs::write(bomb_dir.join(format!("n_{i}.md")), "hi").unwrap();
        }
        assert!(matches!(
            read_markdown_folder(&bomb_dir),
            Err(MarkdownError::TooManyFiles { .. })
        ));

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&gbk_dir);
        let _ = fs::remove_dir_all(&bomb_dir);
    }

    #[test]
    fn protects_unrelated_note_from_overwrite() {
        let dir = make_temp_dir("unrelated");
        let spec = note_entity_spec();
        let rec = SyncRecordData {
            record_id: "01JPROTECTED00000000000001".to_string(),
            updated_at: 1_766_200_000_000,
            fields: BTreeMap::from([("title".to_string(), serde_json::json!("日记"))]),
        };
        let mut used = BTreeSet::new();
        let fname = allocate_note_filename("日记", &rec.record_id, &mut used);
        fs::write(dir.join(&fname), "# 私人日记\n没有 holm_record_id").unwrap();

        assert!(matches!(
            export_records_to_markdown_folder(
                &dir,
                "isl",
                "note",
                &spec,
                &[rec],
                1_766_200_000_000
            ),
            Err(MarkdownError::UnrelatedFileProtected { .. })
        ));
        let _ = fs::remove_dir_all(&dir);
    }
}
