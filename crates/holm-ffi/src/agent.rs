//! Flat UniFFI bindings for HolmAgentCore (v0.5.0 Phase-0).
//!
//! Includes safe root-contained `export_html` and `sync_markdown` confirmation execution
//! (Design v3 P1-2 / P1-3 / P1-4) so `holm-agent-bridge` stays free of `holm-html`.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use holm_agent_bridge::{
    agent_tool_schemas_json as bridge_agent_tool_schemas_json,
    agent_tool_schemas_json_for_mode as bridge_agent_tool_schemas_json_for_mode,
    amount_guard::{evaluate_amount_guard, AmountGuardRequest},
    build_session_entry_context as bridge_build_session_entry_context,
    build_smart_form_prompt_context, dispatch_agent_tool, extract_smart_form_offline,
    pin_widget::{prepare_pin_mini_widget_checked, MiniWidgetPayload},
    render_compact_tools_menu, render_compact_tools_menu_for_mode, undo_agent_action,
    validate_and_merge_smart_form_fill, AgentMarkdownConflictPolicy, AgentPendingItem,
    AgentToolContext, AgentToolProfile, AgentToolSideEffect, AgentUndoEntry, InjectedMemoryRef,
    SessionEntryContext, SessionEntryMode, SessionEntryRequest, SmartFormFieldSource,
    SmartFormMode, AGENT_LOOP_SYSTEM_PROMPT,
};
use holm_expr::EvalClock;
use holm_html::{
    export_island_html as html_export_island, export_island_html_from_ir_with_media,
    HtmlExportMode, HtmlExportOptions, HtmlLocale,
};
use holm_ir::IslandIr;
use holm_runtime::build_resolved_arena;
use holm_runtime::ir_entity_binding;
use holm_runtime::markdown_interop::{
    export_records_to_markdown_folder, sync_markdown_folder, SyncRecordData,
};
use holm_storage::{AgentMessageRow, AgentSessionRow, AgentTodoRow, NewAgentMessage};
use serde_json::Value;

