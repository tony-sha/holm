//! Flat UniFFI bindings for strictly local, read-only proactive Agent Routines (SQLite v8).

use holm_agent_bridge::{dispatch_readonly_routine_tool, AgentToolContext};
use holm_storage::{AgentRoutineRow, AgentRoutineRunRow, UpsertAgentRoutine};

use crate::{current_unix_ms, FfiAgentToolContext, FfiAgentToolOutput, HolmEngine, HolmFfiError};

/// Flat UniFFI representation of a local-only `agent_routines` row.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentRoutine {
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

impl From<AgentRoutineRow> for FfiAgentRoutine {
    fn from(v: AgentRoutineRow) -> Self {
        Self {
            routine_id: v.routine_id,
            island_id: v.island_id,
            title: v.title,
            prompt_text: v.prompt_text,
            trigger_kind: v.trigger_kind,
            trigger_json: v.trigger_json,
            cooldown_bucket: v.cooldown_bucket,
            last_fired_key: v.last_fired_key,
            enabled: v.enabled,
            read_only: v.read_only,
            created_at: v.created_at,
            updated_at: v.updated_at,
        }
    }
}

/// Input record for creating or updating a read-only local agent routine.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiUpsertAgentRoutineInput {
    pub routine_id: String,
    pub island_id: Option<String>,
    pub title: String,
    pub prompt_text: String,
    pub trigger_kind: String,
    pub trigger_json: String,
    pub cooldown_bucket: String,
    pub enabled: bool,
}

/// Flat UniFFI representation of a local-only `agent_routine_runs` inbox item.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentRoutineRun {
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

impl From<AgentRoutineRunRow> for FfiAgentRoutineRun {
    fn from(v: AgentRoutineRunRow) -> Self {
        Self {
            run_id: v.run_id,
            routine_id: v.routine_id,
            island_id: v.island_id,
            dedup_key: v.dedup_key,
            status: v.status,
            title: v.title,
            summary_markdown: v.summary_markdown,
            widget_json: v.widget_json,
            engine_mode: v.engine_mode,
            created_at: v.created_at,
        }
    }
}

#[uniffi::export]
impl HolmEngine {
    /// Lists local-only proactive agent routines (safe on legacy v1–v7 DBs).
    pub fn list_agent_routines(
        &self,
        island_id: Option<String>,
        enabled_only: bool,
    ) -> Result<Vec<FfiAgentRoutine>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let rows = storage.list_agent_routines(island_id.as_deref(), enabled_only)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Creates or updates a strictly read-only local agent routine (`read_only` forced to `1`).
    pub fn upsert_agent_routine(
        &self,
        input: FfiUpsertAgentRoutineInput,
    ) -> Result<FfiAgentRoutine, HolmFfiError> {
        let storage = self.lock_storage()?;
        let row = storage.upsert_agent_routine(&UpsertAgentRoutine {
            routine_id: &input.routine_id,
            island_id: input.island_id.as_deref(),
            title: &input.title,
            prompt_text: &input.prompt_text,
            trigger_kind: &input.trigger_kind,
            trigger_json: &input.trigger_json,
            cooldown_bucket: &input.cooldown_bucket,
            enabled: input.enabled,
            now_ms: current_unix_ms(),
        })?;
        Ok(row.into())
    }

    /// Enables or disables a local-only proactive agent routine.
    pub fn set_agent_routine_enabled(
        &self,
        routine_id: String,
        enabled: bool,
    ) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.set_agent_routine_enabled(&routine_id, enabled, current_unix_ms())?)
    }

    /// Deletes a local-only proactive agent routine (cascades its runs).
    pub fn delete_agent_routine(&self, routine_id: String) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.delete_agent_routine(&routine_id)?)
    }

    /// Lists proactive routine run inbox items.
    pub fn list_agent_routine_runs(
        &self,
        status: Option<String>,
        limit: u32,
    ) -> Result<Vec<FfiAgentRoutineRun>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let rows = storage.list_agent_routine_runs(status.as_deref(), limit as usize)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Updates status (`unread` | `read` | `dismissed` | `pinned`) of a routine run inbox entry.
    pub fn update_agent_routine_run_status(
        &self,
        run_id: String,
        status: String,
    ) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.update_agent_routine_run_status(&run_id, &status)?)
    }

    /// Evaluates due local-only one-shot routines (such as Decision Journal check-ins),
    /// idempotently inserting inbox cards and updating `last_fired_key`.
    pub fn evaluate_due_routines(
        &self,
        now_ms: i64,
        tz_offset_secs: i32,
        locale: String,
    ) -> Result<Vec<FfiAgentRoutineRun>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let rows = holm_agent_bridge::routines::evaluate_due_routines(
            &storage,
            now_ms,
            tz_offset_secs,
            &locale,
        )
        .map_err(|message| HolmFfiError::Runtime { message })?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Dispatches a tool call through the hard-isolated read-only routine dispatcher.
    pub fn dispatch_readonly_routine_tool_call(
        &self,
        ctx: FfiAgentToolContext,
        tool_name: String,
        args_json: String,
    ) -> Result<FfiAgentToolOutput, HolmFfiError> {
        let storage = self.lock_storage()?;
        let mut state = self.agent_state.lock().map_err(|_| HolmFfiError::Runtime {
            message: "agent state lock poisoned".to_string(),
        })?;
        let bridge_ctx = AgentToolContext {
            active_island_id: ctx.active_island_id,
            focused_node_id: ctx.focused_node_id,
            focused_record_id: ctx.focused_record_id,
            attached_image_ref: ctx.attached_image_ref,
            attachments_root: storage.attachments_root().map(std::path::Path::to_path_buf),
            allowed_export_roots: ctx
                .allowed_export_roots
                .into_iter()
                .map(std::path::PathBuf::from)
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
        let out = dispatch_readonly_routine_tool(
            &storage,
            &mut state,
            &bridge_ctx,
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
}
