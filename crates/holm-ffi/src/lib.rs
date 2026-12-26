//! Flat Mozilla UniFFI 0.28+ FFI bindings for Holm (`HolmEngine`).
//!
//! Strictly flat records/enums, zero `serde_json::Value`, zero recursion, and zero async FFI callbacks.

uniffi::setup_scaffolding!();

pub mod agent;
pub mod archipelago;
pub mod blueprint;
pub mod error;
pub mod evolution;
pub mod html;
pub mod import;
pub mod interop;
pub mod mcp_admin;
pub mod mcp_panel;
pub mod media;
pub mod memory;
pub mod model_hub;
pub mod quick_capture;
pub mod reminders;
pub mod routines;
pub mod sync;
pub mod talk;
pub mod theme;
pub mod today_space;
pub mod types;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use holm_agent_bridge::{AgentToolState, ShaperSessionStore};
use holm_expr::EvalClock;
use holm_ir::IslandIr;
use holm_runtime::{
    build_resolved_arena, execute_action, extract_menubar_snapshot, resolve_view_state,
    ActionRequest,
};
use holm_storage::HolmStorage;
use holm_validator::{validate_candidate, validate_rollback, DiagnosticError};

pub use agent::*;
pub use archipelago::*;
pub use blueprint::*;
pub use error::HolmFfiError;
pub use evolution::*;
pub use html::*;
pub use import::*;
pub use interop::*;
pub use mcp_admin::*;
pub use mcp_panel::*;
pub use media::*;
pub use memory::*;
pub use model_hub::*;
pub use quick_capture::*;
pub use reminders::*;
pub use routines::*;
pub use sync::*;
pub use talk::*;
pub use theme::*;
pub use today_space::*;
pub use types::*;

/// Item114 compatibility projection for AI-generated islands.
///
/// Legacy AI IRs store raw field keys as `field_input.label`, render booleans
/// through templates that print `true`/`false`, and use non-contract
/// `item_actions` / `args.id` shapes. [`holm_runtime::compat_item114`] rewrites
/// these into the current contract (schema Chinese labels, localized bool
/// status, executable row actions with `_id`). The projection is a byte-for-byte
/// no-op for contract IR and is idempotent.
///
/// If projection itself cannot parse the JSON we return the raw text so the
/// typed parser below emits the canonical parse error with its original
/// context. Projection only fails on syntactically invalid JSON (it parses into
/// `serde_json::Value`), so this fallback preserves prior error messages.
fn project_island_ir_json(raw: &str) -> String {
    match holm_runtime::compat_item114::project_legacy_ir_json(raw) {
        Ok(projected) => projected,
        Err(_) => raw.to_string(),
    }
}

/// Projects legacy IR JSON and parses it into the typed [`IslandIr`], preserving
/// the caller's parse-error prefix (e.g. `invalid head IR JSON`).
fn parse_island_ir(raw: &str, error_prefix: &str) -> Result<IslandIr, HolmFfiError> {
    let projected = project_island_ir_json(raw);
    serde_json::from_str(&projected).map_err(|e| HolmFfiError::Runtime {
        message: format!("{error_prefix}: {e}"),
    })
}

/// Thread-safe, purely synchronous Holm engine exposed across UniFFI to Swift and Kotlin.
#[derive(uniffi::Object)]
pub struct HolmEngine {
    pub(crate) storage: Mutex<HolmStorage>,
    pub(crate) shaper: Mutex<ShaperSessionStore>,
    pub(crate) agent_state: Mutex<AgentToolState>,
}

#[uniffi::export]
impl HolmEngine {
    /// Opens or creates a file-backed SQLite WAL Holm database.
    #[uniffi::constructor]
    pub fn open(db_path: String) -> Result<Arc<Self>, HolmFfiError> {
        let storage = HolmStorage::open(db_path)?;
        Ok(Arc::new(Self {
            storage: Mutex::new(storage),
            shaper: Mutex::new(ShaperSessionStore::new()),
            agent_state: Mutex::new(AgentToolState::new()),
        }))
    }