use crate::{FfiMarkdownConflictPolicy, FfiResolvedArena, HolmEngine, HolmFfiError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAgentToolProfile {
    Full,
    Core,
}

impl From<FfiAgentToolProfile> for AgentToolProfile {
    fn from(v: FfiAgentToolProfile) -> Self {
        match v {
            FfiAgentToolProfile::Full => Self::Full,
            FfiAgentToolProfile::Core => Self::Core,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAgentToolSideEffect {
    Read,
    WriteUndoable,
    SandboxPreview,
    BatchConfirm,
}

impl From<AgentToolSideEffect> for FfiAgentToolSideEffect {
    fn from(v: AgentToolSideEffect) -> Self {
        match v {
            AgentToolSideEffect::Read => Self::Read,
            AgentToolSideEffect::WriteUndoable => Self::WriteUndoable,
            AgentToolSideEffect::SandboxPreview => Self::SandboxPreview,
            AgentToolSideEffect::BatchConfirm => Self::BatchConfirm,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentToolContext {
    pub active_island_id: Option<String>,
    pub focused_node_id: Option<String>,
    pub focused_record_id: Option<String>,
    pub attached_image_ref: Option<String>,
    pub allowed_export_roots: Vec<String>,
    pub session_id: Option<String>,
    pub now_ms: i64,
    pub tz_offset_secs: i32,
    pub locale: String,
    pub run_mutation_count: u32,
    pub platform_uses_file_picker: bool,
    pub user_turn_text: Option<String>,
    pub user_turn_has_image: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentSandboxCommitResult {
    pub island_id: String,
    pub rev_id: String,
    pub schema_rev: i64,
    pub summary: String,
    pub is_create: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSessionEntryMode {
    TalkBar,
    CreateIsland,
    ShapeIsland,
    ShapeNode,
    RecordFocus,
}

impl From<FfiSessionEntryMode> for SessionEntryMode {
    fn from(v: FfiSessionEntryMode) -> Self {
        match v {
            FfiSessionEntryMode::TalkBar => Self::TalkBar,
            FfiSessionEntryMode::CreateIsland => Self::CreateIsland,
            FfiSessionEntryMode::ShapeIsland => Self::ShapeIsland,
            FfiSessionEntryMode::ShapeNode => Self::ShapeNode,
            FfiSessionEntryMode::RecordFocus => Self::RecordFocus,
        }
    }
}

impl From<SessionEntryMode> for FfiSessionEntryMode {
    fn from(v: SessionEntryMode) -> Self {
        match v {
            SessionEntryMode::TalkBar => Self::TalkBar,
            SessionEntryMode::CreateIsland => Self::CreateIsland,
            SessionEntryMode::ShapeIsland => Self::ShapeIsland,
            SessionEntryMode::ShapeNode => Self::ShapeNode,
            SessionEntryMode::RecordFocus => Self::RecordFocus,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSessionEntryRequest {
    pub mode: FfiSessionEntryMode,
    pub active_island_id: Option<String>,
    pub focused_node_id: Option<String>,
    pub focused_record_id: Option<String>,
    pub focused_entity: Option<String>,
    pub focused_display_label: Option<String>,
    pub include_memories: bool,
    pub locale: String,
    pub now_ms: i64,
    pub tz_offset_secs: i32,
}

impl From<FfiSessionEntryRequest> for SessionEntryRequest {
    fn from(v: FfiSessionEntryRequest) -> Self {
        Self {
            mode: v.mode.into(),
            active_island_id: v.active_island_id,
            focused_node_id: v.focused_node_id,
            focused_record_id: v.focused_record_id,
            focused_entity: v.focused_entity,
            focused_display_label: v.focused_display_label,
            include_memories: v.include_memories,
            locale: v.locale,
            now_ms: v.now_ms,
            tz_offset_secs: v.tz_offset_secs,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiInjectedMemoryRef {
    pub memory_id: String,
    pub category: String,
    pub content: String,
}

impl From<InjectedMemoryRef> for FfiInjectedMemoryRef {
    fn from(v: InjectedMemoryRef) -> Self {
        Self {
            memory_id: v.memory_id,
            category: v.category,
            content: v.content,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSessionEntryContext {
    pub mode: FfiSessionEntryMode,
    pub context_envelope: String,
    pub allowed_tool_names: Vec<String>,
    pub injected_memories: Vec<FfiInjectedMemoryRef>,
    pub active_island_name: Option<String>,
    pub estimated_tokens: u32,
}

impl From<SessionEntryContext> for FfiSessionEntryContext {
    fn from(v: SessionEntryContext) -> Self {
        Self {
            mode: v.mode.into(),
            context_envelope: v.context_envelope,
            allowed_tool_names: v.allowed_tool_names,
            injected_memories: v.injected_memories.into_iter().map(Into::into).collect(),
            active_island_name: v.active_island_name,
            estimated_tokens: v.estimated_tokens,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentToolOutput {
    pub ok: bool,
    pub tool_name: String,
    pub side_effect: FfiAgentToolSideEffect,
    pub payload_json: String,
    pub undo_token: Option<String>,
    pub preview_id: Option<String>,
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentSession {
    pub session_id: String,
    pub island_id: Option<String>,
    pub title: String,
    pub compact_summary: Option<String>,
    pub is_active: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<AgentSessionRow> for FfiAgentSession {
    fn from(v: AgentSessionRow) -> Self {
        Self {
            session_id: v.session_id,
            island_id: v.island_id,
            title: v.title,
            compact_summary: v.compact_summary,
            is_active: v.is_active,
            created_at: v.created_at,
            updated_at: v.updated_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentMessage {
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

impl From<AgentMessageRow> for FfiAgentMessage {
    fn from(v: AgentMessageRow) -> Self {
        Self {
            message_id: v.message_id,
            session_id: v.session_id,
            seq: v.seq,
            role: v.role,
            content_text: v.content_text,
            tool_calls_json: v.tool_calls_json,
            tool_call_id: v.tool_call_id,
            tool_name: v.tool_name,
            ui_meta_json: v.ui_meta_json,
            is_compacted: v.is_compacted,
            created_at: v.created_at,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentTodo {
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

impl From<AgentTodoRow> for FfiAgentTodo {
    fn from(v: AgentTodoRow) -> Self {
        Self {
            todo_id: v.todo_id,
            title: v.title,
            note: v.note,
            island_id: v.island_id,
            due_at_ms: v.due_at_ms,
            status: v.status,
            created_at: v.created_at,
            updated_at: v.updated_at,
            completed_at: v.completed_at,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSmartFormMode {
    FromText,
    CompleteEmpty,
    FromImage,
}

impl From<FfiSmartFormMode> for SmartFormMode {
    fn from(v: FfiSmartFormMode) -> Self {
        match v {
            FfiSmartFormMode::FromText => Self::FromText,
            FfiSmartFormMode::CompleteEmpty => Self::CompleteEmpty,
            FfiSmartFormMode::FromImage => Self::FromImage,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiSmartFormFieldSource {
    Manual,
    Extracted,
    Estimated,
}

impl From<SmartFormFieldSource> for FfiSmartFormFieldSource {
    fn from(v: SmartFormFieldSource) -> Self {
        match v {
            SmartFormFieldSource::Manual => Self::Manual,
            SmartFormFieldSource::Extracted => Self::Extracted,
            SmartFormFieldSource::Estimated => Self::Estimated,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSmartFormFillResult {
    pub result_json: String,
    pub diagnostics: Vec<String>,
    pub is_offline_fallback: bool,
}

/// Explicitly maps `AgentMarkdownConflictPolicy` to `FfiMarkdownConflictPolicy` (`PreferFile`, `PreferHolm`, `Skip`).
fn map_agent_md_policy(p: AgentMarkdownConflictPolicy) -> FfiMarkdownConflictPolicy {
    match p {
        AgentMarkdownConflictPolicy::PreferFile => FfiMarkdownConflictPolicy::PreferFile,
        AgentMarkdownConflictPolicy::PreferHolm => FfiMarkdownConflictPolicy::PreferHolm,
        AgentMarkdownConflictPolicy::Skip => FfiMarkdownConflictPolicy::Skip,
    }
}

/// Validates that `target` has no `..` traversal components, no symlink segments, and resides
/// strictly inside one of `allowed_roots` after canonicalization.
pub fn validate_path_in_allowed_roots(
    target: &str,
    allowed_roots: &[String],
    require_html_ext: bool,
) -> Result<PathBuf, HolmFfiError> {
    if target.trim().is_empty() || allowed_roots.is_empty() {
        return Err(HolmFfiError::InvalidInput {
            message: "target path and allowed_roots must not be empty".to_string(),
        });
    }
    let path = Path::new(target);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(HolmFfiError::InvalidInput {
            message: "path traversal ('..') is forbidden".to_string(),
        });
    }
    if require_html_ext {
        let is_html = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("html"));
        if !is_html {
            return Err(HolmFfiError::InvalidInput {
                message: "export_html target must end with .html".to_string(),
            });
        }
    }

    // Refuse symlinks on the target itself if it already exists.
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(HolmFfiError::InvalidInput {
                message: "refusing to write through a symlink".to_string(),
            });
        }
    }

    let candidate_canonical = if path.exists() {
        fs::canonicalize(path).map_err(|e| HolmFfiError::InvalidInput {
            message: format!("failed to canonicalize target path: {e}"),
        })?
    } else {
        let parent = path.parent().ok_or_else(|| HolmFfiError::InvalidInput {
            message: "target path has no parent directory".to_string(),
        })?;
        let file_name = path.file_name().ok_or_else(|| HolmFfiError::InvalidInput {
            message: "target path has no file name".to_string(),
        })?;
        if let Ok(meta) = fs::symlink_metadata(parent) {
            if meta.file_type().is_symlink() {
                return Err(HolmFfiError::InvalidInput {
                    message: "refusing to write under a symlink directory".to_string(),
                });
            }
        }
        let canon_parent = fs::canonicalize(parent).map_err(|e| HolmFfiError::InvalidInput {
            message: format!("parent directory does not exist or cannot be resolved: {e}"),
        })?;
        canon_parent.join(file_name)
    };

    for root in allowed_roots {
        if let Ok(canon_root) = fs::canonicalize(Path::new(root)) {
            if candidate_canonical.starts_with(&canon_root) {
                return Ok(candidate_canonical);
            }
        }
    }

    Err(HolmFfiError::InvalidInput {
        message: "target path is outside user-authorized root directories".to_string(),
    })
}

fn write_file_no_follow(path: &Path, bytes: &[u8]) -> Result<(), HolmFfiError> {
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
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
    let mut file = opts.open(path).map_err(|e| HolmFfiError::Runtime {
        message: format!("failed to open export file safely: {e}"),
    })?;
    file.write_all(bytes).map_err(|e| HolmFfiError::Runtime {
        message: format!("failed to write export file: {e}"),
    })?;
    file.sync_all().map_err(|e| HolmFfiError::Runtime {
        message: format!("failed to fsync export file: {e}"),
    })?;
    Ok(())
}

#[uniffi::export]
pub fn agent_system_prompt() -> String {
    AGENT_LOOP_SYSTEM_PROMPT.to_string()
}

/// Deterministic G04 amount-clarification guard for the host model loop.
///
/// Returns a JSON object `{action, reason, question, language}`. When
/// `action == "replace"` the host should display `question` as the final reply
/// instead of the model's menu/non-asking text. The guard never writes.
#[uniffi::export]
pub fn agent_amount_clarification_guard(
    user_text: String,
    final_text: String,
    island_id: Option<String>,
    mode: Option<String>,
    write_committed: bool,
) -> String {
    let decision = evaluate_amount_guard(&AmountGuardRequest {
        user_text: &user_text,
        final_text: &final_text,
        island_id: island_id.as_deref(),
        mode: mode.as_deref(),
        write_committed,
    });
    serde_json::to_string(&decision)
        .unwrap_or_else(|_| "{\"action\":\"none\",\"reason\":\"serialize\"}".to_string())
}

#[uniffi::export]
pub fn agent_tool_schemas_json(profile: FfiAgentToolProfile) -> String {
    bridge_agent_tool_schemas_json(profile.into())
}

#[uniffi::export]
pub fn agent_compact_tools_menu(profile: FfiAgentToolProfile) -> String {
    render_compact_tools_menu(profile.into())
}

/// Returns the compact OpenAI-style function tool schema JSON narrowed to `mode`.
#[uniffi::export]
pub fn agent_tool_schemas_json_for_mode(
    profile: FfiAgentToolProfile,
    mode: FfiSessionEntryMode,
) -> String {
    bridge_agent_tool_schemas_json_for_mode(profile.into(), mode.into())
}

/// Returns the compact JSON-protocol tool menu narrowed to `mode`.
#[uniffi::export]
pub fn agent_compact_tools_menu_for_mode(
    profile: FfiAgentToolProfile,
    mode: FfiSessionEntryMode,
) -> String {
    render_compact_tools_menu_for_mode(profile.into(), mode.into())
}

/// Returns the compact OpenAI-style function tool schema JSON for the optional client-side
/// `web_search` tool (pure constant, strictly zero-network).
#[uniffi::export]
pub fn agent_web_search_tool_schema_json() -> String {
    holm_agent_bridge::agent_tools::web_search_tool_schema_json()
}

/// Returns the compact JSON-protocol menu signature for the optional client-side `web_search` tool.
#[uniffi::export]
pub fn agent_web_search_compact_sig() -> String {
    holm_agent_bridge::agent_tools::WEB_SEARCH_COMPACT_SIG.to_string()
}

#[uniffi::export]
impl HolmEngine {
    /// Builds the token-budgeted Turn-1 `SessionEntryContext` envelope + mode-narrowed tool list.
    pub fn build_session_entry_context(
        &self,
        req: FfiSessionEntryRequest,
    ) -> Result<FfiSessionEntryContext, HolmFfiError> {
        let storage = self.lock_storage()?;
        let core_req: SessionEntryRequest = req.into();
        bridge_build_session_entry_context(&storage, &core_req)
            .map(Into::into)
            .map_err(|message| HolmFfiError::Runtime { message })
    }

    /// Renders a pending agent `SandboxPreview` into a flat `FfiResolvedArena` without committing.
    pub fn render_agent_sandbox_preview(
        &self,
        preview_id: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiResolvedArena, HolmFfiError> {
        let (island_id_opt, candidate_ir_json) = {
            let agent_state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
                message: "agent state lock poisoned".to_string(),
            })?;
            let Some(AgentPendingItem::SandboxPreview {
                island_id,
                candidate_ir_json,
                ..
            }) = agent_state.pending.get(&preview_id)
            else {
                return Err(HolmFfiError::NotFound {
                    message: format!("pending sandbox preview not found: {preview_id}"),
                });
            };
            (island_id.clone(), candidate_ir_json.clone())
        };
        let ir: IslandIr =
            serde_json::from_str(&candidate_ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid candidate IR JSON: {e}"),
            })?;
        let view_id = if ir.views.contains_key("home") {
            "home".to_string()
        } else {
            ir.views
                .keys()
                .next()
                .cloned()
                .ok_or_else(|| HolmFfiError::InvalidInput {
                    message: "candidate IR has no views to preview".to_string(),
                })?
        };
        let island_id = island_id_opt.unwrap_or_else(|| ir.meta.island_id.clone());
        let storage = self.lock_storage()?;
        let view_state = std::collections::BTreeMap::new();
        let route_params = std::collections::BTreeMap::new();
        let arena = build_resolved_arena(
            &ir,
            &storage,
            &island_id,
            &view_id,
            &view_state,
            &route_params,
            EvalClock::new(now_ms, tz_offset_secs),
            1,
            None,
        )
        .map_err(|e| HolmFfiError::Runtime {
            message: format!("failed to render sandbox preview arena: {e}"),
        })?;
        Ok(arena.into())
    }

    pub fn dispatch_agent_tool(
        &self,
        ctx: FfiAgentToolContext,
        tool_name: String,
        args_json: String,
    ) -> Result<FfiAgentToolOutput, HolmFfiError> {
        let storage = self.lock_storage()?;
        let mut agent_state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
            message: "agent state lock poisoned".to_string(),
        })?;
        let core_ctx = AgentToolContext {
            active_island_id: ctx.active_island_id,
            focused_node_id: ctx.focused_node_id,
            focused_record_id: ctx.focused_record_id,
            attached_image_ref: ctx.attached_image_ref,
            attachments_root: storage.attachments_root().map(Path::to_path_buf),
            allowed_export_roots: ctx
                .allowed_export_roots
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            session_id: ctx.session_id,
            now_ms: ctx.now_ms,
            tz_offset_secs: ctx.tz_offset_secs,
            locale: ctx.locale,
            run_mutation_count: ctx.run_mutation_count,
            platform_uses_file_picker: ctx.platform_uses_file_picker,
            user_turn_text: ctx.user_turn_text,
            user_turn_has_image: ctx.user_turn_has_image,
        };
        let out = dispatch_agent_tool(
            &storage,
            &mut agent_state,
            &core_ctx,
            &tool_name,
            &args_json,
        );
        Ok(FfiAgentToolOutput {
            ok: out.ok,
            tool_name: out.tool_name,
            side_effect: out.side_effect.into(),
            payload_json: out.payload_json,
            undo_token: out.undo_token,
            preview_id: out.preview_id,
            error_code: out.error_code,
        })
    }

    /// Builds and Gate 1-4 validates a `pin_mini_widget` sandbox preview against live storage.
    /// Stores the pending `SandboxPreview` under the returned `preview_id` so the host can commit
    /// it via `confirm_agent_sandbox_preview(preview_id, now_ms)` or discard it.
    pub fn prepare_pin_mini_widget(
        &self,
        island_id: String,
        payload_json: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiAgentToolOutput, HolmFfiError> {
        let payload: MiniWidgetPayload =
            serde_json::from_str(&payload_json).map_err(|e| HolmFfiError::InvalidInput {
                message: format!("invalid mini widget payload JSON: {e}"),
            })?;
        let storage = self.lock_storage()?;
        let prepared =
            prepare_pin_mini_widget_checked(&storage, &island_id, &payload, now_ms, tz_offset_secs)
                .map_err(|message| HolmFfiError::ValidationFailed { message })?;
        let candidate_ir_json =
            serde_json::to_string(&prepared.candidate_ir).map_err(|e| HolmFfiError::Runtime {
                message: format!("failed to serialize candidate IR: {e}"),
            })?;
        let patch_json =
            serde_json::to_string(&prepared.bundle).map_err(|e| HolmFfiError::Runtime {
                message: format!("failed to serialize pin patch bundle: {e}"),
            })?;
        let summary = prepared.bundle.summary.clone();
        let mut agent_state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
            message: "agent state lock poisoned".to_string(),
        })?;
        let preview_id = agent_state.insert_pending(AgentPendingItem::SandboxPreview {
            island_id: Some(island_id),
            summary: summary.clone(),
            candidate_ir_json,
            patch_json: Some(patch_json),
            is_create: false,
            base_rev_id: None,
        });
        let output_json = serde_json::json!({
            "preview_id": preview_id,
            "summary": summary,
            "passed": prepared.dry_run.passed,
            "empty_data_warnings": prepared.dry_run.empty_data_warnings,
        })
        .to_string();
        Ok(FfiAgentToolOutput {
            ok: true,
            tool_name: "pin_mini_widget".to_string(),
            side_effect: FfiAgentToolSideEffect::SandboxPreview,
            payload_json: output_json,
            undo_token: None,
            preview_id: Some(preview_id),
            error_code: None,
        })
    }

    pub fn undo_agent_action(&self, undo_token: String, now_ms: i64) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        let mut agent_state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
            message: "agent state lock poisoned".to_string(),
        })?;
        undo_agent_action(&storage, &mut agent_state, &undo_token, now_ms)
            .map_err(|message| HolmFfiError::Runtime { message })
    }

    pub fn confirm_agent_batch_mutation(
        &self,
        preview_id: String,
        now_ms: i64,
    ) -> Result<String, HolmFfiError> {
        let storage = self.lock_storage()?;
        let mut agent_state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
            message: "agent state lock poisoned".to_string(),
        })?;
        let Some(AgentPendingItem::BatchConfirm { ops, .. }) =
            agent_state.pending.remove(&preview_id)
        else {
            return Err(HolmFfiError::NotFound {
                message: format!("pending batch preview not found: {preview_id}"),
            });
        };
        let outcome = storage.apply_batch_mutations_tx(&ops, now_ms)?;
        let undo_token = agent_state.insert_undo(AgentUndoEntry::Batch {
            entries: outcome.undo_entries,
        });
        Ok(undo_token)
    }

    /// Commits any pending `SandboxPreview` (`.theme`, `.layout`, `.patch`, `.createIsland`, or `.rollback`)
    /// stored under `preview_id` into SQLite and returns the committed revision metadata (P1-5 / P1-6).
    pub fn confirm_agent_sandbox_preview(
        &self,
        preview_id: String,
        now_ms: i64,
    ) -> Result<FfiAgentSandboxCommitResult, HolmFfiError> {
        let pending_item = {
            let mut agent_state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
                message: "agent state lock poisoned".to_string(),
            })?;
            agent_state.pending.remove(&preview_id)
        };
        let Some(pending_item) = pending_item else {
            return Err(HolmFfiError::NotFound {
                message: format!("pending preview not found: {preview_id}"),
            });
        };
        let storage = self.lock_storage()?;
        // Design-v2 metric widget parked by the model-driven
        // `prepare_pin_mini_widget` tool. Confirmation runs the lifecycle
        // commit (head revision + Today Space pin row + provenance message)
        // exactly once; the preview itself wrote nothing.
        if let AgentPendingItem::PinMiniWidget { spec } = pending_item {
            let receipt = holm_agent_bridge::pin_lifecycle::commit_pin(&storage, &spec, now_ms)
                .map_err(|e| HolmFfiError::Runtime {
                    message: format!("commit pin_mini_widget failed [{}]: {}", e.code, e.message),
                })?;
            return Ok(FfiAgentSandboxCommitResult {
                island_id: receipt.target_island_id,
                rev_id: receipt.rev_id,
                schema_rev: receipt.schema_rev,
                summary: spec.summary,
                is_create: false,
            });
        }
        let AgentPendingItem::SandboxPreview {
            island_id: island_id_opt,
            summary,
            candidate_ir_json,
            patch_json,
            is_create,
            ..
        } = pending_item
        else {
            return Err(HolmFfiError::NotFound {
                message: format!("preview {preview_id} is not a committable sandbox preview"),
            });
        };
        if is_create {
            let ir: IslandIr =
                serde_json::from_str(&candidate_ir_json).map_err(|e| HolmFfiError::Runtime {
                    message: format!("invalid candidate IR JSON: {e}"),
                })?;
            let row = storage.create_island(
                &ir.meta.island_id,
                &ir.meta.name,
                &candidate_ir_json,
                "agent_loop",
                now_ms,
            )?;
            let head = storage.get_head_revision(&row.island_id)?;
            return Ok(FfiAgentSandboxCommitResult {
                island_id: row.island_id,
                rev_id: head.rev_id,
                schema_rev: head.schema_rev,
                summary,
                is_create: true,
            });
        }
        let Some(island_id) = island_id_opt else {
            return Err(HolmFfiError::InvalidInput {
                message: "missing island_id for non-create sandbox preview".to_string(),
            });
        };
        let rev = storage.commit_revision(
            &island_id,
            None,
            &candidate_ir_json,
            patch_json.as_deref(),
            &summary,
            patch_json.is_some(),
            now_ms,
        )?;
        Ok(FfiAgentSandboxCommitResult {
            island_id,
            rev_id: rev.rev_id,
            schema_rev: rev.schema_rev,
            summary,
            is_create: false,
        })
    }

    /// Discards a pending agent preview or confirmation proposal without mutating SQLite.
    pub fn discard_agent_sandbox_preview(&self, preview_id: String) -> Result<bool, HolmFfiError> {
        let mut agent_state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
            message: "agent state lock poisoned".to_string(),
        })?;
        Ok(agent_state.pending.remove(&preview_id).is_some())
    }

    /// Compiles and safely writes a confirmed `export_html` proposal inside `allowed_roots`.
    pub fn confirm_agent_export_html(
        &self,
        preview_id: String,
        target_path: String,
        allowed_roots: Vec<String>,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<String, HolmFfiError> {
        let safe_path = validate_path_in_allowed_roots(&target_path, &allowed_roots, true)?;
        let (island_id, mode, locale) = {
            let mut agent_state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
                message: "agent state lock poisoned".to_string(),
            })?;
            let Some(AgentPendingItem::ExportHtmlConfirm {
                island_id,
                mode,
                locale,
                ..
            }) = agent_state.pending.remove(&preview_id)
            else {
                return Err(HolmFfiError::NotFound {
                    message: format!("pending export_html preview not found: {preview_id}"),
                });
            };
            (island_id, mode, locale)
        };
        let storage = self.lock_storage()?;
        let opts = HtmlExportOptions {
            mode: if mode == "full_archive" {
                HtmlExportMode::FullArchive
            } else {
                HtmlExportMode::TemplateSynthetic
            },
            locale: HtmlLocale::from_tag(&locale),
            now_ms,
            tz_offset_secs,
        };
        let res = match opts.mode {
            HtmlExportMode::TemplateSynthetic => html_export_island(&storage, &island_id, opts)?,
            HtmlExportMode::FullArchive => {
                let rev = storage.get_head_revision(&island_id)?;
                let ir: IslandIr =
                    serde_json::from_str(&rev.ir_json).map_err(|e| HolmFfiError::Runtime {
                        message: format!("invalid head IR JSON: {e}"),
                    })?;
                let mut thumbs = BTreeMap::new();
                if let Some(root) = storage.attachments_root() {
                    for att_id in storage.list_island_attachment_ids(&island_id)? {
                        if let Ok(Some((bytes, _))) =
                            storage.read_media_attachment_bytes(root, &att_id, true)
                        {
                            thumbs.insert(att_id, bytes);
                        }
                    }
                }
                export_island_html_from_ir_with_media(&ir, Some(&storage), opts, Some(&thumbs))?
            }
        };
        write_file_no_follow(&safe_path, res.html_content.as_bytes())?;
        Ok(safe_path.to_string_lossy().to_string())
    }

    /// Executes a confirmed `sync_markdown` proposal inside `allowed_roots`,
    /// explicitly mapping `AgentMarkdownConflictPolicy` -> `FfiMarkdownConflictPolicy::{PreferFile, PreferHolm, Skip}`.
    pub fn confirm_agent_sync_markdown(
        &self,
        preview_id: String,
        target_folder: String,
        allowed_roots: Vec<String>,
        now_ms: i64,
    ) -> Result<String, HolmFfiError> {
        let safe_folder = validate_path_in_allowed_roots(&target_folder, &allowed_roots, false)?;
        let (island_id, entity, direction, policy) = {
            let mut agent_state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
                message: "agent state lock poisoned".to_string(),
            })?;
            let Some(AgentPendingItem::SyncMarkdownConfirm {
                island_id,
                entity,
                direction,
                policy,
                ..
            }) = agent_state.pending.remove(&preview_id)
            else {
                return Err(HolmFfiError::NotFound {
                    message: format!("pending sync_markdown preview not found: {preview_id}"),
                });
            };
            (island_id, entity, direction, policy)
        };
        let ffi_policy = map_agent_md_policy(policy);
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;
        let spec = ir
            .schema
            .entities
            .get(&entity)
            .ok_or_else(|| HolmFfiError::NotFound {
                message: format!("entity not found: {entity}"),
            })?;
        let stored_records = storage.list_records(&island_id, &entity, None)?;
        let sync_records: Vec<SyncRecordData> = stored_records
            .into_iter()
            .map(|r| SyncRecordData {
                record_id: r.record_id,
                updated_at: r.updated_at,
                fields: r.payload,
            })
            .collect();
        let report_json = if direction == "export" {
            let rep = export_records_to_markdown_folder(
                &safe_folder,
                &island_id,
                &entity,
                spec,
                &sync_records,
                now_ms,
            )
            .map_err(|e| HolmFfiError::Runtime {
                message: e.to_string(),
            })?;
            serde_json::to_string(&rep).unwrap_or_else(|_| "{}".to_string())
        } else {
            let outcome = sync_markdown_folder(
                &safe_folder,
                &island_id,
                &entity,
                spec,
                &sync_records,
                ffi_policy.into(),
                now_ms,
            )
            .map_err(|e| HolmFfiError::Runtime {
                message: e.to_string(),
            })?;
            if !outcome.upserts_to_holm.is_empty() {
                let binding = ir_entity_binding(&ir, &entity);
                let mut sys_counters = std::collections::BTreeMap::new();
                for upsert in outcome.upserts_to_holm {
                    let mut fields = upsert.fields;
                    if let Some(rec_id) = upsert.existing_record_id {
                        if spec.fields.get("updated_at").is_some_and(|f| {
                            f.system && f.field_type == holm_ir::FieldType::Timestamp
                        }) && !fields.contains_key("updated_at")
                        {
                            fields.insert("updated_at".to_string(), serde_json::json!(now_ms));
                        }
                        storage.update_record(
                            &island_id,
                            &entity,
                            &rec_id,
                            head.schema_rev,
                            fields,
                            &binding,
                            now_ms,
                        )?;
                    } else {
                        holm_runtime::fill_system_fields_json_for_insert(
                            &storage,
                            &island_id,
                            &entity,
                            spec,
                            &mut fields,
                            now_ms,
                            &mut sys_counters,
                        )?;
                        storage.insert_record(
                            &island_id,
                            &entity,
                            head.schema_rev,
                            fields,
                            &binding,
                            now_ms,
                        )?;
                    }
                }
            }
            serde_json::to_string(&outcome.report).unwrap_or_else(|_| "{}".to_string())
        };
        Ok(report_json)
    }

    // --- SQLite v7 session & todo CRUD ---

    pub fn create_agent_session(
        &self,
        island_id: Option<String>,
        title: String,
        now_ms: i64,
    ) -> Result<FfiAgentSession, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .create_agent_session(island_id.as_deref(), &title, now_ms)?
            .into())
    }

    pub fn get_active_agent_session(
        &self,
        island_id: Option<String>,
    ) -> Result<Option<FfiAgentSession>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .get_active_agent_session(island_id.as_deref())?
            .map(Into::into))
    }

    pub fn list_agent_sessions(
        &self,
        island_id: Option<String>,
        limit: u32,
    ) -> Result<Vec<FfiAgentSession>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .list_agent_sessions(island_id.as_deref(), limit)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn delete_agent_session(&self, session_id: String) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.delete_agent_session(&session_id)?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_agent_message(
        &self,
        session_id: String,
        role: String,
        content_text: String,
        tool_calls_json: Option<String>,
        tool_call_id: Option<String>,
        tool_name: Option<String>,
        ui_meta_json: Option<String>,
        now_ms: i64,
    ) -> Result<FfiAgentMessage, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .append_agent_message(NewAgentMessage {
                session_id: &session_id,
                role: &role,
                content_text: &content_text,
                tool_calls_json: tool_calls_json.as_deref(),
                tool_call_id: tool_call_id.as_deref(),
                tool_name: tool_name.as_deref(),
                ui_meta_json: ui_meta_json.as_deref(),
                created_at: now_ms,
            })?
            .into())
    }

    pub fn list_agent_messages(
        &self,
        session_id: String,
    ) -> Result<Vec<FfiAgentMessage>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .list_agent_messages(&session_id)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn list_agent_todos(
        &self,
        status_filter: Option<String>,
        island_id: Option<String>,
        limit: u32,
    ) -> Result<Vec<FfiAgentTodo>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .list_agent_todos(status_filter.as_deref(), island_id.as_deref(), limit)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn create_agent_todo(
        &self,
        title: String,
        note: Option<String>,
        island_id: Option<String>,
        due_at_ms: Option<i64>,
        now_ms: i64,
    ) -> Result<FfiAgentTodo, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .create_agent_todo(
                &title,
                note.as_deref(),
                island_id.as_deref(),
                due_at_ms,
                now_ms,
            )?
            .into())
    }

    pub fn update_agent_todo_status(
        &self,
        todo_id: String,
        status: String,
        now_ms: i64,
    ) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.update_agent_todo_status(&todo_id, &status, now_ms)?)
    }

    // --- Smart form fill helpers ---

    #[allow(clippy::too_many_arguments)]
    pub fn build_smart_form_prompt_context(
        &self,
        island_id: String,
        entity: String,
        mode: FfiSmartFormMode,
        user_input: String,
        current_values_json: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<String, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;
        let spec = ir
            .schema
            .entities
            .get(&entity)
            .ok_or_else(|| HolmFfiError::NotFound {
                message: format!("entity not found: {entity}"),
            })?;
        let current: BTreeMap<String, Value> =
            serde_json::from_str(&current_values_json).unwrap_or_default();
        let memories = storage.list_shaper_memories(false).unwrap_or_default();
        Ok(build_smart_form_prompt_context(
            &entity,
            spec,
            mode.into(),
            &user_input,
            &current,
            &memories,
            now_ms,
            tz_offset_secs,
        ))
    }

    pub fn validate_and_merge_smart_form_fill(
        &self,
        island_id: String,
        entity: String,
        current_values_json: String,
        raw_model_json: String,
    ) -> Result<FfiSmartFormFillResult, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;
        let spec = ir
            .schema
            .entities
            .get(&entity)
            .ok_or_else(|| HolmFfiError::NotFound {
                message: format!("entity not found: {entity}"),
            })?;
        let current: BTreeMap<String, Value> =
            serde_json::from_str(&current_values_json).unwrap_or_default();
        let res = validate_and_merge_smart_form_fill(spec, &current, &raw_model_json);
        Ok(FfiSmartFormFillResult {
            result_json: serde_json::to_string(&res).unwrap_or_else(|_| "{}".to_string()),
            diagnostics: res.diagnostics,
            is_offline_fallback: res.is_offline_fallback,
        })
    }

    pub fn extract_smart_form_offline(
        &self,
        island_id: String,
        entity: String,
        current_values_json: String,
        raw_text: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiSmartFormFillResult, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;
        let spec = ir
            .schema
            .entities
            .get(&entity)
            .ok_or_else(|| HolmFfiError::NotFound {
                message: format!("entity not found: {entity}"),
            })?;
        let current: BTreeMap<String, Value> =
            serde_json::from_str(&current_values_json).unwrap_or_default();
        let res =
            extract_smart_form_offline(&entity, spec, &current, &raw_text, now_ms, tz_offset_secs);
        Ok(FfiSmartFormFillResult {
            result_json: serde_json::to_string(&res).unwrap_or_else(|_| "{}".to_string()),
            diagnostics: res.diagnostics,
            is_offline_fallback: res.is_offline_fallback,
        })
    }
}