    /// Opens an isolated in-memory SQLite Holm database (for previews and tests).
    #[uniffi::constructor]
    pub fn open_in_memory() -> Result<Arc<Self>, HolmFfiError> {
        let storage = HolmStorage::open_in_memory()?;
        Ok(Arc::new(Self {
            storage: Mutex::new(storage),
            shaper: Mutex::new(ShaperSessionStore::new()),
            agent_state: Mutex::new(AgentToolState::new()),
        }))
    }

    /// Installs a validated seed IR JSON into storage if `meta.island_id` does not yet exist.
    /// Returns the `island_id`.
    pub fn install_seed_if_empty(&self, seed_json: String) -> Result<String, HolmFfiError> {
        let ir: IslandIr =
            serde_json::from_str(&seed_json).map_err(|e| HolmFfiError::InvalidInput {
                message: format!("invalid seed IR JSON: {e}"),
            })?;

        let report = validate_candidate(None, &ir, None, current_unix_ms(), 0);
        if !report.is_valid() {
            return Err(HolmFfiError::ValidationFailed {
                message: format_diagnostics(&report.errors),
            });
        }

        let storage = self.lock_storage()?;
        storage.install_deterministic_seed(
            &ir.meta.island_id,
            &ir.meta.name,
            &seed_json,
            "安装默认种子岛屿",
            current_unix_ms(),
        )?;

        Ok(ir.meta.island_id)
    }

    /// One-time lossless starter seed migration: installs any missing starter islands
    /// (skipping islands already present or previously deleted) and persists local-only
    /// `sync_meta["v1_starter_islands_seeded"] = "1"` (0 `oplog` writes for the marker).
    pub fn seed_missing_starter_islands_once(
        &self,
        seed_jsons: Vec<String>,
    ) -> Result<Vec<String>, HolmFfiError> {
        {
            let storage = self.lock_storage()?;
            if storage
                .get_sync_meta(HolmStorage::STARTER_ISLANDS_SEEDED_META_KEY)?
                .as_deref()
                == Some("1")
            {
                return Ok(Vec::new());
            }
        }

        let now_ms = current_unix_ms();
        let mut parsed: Vec<(String, String, String)> = Vec::with_capacity(seed_jsons.len());
        for seed_json in seed_jsons {
            let ir: IslandIr =
                serde_json::from_str(&seed_json).map_err(|e| HolmFfiError::InvalidInput {
                    message: format!("invalid seed IR JSON: {e}"),
                })?;
            let report = validate_candidate(None, &ir, None, now_ms, 0);
            if !report.is_valid() {
                return Err(HolmFfiError::ValidationFailed {
                    message: format_diagnostics(&report.errors),
                });
            }
            parsed.push((ir.meta.island_id, ir.meta.name, seed_json));
        }

        let refs: Vec<(&str, &str, &str, &str)> = parsed
            .iter()
            .map(|(id, name, json)| (id.as_str(), name.as_str(), json.as_str(), "安装内置小岛"))
            .collect();
        let storage = self.lock_storage()?;
        let installed = storage.seed_missing_starter_islands_once(
            HolmStorage::STARTER_ISLANDS_SEEDED_META_KEY,
            &refs,
            now_ms,
        )?;
        Ok(installed)
    }

    /// Lists all active islands with metadata from their current head revisions.
    pub fn list_islands(&self) -> Result<Vec<FfiIslandSummary>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let rows = storage.list_islands()?;
        let record_counts = storage.count_active_records_by_island()?;
        let mut summaries = Vec::with_capacity(rows.len());

        for row in rows {
            let head = storage.get_head_revision(&row.island_id)?;
            let ir: IslandIr = parse_island_ir(
                &head.ir_json,
                &format!("failed to parse head IR for '{}'", row.island_id),
            )?;

            let record_count = record_counts.get(&row.island_id).copied().unwrap_or(0);
            summaries.push(FfiIslandSummary {
                island_id: row.island_id,
                name: ir.meta.name,
                description: ir.meta.description,
                icon: ir.meta.icon,
                accent: ir.meta.accent,
                head_rev_id: row.head_rev_id,
                schema_rev: head.schema_rev,
                record_count,
                created_at: row.created_at,
                updated_at: row.updated_at,
            });
        }

        Ok(summaries)
    }

    /// Evaluates queries and builds a flat `FfiResolvedArena` snapshot for `view_id`.
    #[allow(clippy::too_many_arguments)]
    pub fn load_island_snapshot(
        &self,
        island_id: String,
        view_id: String,
        view_state: HashMap<String, FfiHolmValue>,
        route_params: HashMap<String, FfiHolmValue>,
        snapshot_seq: u64,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiIslandSnapshot, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir = parse_island_ir(&head.ir_json, "invalid head IR JSON")?;

        let state_map = ffi_map_to_holm_btree(view_state);
        let params_map = ffi_map_to_holm_btree(route_params);
        let resolved_state = resolve_view_state(&ir.state, &state_map);

        let arena = build_resolved_arena(
            &ir,
            &storage,
            &island_id,
            &view_id,
            &state_map,
            &params_map,
            EvalClock::new(now_ms, tz_offset_secs),
            snapshot_seq,
            None,
        )?;

        Ok(FfiIslandSnapshot {
            island_id,
            head_rev_id: head.rev_id,
            schema_rev: head.schema_rev,
            view_id,
            resolved_state: holm_btree_to_ffi_map(resolved_state),
            arena: arena.into(),
        })
    }

    /// Evaluates `home` with `view_state` and extracts a flat Menu Bar snapshot.
    pub fn load_menubar_snapshot(
        &self,
        island_id: String,
        view_state: HashMap<String, FfiHolmValue>,
        snapshot_seq: u64,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiMenuBarSnapshot, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir = parse_island_ir(&head.ir_json, "invalid head IR JSON")?;

        let state_map = ffi_map_to_holm_btree(view_state);
        let snapshot = extract_menubar_snapshot(
            &ir,
            &storage,
            &island_id,
            &state_map,
            EvalClock::new(now_ms, tz_offset_secs),
            snapshot_seq,
        )?;
        Ok(snapshot.into())
    }

    /// Executes a declarative `ActionDef` synchronously against storage and returns the updated arena.
    pub fn execute_action(&self, req: FfiActionRequest) -> Result<FfiActionOutcome, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&req.island_id)?;
        let ir = parse_island_ir(&head.ir_json, "invalid head IR JSON")?;

        let args = ffi_map_to_holm_btree(req.args);
        let form_draft = ffi_map_to_holm_btree(req.form_draft);
        let view_state = ffi_map_to_holm_btree(req.view_state);
        let route_params = ffi_map_to_holm_btree(req.route_params);

        let outcome = execute_action(
            &ir,
            &storage,
            ActionRequest {
                island_id: &req.island_id,
                action_id: &req.action_id,
                active_view_id: &req.active_view_id,
                args,
                form_draft,
                view_state,
                route_params,
                clock: EvalClock::new(req.now_ms, req.tz_offset_secs),
                snapshot_seq: req.snapshot_seq,
                dry_run: false,
                cross_island_depth: 0,
            },
        )?;

        Ok(outcome.into())
    }

    /// Returns the declarative pre-confirmation specification (`confirm`) for an action, if any.
    pub fn get_action_confirm(
        &self,
        island_id: String,
        action_id: String,
    ) -> Result<Option<FfiConfirmSpec>, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir = parse_island_ir(&head.ir_json, "invalid head IR JSON")?;
        let action = ir
            .actions
            .get(&action_id)
            .ok_or_else(|| HolmFfiError::NotFound {
                message: format!("action '{action_id}' not found in island '{island_id}'"),
            })?;
        Ok(action.confirm.clone().map(Into::into))
    }

    /// Starts an inversion-of-control Shaper Step Loop session (zero network IO, zero real record reads).
    pub fn begin_shape(&self, req: FfiShapeRequest) -> Result<FfiShapeStep, HolmFfiError> {
        let inject_memories = req.inject_memories;
        let shaper = self.lock_shaper()?;
        let storage = self.lock_storage()?;
        let step = shaper.begin_shape_with_options(&storage, req.into(), inject_memories)?;
        Ok(step.into())
    }

    /// Advances an active Shaper session with one raw LLM output, running patch + 4 gates + up to 5 self-heals (6 total LLM attempts: 1 initial + 5 retries).
    pub fn step_shape(
        &self,
        session_id: String,
        raw_llm_output: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiShapeStep, HolmFfiError> {
        let shaper = self.lock_shaper()?;
        let storage = self.lock_storage()?;
        let step = shaper.step_shape(
            &storage,
            &session_id,
            &raw_llm_output,
            now_ms,
            tz_offset_secs,
        )?;
        Ok(step.into())
    }

    /// Starts a follow-up refinement round on an existing ready Shaper preview session.
    pub fn refine_shape(
        &self,
        session_id: String,
        follow_up_instruction: String,
        selected_ir_node_id: Option<String>,
    ) -> Result<FfiShapeStep, HolmFfiError> {
        let shaper = self.lock_shaper()?;
        let step = shaper.refine_shape(
            &session_id,
            &follow_up_instruction,
            selected_ir_node_id.as_deref(),
        )?;
        Ok(step.into())
    }

    /// Cancels an in-flight refinement round while preserving any prior validated preview.
    pub fn cancel_refine(&self, session_id: String) {
        if let Ok(shaper) = self.lock_shaper() {
            shaper.cancel_refine(&session_id);
        }
    }

    /// Atomically commits a validated Shaper preview session as a new island or revision.
    pub fn commit_shape(
        &self,
        session_id: String,
        now_ms: i64,
    ) -> Result<FfiRevisionInfo, HolmFfiError> {
        let shaper = self.lock_shaper()?;
        let storage = self.lock_storage()?;
        let rev = shaper.commit_shape(&storage, &session_id, now_ms)?;
        Ok(rev.into())
    }

    /// Discards an active Shaper session with zero storage side effects.
    pub fn discard_shape(&self, session_id: String) {
        if let Ok(shaper) = self.lock_shaper() {
            shaper.discard_shape(&session_id);
        }
    }

    /// Lists all revisions of an island newest-first for the Time Machine UI.
    pub fn list_revisions(&self, island_id: String) -> Result<Vec<FfiRevisionInfo>, HolmFfiError> {
        let storage = self.lock_storage()?;
        if storage.get_island(&island_id)?.is_none() {
            return Err(HolmFfiError::NotFound {
                message: format!("island '{island_id}' not found"),
            });
        }
        let rows = storage.list_revisions(&island_id)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Losslessly rolls back an island to `target_rev_id` after verifying Gate 2 + Gate 3 Shadow Dry-Run.
    pub fn rollback_to_revision(
        &self,
        island_id: String,
        target_rev_id: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiRevisionInfo, HolmFfiError> {
        let storage = self.lock_storage()?;
        let Some(target_rev) = storage.get_revision(&target_rev_id)? else {
            return Err(HolmFfiError::NotFound {
                message: format!("revision '{target_rev_id}' not found"),
            });
        };
        if target_rev.island_id != island_id {
            return Err(HolmFfiError::NotFound {
                message: format!(
                    "revision '{target_rev_id}' does not belong to island '{island_id}'"
                ),
            });
        }

        let target_ir: IslandIr =
            parse_island_ir(&target_rev.ir_json, "invalid target revision IR JSON")?;

        let report = validate_rollback(&target_ir, &storage, now_ms, tz_offset_secs);
        if !report.is_valid() {
            return Err(HolmFfiError::ValidationFailed {
                message: format_diagnostics(&report.errors),
            });
        }

        let new_head = storage.append_rollback_revision(&island_id, &target_rev_id, now_ms)?;
        Ok(new_head.into())
    }

    /// Exports an island's metadata, revision history, and active records as deterministic JSON.
    pub fn export_island_json(&self, island_id: String) -> Result<String, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.export_island_json(&island_id)?)
    }

    /// Permanently deletes an island and all dependent rows in a single atomic transaction,
    /// recording an `island_delete` sync tombstone in `oplog`.
    pub fn delete_island(&self, island_id: String, now_ms: i64) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        storage.delete_island(&island_id, now_ms)?;
        Ok(())
    }

    /// Atomically persists a user-defined island order into SQLite (`islands.sort_order`).
    pub fn reorder_islands(&self, ordered_island_ids: Vec<String>) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        storage.reorder_islands(&ordered_island_ids)?;
        Ok(())
    }

    /// Atomically persists a full-set record order into `sort_field` (1.0, 2.0, ..., N.0)
    /// for a sortable entity list (Item 99 A3).
    pub fn reorder_records(
        &self,
        island_id: String,
        entity: String,
        sort_field: String,
        ordered_record_ids: Vec<String>,
        now_ms: i64,
    ) -> Result<FfiActionOutcome, HolmFfiError> {
        let storage = self.lock_storage()?;
        let outcome = holm_runtime::reorder_records(
            &storage,
            &island_id,
            &entity,
            &sort_field,
            &ordered_record_ids,
            now_ms,
        )?;
        Ok(outcome.into())
    }

    /// Soft-deletes a single exact record identified by `(island_id, entity_id, record_id)`,
    /// emitting a `record_delete` sync tombstone in `oplog`.
    pub fn delete_record(
        &self,
        island_id: String,
        entity_id: String,
        record_id: String,
        now_ms: i64,
    ) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        storage.soft_delete_record(&island_id, &entity_id, &record_id, now_ms)?;
        Ok(())
    }

    /// Restores a previously soft-deleted record by clearing `deleted_at`/`deleted_hlc`
    /// and emitting a `record_upsert` sync entry in `oplog`.
    pub fn restore_deleted_record(
        &self,
        island_id: String,
        entity_id: String,
        record_id: String,
        now_ms: i64,
    ) -> Result<(), HolmFfiError> {
        let storage = self.lock_storage()?;
        storage.restore_record(&island_id, &entity_id, &record_id, now_ms)?;
        Ok(())
    }

    // --- v0.5.0 Phase-0 frozen entry points (implemented or clean Phase-0 stubs for WS-A..WS-F) ---

    /// Offline Talk intent classifier backed by `holm_runtime::talk_intent`.
    pub fn classify_talk_intent(
        &self,
        island_id: String,
        raw_input: String,
        locked_mode: Option<FfiTalkMode>,
    ) -> Result<FfiTalkIntentResult, HolmFfiError> {
        talk::classify_talk_intent_impl(self, island_id, raw_input, locked_mode)
    }

    /// Offline local data QA backed by `holm_runtime::qa_engine`.
    pub fn answer_local_data_question(
        &self,
        island_id: String,
        raw_question: String,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<FfiLocalQaAnswer, HolmFfiError> {
        talk::answer_local_data_question_impl(self, island_id, raw_question, now_ms, tz_offset_secs)
    }

    /// Returns the local MCP permission row for `island_id` (defaults to read-only).
    pub fn get_mcp_island_permission(
        &self,
        island_id: String,
    ) -> Result<FfiMcpIslandPermission, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.get_mcp_island_permission(&island_id)?.into())
    }

    /// Lists all explicitly stored local MCP permission rows.
    pub fn list_mcp_island_permissions(&self) -> Result<Vec<FfiMcpIslandPermission>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .list_mcp_island_permissions()?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Persists local MCP permission flags for `island_id`. Never writes to `oplog`.
    pub fn set_mcp_island_permission(
        &self,
        island_id: String,
        can_read: bool,
        can_write_data: bool,
        can_shape_island: bool,
        updated_at: i64,
        note: Option<String>,
    ) -> Result<FfiMcpIslandPermission, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .set_mcp_island_permission(
                &island_id,
                can_read,
                can_write_data,
                can_shape_island,
                updated_at,
                note.as_deref(),
            )?
            .into())
    }

    /// Lists recent local MCP audit log entries (newest first).
    pub fn list_mcp_audit_logs(
        &self,
        island_id: Option<String>,
        limit: u32,
    ) -> Result<Vec<FfiMcpAuditLogEntry>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .list_mcp_audit_logs(island_id.as_deref(), limit)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Validates a `holm.theme-pack/v1` JSON payload without touching storage.
    pub fn validate_theme_pack_json(
        &self,
        raw_json: String,
    ) -> Result<FfiThemePackValidationResult, HolmFfiError> {
        match holm_ir::parse_and_validate_theme_pack(&raw_json) {
            Ok(pack) => Ok(FfiThemePackValidationResult {
                valid: true,
                pack_id: Some(pack.pack_id),
                error_details: Vec::new(),
            }),
            Err(errors) => Ok(FfiThemePackValidationResult {
                valid: false,
                pack_id: None,
                error_details: errors.into_iter().map(|e| e.to_string()).collect(),
            }),
        }
    }

    /// Validates and persists a local theme pack in `theme_packs`. Never writes to `oplog`.
    pub fn import_theme_pack(
        &self,
        raw_json: String,
        now_ms: i64,
    ) -> Result<FfiStoredThemePack, HolmFfiError> {
        let pack = holm_ir::parse_and_validate_theme_pack(&raw_json).map_err(|errs| {
            HolmFfiError::ValidationFailed {
                message: errs
                    .into_iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; "),
            }
        })?;
        let storage = self.lock_storage()?;
        Ok(storage
            .upsert_theme_pack(
                &pack.pack_id,
                &pack.name,
                &pack.name_en,
                &pack.author,
                &raw_json,
                now_ms,
            )?
            .into())
    }

    /// Lists all locally saved theme packs.
    pub fn list_theme_packs(&self) -> Result<Vec<FfiStoredThemePack>, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage
            .list_theme_packs()?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Deletes a locally saved theme pack by `pack_id`. Never writes to `oplog`.
    pub fn delete_theme_pack(&self, pack_id: String) -> Result<bool, HolmFfiError> {
        let storage = self.lock_storage()?;
        Ok(storage.delete_theme_pack(&pack_id)?)
    }

    /// Computes chronological, human-readable evolution filmstrip frames using `holm-ir::diff`.
    pub fn list_evolution_frames(
        &self,
        island_id: String,
    ) -> Result<Vec<FfiEvolutionFrame>, HolmFfiError> {
        let storage = self.lock_storage()?;
        evolution::compute_evolution_frames_for_island(&storage, &island_id)
    }

    /// Extracts a deterministic, WCAG-AA-compliant dominant palette from a 32x32 RGBA buffer.
    pub fn extract_dominant_color(
        &self,
        rgba_32x32: Vec<u8>,
        default_accent_hex: String,
        eink_mode: bool,
    ) -> Result<FfiExtractedPalette, HolmFfiError> {
        let palette = holm_runtime::color_extract::extract_dominant_color(
            &rgba_32x32,
            &default_accent_hex,
            eink_mode,
        );
        Ok(FfiExtractedPalette {
            accent_hex: palette.accent_hex,
            foreground_hex: palette.foreground_hex,
            surface_tint_hex: palette.surface_tint_hex,
            fell_back_to_default: palette.fell_back_to_default,
            grayscale_degraded: palette.grayscale_degraded,
        })
    }
}

impl HolmEngine {
    pub(crate) fn lock_storage(&self) -> Result<MutexGuard<'_, HolmStorage>, HolmFfiError> {
        self.storage.lock().map_err(|_| HolmFfiError::Storage {
            message: "storage mutex poisoned".to_string(),
        })
    }

    fn lock_shaper(&self) -> Result<MutexGuard<'_, ShaperSessionStore>, HolmFfiError> {
        self.shaper.lock().map_err(|_| HolmFfiError::Bridge {
            message: "shaper mutex poisoned".to_string(),
        })
    }
}

fn format_diagnostics(diags: &[DiagnosticError]) -> String {
    diags
        .iter()
        .map(|d| format!("[Gate {} {}] {}: {}", d.gate, d.code, d.path, d.hint))
        .collect::<Vec<_>>()
        .join("; ")
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
