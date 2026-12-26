use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::Instant;

use holm_expr::EvalClock;
use holm_ir::{
    apply_patch_bundle, diff_ir, ActionDef, ActionStep, ChangeScope, ChangeSummaryItem, FieldSpec,
    IslandIr, IslandMeta, NodeDiffKind, PatchBundle, PatchOp, QuerySpec, SchemaSpec, ShapeOutput,
    StateFieldSpec, UnsupportedAlternative, UnsupportedCapability, ViewNode,
};
use holm_runtime::{build_resolved_arena, ResolvedArena};
use holm_storage::{HolmStorage, RevisionRow};
use holm_validator::{validate_candidate, DiagnosticError};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ulid::Ulid;

use crate::context::{
    append_memories_to_user_prompt, append_other_islands_to_user_prompt, build_create_user_prompt,
    build_patch_user_prompt, build_refine_user_prompt, collect_other_islands_catalog,
    pack_other_islands_catalog_block, wants_cross_island, wants_cross_island_navigation,
    wants_cross_island_overview, CROSS_ISLAND_OVERVIEW_GUIDE, SHAPER_SYSTEM_PROMPT,
};
use crate::error::BridgeError;
use crate::normalize::{normalize_output, AppliedRepair, NormalizeContext};

/// Maximum number of LLM attempts per shaping session (1 initial + 5 self-heal retries).
pub const MAX_SHAPE_ATTEMPTS: u8 = 6;

/// Consecutive identical failure fingerprints required before stagnation aborts the loop early.
pub const STALL_FINGERPRINT_LIMIT: u8 = 3;

/// Maximum number of diagnostics embedded in one self-heal prompt (Gate order + path sorted).
pub const MAX_HEAL_DIAGNOSTICS: usize = 8;

/// Maximum bytes of the previous raw output embedded in a self-heal prompt (24 KiB keeps full complex L3 dashboards).
pub const MAX_HEAL_PREV_OUTPUT_BYTES: usize = 24_576;

/// Deterministic Item120 N6 guard state captured at `begin_shape`.
///
/// `None` means the session is not a cross-island overview create (or the catalog is empty), so
/// the additive source-query/navigation checks stay inactive and ordinary creates are unaffected.
#[derive(Debug, Clone)]
struct CrossIslandOverviewGuard {
    /// Real catalog island IDs that a `source_island_id` / `navigate_island` target may use.
    catalog_ids: BTreeSet<String>,
    /// Whether the instruction explicitly requires a navigation/entry action.
    require_navigation: bool,
}

/// Self-heal escalation level (design §1.4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HealLevel {
    /// Heal rounds 1..=2: sanitized diagnostics only.
    L1,
    /// Heal rounds 3..=4: diagnostics plus canonical minimal examples per distinct code.
    L2,
    /// Heal round 5: minimal-change mode (only touch diagnosed paths).
    L3,
}

impl HealLevel {
    /// Maps the upcoming heal index (`1..=MAX_SHAPE_ATTEMPTS - 1`) to its base level.
    #[must_use]
    pub const fn for_heal_idx(heal_idx: u8) -> Self {
        match heal_idx {
            1 | 2 => Self::L1,
            3 | 4 => Self::L2,
            _ => Self::L3,
        }
    }

    /// Upgrades one step when the same failure fingerprint repeats (design §1.4.4).
    #[must_use]
    pub const fn escalate(self) -> Self {
        match self {
            Self::L1 => Self::L2,
            Self::L2 | Self::L3 => Self::L3,
        }
    }

    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::L1 => "L1",
            Self::L2 => "L2",
            Self::L3 => "L3",
        }
    }
}

/// Shaping mode distinguishing L1/L2 incremental patches from L3 island creation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeMode {
    PatchIsland {
        island_id: String,
        selected_ir_node_id: Option<String>,
    },
    CreateIsland,
}

/// Request passed to [`ShaperSessionStore::begin_shape`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShapeRequest {
    pub mode: ShapeMode,
    pub instruction: String,
}

/// Inversion-of-control state machine step returned across FFI to the native Swift/Kotlin driver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::large_enum_variant)]
pub enum ShapeStep {
    NeedLlm {
        session_id: String,
        attempt: u8,
        stage_label: String,
        system_prompt: String,
        user_prompt: String,
    },
    ReadyForPreview {
        session_id: String,
        summary: String,
        change_items: Vec<ChangeSummaryItem>,
        preview_arena: ResolvedArena,
        degradation_note: Option<String>,
    },
    UnsupportedCapability {
        reason: String,
        alternatives: Vec<UnsupportedAlternative>,
    },
    Failed {
        message: String,
        diagnostics: Vec<DiagnosticError>,
    },
}

/// Per-attempt telemetry (design §1.3.3 / P1-5). Every field is populated for attempt 1 as well
/// as later self-heal rounds; `repairs` only carries codes / paths / type labels, never values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepAttemptTrace {
    /// 1..= [`MAX_SHAPE_ATTEMPTS`].
    pub attempt: u8,
    /// Wall-clock time spent on normalize + parse + gates + arena build for this attempt.
    pub validation_elapsed_ms: u64,
    /// Byte length of the user prompt that produced this attempt's raw output.
    pub prompt_bytes: usize,
    /// Byte length of the serialized `PackedIrContext` for the session (constant; 0 for L3).
    pub ir_context_bytes: usize,
    /// Deterministic repairs applied during this attempt.
    pub repairs: Vec<AppliedRepair>,
    /// Gate diagnostics produced by this attempt (empty on success).
    pub diagnostics: Vec<DiagnosticError>,
}

/// A [`ShapeStep`] paired with its [`StepAttemptTrace`].
#[derive(Debug, Clone, PartialEq)]
pub struct TracedShapeStep {
    pub step: ShapeStep,
    pub trace: StepAttemptTrace,
}

#[derive(Debug, Clone)]
struct PendingCommit {
    candidate_ir: IslandIr,
    patch_json: Option<String>,
    summary: String,
    is_create: bool,
    refinement_round: u32,
    instruction_history: Vec<String>,
    accumulated_patch_ops: Vec<PatchOp>,
}

#[derive(Debug, Clone)]
struct InFlightRefinement {
    working_base_ir: Option<IslandIr>,
    active_user_prompt: String,
    next_round: u32,
    pending_instruction: String,
    attempt: u8,
    ir_context_bytes: usize,
    last_prompt_bytes: usize,
    last_diag_fingerprint: Option<u64>,
    recent_fingerprints: Vec<u64>,
    ab_cycle_escalated: bool,
    stall_count: u8,
    heal_level: HealLevel,
}

#[derive(Debug, Clone)]
struct ShaperSession {
    #[allow(dead_code)]
    mode: ShapeMode,
    system_prompt: String,
    /// Whether active StyleLayout / UnitThreshold Shaper Memories are injected into prompts.
    inject_memories: bool,
    /// Snapshot of eligible memories captured at `begin_shape` for follow-up refinement rounds.
    captured_memories: Vec<holm_storage::ShaperMemory>,
    /// Compact read-only schema catalog of other islands captured at `begin_shape` (never records).
    other_islands_catalog_block: String,
    /// Static no-mirror/real-source guide appended after the catalog and re-appended on refine.
    cross_island_guide_block: String,
    /// Additive N6 overview guard (`None` for ordinary/empty-catalog sessions).
    cross_island_overview_guard: Option<CrossIslandOverviewGuard>,
    /// Original persisted IR in SQLite before this session started (`None` for `CreateIsland`).
    original_base_ir: Option<IslandIr>,
    /// Latest validated preview (always preserved during follow-up refine, cancel, or failure).
    pending_commit: Option<PendingCommit>,
    /// Currently active generation or refinement round; `None` when idle in preview.
    in_flight: Option<InFlightRefinement>,
}

/// Thread-safe, synchronous in-memory store driving Holm's inversion-of-control Shaper Step Loop.
#[derive(Debug, Default)]
pub struct ShaperSessionStore {
    sessions: Mutex<HashMap<String, ShaperSession>>,
}

impl ShaperSessionStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a new shaping session and returns the initial [`ShapeStep::NeedLlm`] prompt.
    ///
    /// Strictly reads only the island's schema/IR (never `records`) and generates ≤ 3 synthetic samples locally.
    pub fn begin_shape(
        &self,
        storage: &HolmStorage,
        req: ShapeRequest,
    ) -> Result<ShapeStep, BridgeError> {
        self.begin_shape_with_options(storage, req, true)
    }

    /// Starts a new shaping session with explicit control over whether active Shaper Memories
    /// (`StyleLayout` / `UnitThreshold`, hard-capped at `<= 200` tokens) are appended to the
    /// user prompt.
    pub fn begin_shape_with_options(
        &self,
        storage: &HolmStorage,
        req: ShapeRequest,
        inject_memories: bool,
    ) -> Result<ShapeStep, BridgeError> {
        if req.instruction.trim().is_empty() {
            return Err(BridgeError::InvalidRequest(
                "instruction must not be empty".to_string(),
            ));
        }

        let captured_memories = if inject_memories {
            storage.list_shaper_memories(false)?
        } else {
            Vec::new()
        };

        let (base_ir, raw_user_prompt, ir_context_bytes) = match &req.mode {
            ShapeMode::PatchIsland {
                island_id,
                selected_ir_node_id,
            } => {
                if storage.get_island(island_id)?.is_none() {
                    return Err(BridgeError::IslandNotFound {
                        island_id: island_id.clone(),
                    });
                }
                let head = storage.get_head_revision(island_id)?;
                let ir: IslandIr = serde_json::from_str(&head.ir_json)?;
                let context =
                    crate::context::build_patch_ir_context(&ir, selected_ir_node_id.as_deref())?;
                let ir_context_bytes = serde_json::to_vec(&context).map(|v| v.len()).unwrap_or(0);
                let prompt =
                    build_patch_user_prompt(&ir, selected_ir_node_id.as_deref(), &req.instruction)?;
                (Some(ir), prompt, ir_context_bytes)
            }
            ShapeMode::CreateIsland => (None, build_create_user_prompt(&req.instruction), 0),
        };

        let exclude_island_id = match &req.mode {
            ShapeMode::PatchIsland { island_id, .. } => Some(island_id.as_str()),
            ShapeMode::CreateIsland => None,
        };
        let other_islands = collect_other_islands_catalog(storage, exclude_island_id)?;
        let include_cross_island_hint = matches!(&req.mode, ShapeMode::CreateIsland)
            || wants_cross_island(&req.instruction, &other_islands);
        let (other_islands_catalog_block, _) =
            pack_other_islands_catalog_block(&other_islands, include_cross_island_hint);
        let cross_island_guide_block =
            if !other_islands.is_empty() && wants_cross_island(&req.instruction, &other_islands) {
                CROSS_ISLAND_OVERVIEW_GUIDE.to_string()
            } else {
                String::new()
            };
        let cross_island_overview_guard = if matches!(&req.mode, ShapeMode::CreateIsland)
            && !other_islands.is_empty()
            && wants_cross_island_overview(&req.instruction)
        {
            Some(CrossIslandOverviewGuard {
                catalog_ids: other_islands
                    .iter()
                    .map(|entry| entry.island_id.clone())
                    .collect(),
                require_navigation: wants_cross_island_navigation(&req.instruction),
            })
        } else {
            None
        };

        let (user_prompt, _included_memories) = if inject_memories {
            append_memories_to_user_prompt(&raw_user_prompt, &captured_memories)
        } else {
            (raw_user_prompt, 0)
        };
        let user_prompt =
            append_other_islands_to_user_prompt(&user_prompt, &other_islands_catalog_block);
        let user_prompt =
            append_other_islands_to_user_prompt(&user_prompt, &cross_island_guide_block);

        let session_id = Ulid::new().to_string();
        let system_prompt = SHAPER_SYSTEM_PROMPT.to_string();
        let last_prompt_bytes = user_prompt.len();
        let session = ShaperSession {
            mode: req.mode,
            system_prompt: system_prompt.clone(),
            inject_memories,
            captured_memories,
            other_islands_catalog_block,
            cross_island_guide_block,
            cross_island_overview_guard,
            original_base_ir: base_ir.clone(),
            pending_commit: None,
            in_flight: Some(InFlightRefinement {
                working_base_ir: base_ir,
                active_user_prompt: user_prompt.clone(),
                next_round: 0,
                pending_instruction: req.instruction,
                attempt: 1,
                ir_context_bytes,
                last_prompt_bytes,
                last_diag_fingerprint: None,
                recent_fingerprints: Vec::new(),
                ab_cycle_escalated: false,
                stall_count: 0,
                heal_level: HealLevel::L1,
            }),
        };

        {
            let mut map = self
                .sessions
                .lock()
                .map_err(|_| BridgeError::LockPoisoned)?;
            map.insert(session_id.clone(), session);
        }

        Ok(ShapeStep::NeedLlm {
            session_id,
            attempt: 1,
            stage_label: "正在生成修改方案".to_string(),
            system_prompt,
            user_prompt,
        })
    }

    /// Starts a follow-up refinement round (`k >= 1`) on an existing ready preview session
    /// without discarding the prior validated `pending_commit`.
    pub fn refine_shape(
        &self,
        session_id: &str,
        follow_up_instruction: &str,
        selected_ir_node_id: Option<&str>,
    ) -> Result<ShapeStep, BridgeError> {
        if follow_up_instruction.trim().is_empty() {
            return Err(BridgeError::InvalidRequest(
                "follow-up instruction must not be empty".to_string(),
            ));
        }

        let mut map = self
            .sessions
            .lock()
            .map_err(|_| BridgeError::LockPoisoned)?;
        let Some(entry) = map.get_mut(session_id) else {
            return Err(BridgeError::SessionNotFound {
                session_id: session_id.to_string(),
            });
        };
        if entry.in_flight.is_some() {
            return Err(BridgeError::SessionBusy {
                session_id: session_id.to_string(),
            });
        }
        let Some(prev) = entry.pending_commit.as_ref() else {
            return Err(BridgeError::SessionNotReady {
                session_id: session_id.to_string(),
            });
        };

        let raw_user_prompt = build_refine_user_prompt(
            &prev.candidate_ir,
            selected_ir_node_id,
            &prev.instruction_history,
            follow_up_instruction,
        )?;
        let (user_prompt, _included_memories) = if entry.inject_memories {
            append_memories_to_user_prompt(&raw_user_prompt, &entry.captured_memories)
        } else {
            (raw_user_prompt, 0)
        };
        let user_prompt =
            append_other_islands_to_user_prompt(&user_prompt, &entry.other_islands_catalog_block);
        let user_prompt =
            append_other_islands_to_user_prompt(&user_prompt, &entry.cross_island_guide_block);
        let next_round = prev.refinement_round + 1;
        let system_prompt = entry.system_prompt.clone();

        entry.in_flight = Some(InFlightRefinement {
            working_base_ir: Some(prev.candidate_ir.clone()),
            active_user_prompt: user_prompt.clone(),
            next_round,
            pending_instruction: follow_up_instruction.to_string(),
            attempt: 1,
            ir_context_bytes: context_bytes_in_prompt(&user_prompt),
            last_prompt_bytes: user_prompt.len(),
            last_diag_fingerprint: None,
            recent_fingerprints: Vec::new(),
            ab_cycle_escalated: false,
            stall_count: 0,
            heal_level: HealLevel::L1,
        });

        Ok(ShapeStep::NeedLlm {
            session_id: session_id.to_string(),
            attempt: 1,
            stage_label: format!("正在生成第 {} 轮微调方案", next_round + 1),
            system_prompt,
            user_prompt,
        })
    }

    /// Cancels an in-flight refinement round while preserving any prior validated preview.
    ///
    /// If the session has no prior `pending_commit` (e.g. round 0 aborted), removes the session.
    pub fn cancel_refine(&self, session_id: &str) {
        if let Ok(mut map) = self.sessions.lock() {
            if let Some(entry) = map.get_mut(session_id) {
                if entry.pending_commit.is_some() {
                    entry.in_flight = None;
                } else {
                    map.remove(session_id);
                }
            }
        }
    }

    /// Advances the state machine with one raw LLM response, running deterministic auto-repair,
    /// patch application, all 4 validation gates (including Shadow Dry-Run), and up to 5 automatic
    /// self-heal loops (the same budget applies to every refinement round).
    pub fn step_shape(
        &self,
        storage: &HolmStorage,
        session_id: &str,
        raw_llm_output: &str,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<ShapeStep, BridgeError> {
        Ok(self
            .step_shape_with_trace(storage, session_id, raw_llm_output, now_ms, tz_offset_secs)?
            .step)
    }

    /// Same as [`Self::step_shape`] but additionally returns a structured
    /// [`StepAttemptTrace`] (design §1.3.3 / P1-5).
    pub fn step_shape_with_trace(
        &self,
        storage: &HolmStorage,
        session_id: &str,
        raw_llm_output: &str,
        now_ms: i64,
        tz_offset_secs: i32,
    ) -> Result<TracedShapeStep, BridgeError> {
        let (session, in_flight) = {
            let map = self
                .sessions
                .lock()
                .map_err(|_| BridgeError::LockPoisoned)?;
            let Some(s) = map.get(session_id) else {
                return Err(BridgeError::SessionNotFound {
                    session_id: session_id.to_string(),
                });
            };
            let Some(in_flight) = s.in_flight.clone() else {
                if s.pending_commit.is_some() {
                    return Err(BridgeError::SessionAlreadyReady {
                        session_id: session_id.to_string(),
                    });
                }
                return Err(BridgeError::SessionNotReady {
                    session_id: session_id.to_string(),
                });
            };
            (s.clone(), in_flight)
        };

        let started = Instant::now();
        let eval = evaluate_llm_attempt(
            &session,
            &in_flight,
            storage,
            raw_llm_output,
            now_ms,
            tz_offset_secs,
        )?;
        let validation_elapsed_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;

        // The prompt that produced this raw output is the one recorded at the previous NeedLlm.
        let prompt_bytes = in_flight.last_prompt_bytes;
        let ir_context_bytes = in_flight.ir_context_bytes;
        let attempt = in_flight.attempt;

        let trace_for =
            |repairs: Vec<AppliedRepair>, diagnostics: Vec<DiagnosticError>| StepAttemptTrace {
                attempt,
                validation_elapsed_ms,
                prompt_bytes,
                ir_context_bytes,
                repairs,
                diagnostics,
            };

        match eval {
            AttemptEvaluation::Valid {
                candidate_ir,
                patch_json,
                summary,
                change_items,
                preview_arena,
                is_create,
                repairs,
                accumulated_patch_ops,
                degradation_note,
            } => {
                let trace = trace_for(repairs, Vec::new());
                let mut map = self
                    .sessions
                    .lock()
                    .map_err(|_| BridgeError::LockPoisoned)?;
                let Some(entry) = map.get_mut(session_id) else {
                    return Err(BridgeError::SessionNotFound {
                        session_id: session_id.to_string(),
                    });
                };
                let mut instruction_history = entry
                    .pending_commit
                    .as_ref()
                    .map(|p| p.instruction_history.clone())
                    .unwrap_or_default();
                instruction_history.push(in_flight.pending_instruction);

                entry.pending_commit = Some(PendingCommit {
                    candidate_ir: *candidate_ir,
                    patch_json,
                    summary: summary.clone(),
                    is_create,
                    refinement_round: in_flight.next_round,
                    instruction_history,
                    accumulated_patch_ops,
                });
                entry.in_flight = None;
                Ok(TracedShapeStep {
                    step: ShapeStep::ReadyForPreview {
                        session_id: session_id.to_string(),
                        summary,
                        change_items,
                        preview_arena,
                        degradation_note,
                    },
                    trace,
                })
            }
            AttemptEvaluation::Unsupported {
                capability,
                repairs,
            } => {
                // Immediately terminate without retrying or counting as a Gate failure.
                let trace = trace_for(repairs, Vec::new());
                let mut map = self
                    .sessions
                    .lock()
                    .map_err(|_| BridgeError::LockPoisoned)?;
                if let Some(entry) = map.get_mut(session_id) {
                    if entry.pending_commit.is_some() {
                        entry.in_flight = None;
                    } else {
                        map.remove(session_id);
                    }
                }
                Ok(TracedShapeStep {
                    step: ShapeStep::UnsupportedCapability {
                        reason: capability.reason,
                        alternatives: capability.alternatives,
                    },
                    trace,
                })
            }
            AttemptEvaluation::Diagnostics {
                diagnostics,
                repairs,
            } => {
                let fingerprint = failure_fingerprint(&diagnostics);
                let stall_count = if in_flight.last_diag_fingerprint == Some(fingerprint) {
                    in_flight.stall_count.saturating_add(1)
                } else {
                    1
                };
                let mut recent_fingerprints = in_flight.recent_fingerprints.clone();
                recent_fingerprints.push(fingerprint);
                if recent_fingerprints.len() > 4 {
                    let excess = recent_fingerprints.len() - 4;
                    recent_fingerprints.drain(0..excess);
                }
                let ab_cycle = is_ab_cycle(&recent_fingerprints);
                let exhausted = in_flight.attempt >= MAX_SHAPE_ATTEMPTS;
                let consecutive_stalled = stall_count >= STALL_FINGERPRINT_LIMIT;
                let ab_stalled_after_l3 = in_flight.ab_cycle_escalated
                    && (ab_cycle || in_flight.heal_level == HealLevel::L3);
                let stalled = consecutive_stalled || ab_stalled_after_l3;

                if exhausted || stalled {
                    let message = if ab_stalled_after_l3 && !exhausted {
                        format!(
                            "检测到校验问题 AB 循环震荡且 L3 最小改动仍未收敛，提前终止（{} 项问题）",
                            diagnostics.len()
                        )
                    } else if consecutive_stalled && !exhausted {
                        format!(
                            "连续 {stall_count} 次出现相同校验问题，判定停滞并提前终止（{} 项问题）",
                            diagnostics.len()
                        )
                    } else {
                        format!(
                            "经过 {} 次尝试仍未通过校验（{} 项问题）",
                            in_flight.attempt,
                            diagnostics.len()
                        )
                    };
                    let trace = trace_for(repairs, diagnostics.clone());
                    {
                        let mut map = self
                            .sessions
                            .lock()
                            .map_err(|_| BridgeError::LockPoisoned)?;
                        if let Some(entry) = map.get_mut(session_id) {
                            if entry.pending_commit.is_some() {
                                // Preserve prior validated preview across failed follow-up refinement.
                                entry.in_flight = None;
                            } else {
                                map.remove(session_id);
                            }
                        }
                    }
                    return Ok(TracedShapeStep {
                        step: ShapeStep::Failed {
                            message,
                            diagnostics,
                        },
                        trace,
                    });
                }

                let next_attempt = in_flight.attempt + 1;
                let heal_idx = next_attempt - 1;
                let max_heals = MAX_SHAPE_ATTEMPTS - 1;
                let mut heal_level = HealLevel::for_heal_idx(heal_idx);
                if stall_count >= 2 {
                    heal_level = heal_level.escalate();
                }
                let mut ab_cycle_escalated = in_flight.ab_cycle_escalated;
                if ab_cycle {
                    heal_level = HealLevel::L3;
                    ab_cycle_escalated = true;
                }
                let stage_label = format!("正在自动修复校验问题 ({heal_idx}/{max_heals})");
                let retry_prompt = build_self_heal_prompt(
                    &in_flight.active_user_prompt,
                    raw_llm_output,
                    &diagnostics,
                    in_flight.working_base_ir.as_ref(),
                    heal_idx,
                    max_heals,
                    heal_level,
                );
                let next_prompt_bytes = retry_prompt.len();
                let trace = trace_for(repairs, diagnostics.clone());

                {
                    let mut map = self
                        .sessions
                        .lock()
                        .map_err(|_| BridgeError::LockPoisoned)?;
                    if let Some(entry) = map.get_mut(session_id) {
                        if let Some(inf) = entry.in_flight.as_mut() {
                            inf.attempt = next_attempt;
                            inf.last_prompt_bytes = next_prompt_bytes;
                            inf.last_diag_fingerprint = Some(fingerprint);
                            inf.recent_fingerprints = recent_fingerprints;
                            inf.ab_cycle_escalated = ab_cycle_escalated;
                            inf.stall_count = stall_count;
                            inf.heal_level = heal_level;
                        }
                    }
                }

                Ok(TracedShapeStep {
                    step: ShapeStep::NeedLlm {
                        session_id: session_id.to_string(),
                        attempt: next_attempt,
                        stage_label,
                        system_prompt: session.system_prompt,
                        user_prompt: retry_prompt,
                    },
                    trace,
                })
            }
        }
    }

    /// Atomically persists the validated preview candidate as a new island or revision and clears the session.
    pub fn commit_shape(
        &self,
        storage: &HolmStorage,
        session_id: &str,
        now_ms: i64,
    ) -> Result<RevisionRow, BridgeError> {
        let (original_base_ir, pending) = {
            let map = self
                .sessions
                .lock()
                .map_err(|_| BridgeError::LockPoisoned)?;
            let Some(session) = map.get(session_id) else {
                return Err(BridgeError::SessionNotFound {
                    session_id: session_id.to_string(),
                });
            };
            if session.in_flight.is_some() {
                return Err(BridgeError::SessionBusy {
                    session_id: session_id.to_string(),
                });
            }
            let Some(pending) = session.pending_commit.clone() else {
                return Err(BridgeError::SessionNotReady {
                    session_id: session_id.to_string(),
                });
            };
            (session.original_base_ir.clone(), pending)
        };

        let ir_json = serde_json::to_string_pretty(&pending.candidate_ir)?;
        let rev = if pending.is_create {
            storage.create_island(
                &pending.candidate_ir.meta.island_id,
                &pending.candidate_ir.meta.name,
                &ir_json,
                &pending.summary,
                now_ms,
            )?
        } else {
            let bump_schema_rev = original_base_ir
                .as_ref()
                .is_some_and(|base| base.schema != pending.candidate_ir.schema);
            storage.commit_revision(
                &pending.candidate_ir.meta.island_id,
                Some(&pending.candidate_ir.meta.name),
                &ir_json,
                pending.patch_json.as_deref(),
                &pending.summary,
                bump_schema_rev,
                now_ms,
            )?
        };

        let mut map = self
            .sessions
            .lock()
            .map_err(|_| BridgeError::LockPoisoned)?;
        map.remove(session_id);

        Ok(rev)
    }

    /// Discards an active shaping session with zero storage side effects.
    pub fn discard_shape(&self, session_id: &str) {
        if let Ok(mut map) = self.sessions.lock() {
            map.remove(session_id);
        }
    }

    /// Returns the number of currently active sessions in memory (primarily for diagnostics/tests).
    #[must_use]
    pub fn active_session_count(&self) -> usize {
        self.sessions.lock().map(|m| m.len()).unwrap_or(0)
    }
}

fn context_bytes_in_prompt(prompt: &str) -> usize {
    let Some((_, rest)) = prompt.split_once("```json") else {
        return 0;
    };
    let Some((json, _)) = rest.split_once("```") else {
        return 0;
    };
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|value| value.get("ir_context").cloned())
        .map_or(0, |context| context.to_string().len())
}

#[allow(clippy::large_enum_variant)]
enum AttemptEvaluation {
    Valid {
        candidate_ir: Box<IslandIr>,
        patch_json: Option<String>,
        summary: String,
        change_items: Vec<ChangeSummaryItem>,
        preview_arena: ResolvedArena,
        is_create: bool,
        accumulated_patch_ops: Vec<PatchOp>,
        degradation_note: Option<String>,
        repairs: Vec<AppliedRepair>,
    },
    Unsupported {
        capability: UnsupportedCapability,
        repairs: Vec<AppliedRepair>,
    },
    Diagnostics {
        diagnostics: Vec<DiagnosticError>,
        repairs: Vec<AppliedRepair>,
    },
}

/// Item120 N6 deterministic cross-island overview checks.
///
/// Returns gate-2 diagnostics with the exact fixed codes when the candidate IR lacks a real
/// catalog-source query or (for navigation-intent instructions) a catalog-target
/// `navigate_island` step. The hints are bounded by [`DiagnosticError::sanitized`] and explicitly
/// direct the model to real `source_island_id`/entity names and to deleting local mirrors.
fn evaluate_overview_guard(
    candidate_ir: &IslandIr,
    guard: &CrossIslandOverviewGuard,
) -> Vec<DiagnosticError> {
    let mut diagnostics = Vec::new();

    let has_catalog_source_query = candidate_ir.queries.values().any(|query| {
        query
            .source_island_id
            .as_deref()
            .is_some_and(|source_id| guard.catalog_ids.contains(source_id))
    });
    if !has_catalog_source_query {
        diagnostics.push(DiagnosticError::sanitized(
            2,
            "queries",
            "cross_island_overview_requires_source_query",
            "at least one query with source_island_id equal to a catalog island id",
            "no catalog-backed source_island_id query",
            "跨岛总览必须直接读取真实源小岛：给跨岛查询设置 source_island_id（逐字使用 catalog 中的真实 island_id）与真实 entity/字段名，并删除本岛镜像实体与镜像记录，禁止用本地 mirror 伪造汇总。",
        ));
    }

    if guard.require_navigation {
        let has_catalog_navigation = candidate_ir.actions.values().any(|action_def| {
            action_def.steps.iter().any(|step| {
                matches!(
                    step,
                    ActionStep::NavigateIsland { target_island_id, .. }
                        if guard.catalog_ids.contains(target_island_id)
                )
            })
        });
        if !has_catalog_navigation {
            diagnostics.push(DiagnosticError::sanitized(
                2,
                "actions",
                "cross_island_overview_requires_navigation",
                "at least one navigate_island step targeting a catalog island id",
                "no catalog-target navigate_island step",
                "需求明确要求跳转/入口：添加 {\"op\":\"navigate_island\",\"target_island_id\":\"<catalog 真实 island_id>\",\"view_id\":\"home\"}；查询仍须带真实 source_island_id 并删除本地镜像。",
            ));
        }
    }

    diagnostics
}

fn evaluate_llm_attempt(
    session: &ShaperSession,
    in_flight: &InFlightRefinement,
    storage: &HolmStorage,
    raw_llm_output: &str,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<AttemptEvaluation, BridgeError> {
    let norm_ctx = NormalizeContext::new(in_flight.working_base_ir.as_ref());
    let mut normalized = match normalize_output(raw_llm_output, &norm_ctx) {
        Ok(out) => out,
        Err(diag) => {
            return Ok(AttemptEvaluation::Diagnostics {
                diagnostics: vec![*diag],
                repairs: Vec::new(),
            });
        }
    };
    let mut repairs = normalized.repairs;

    // Extract transient UI-only degradation note so it never leaks into persisted IR/patch JSON.
    let degradation_note = normalized
        .value
        .as_object_mut()
        .and_then(|obj| obj.remove("degradation_note"))
        .and_then(|v| v.as_str().map(str::to_owned))
        .and_then(|s| {
            crate::normalize::sanitize_user_copy(&s, crate::normalize::MAX_DEGRADATION_NOTE_CHARS)
        });

    let parsed = match parse_normalized_shape_output(&normalized.value) {
        Ok(out) => out,
        Err(diag) => {
            return Ok(AttemptEvaluation::Diagnostics {
                diagnostics: vec![*diag],
                repairs,
            });
        }
    };

    let (mut candidate_ir, patch_bundle_opt) = match (in_flight.working_base_ir.as_ref(), parsed) {
        (_, ShapeOutput::Unsupported(capability)) => {
            return Ok(AttemptEvaluation::Unsupported {
                capability,
                repairs,
            });
        }
        (Some(working_base), ShapeOutput::Patch(bundle)) => {
            match apply_patch_bundle(working_base, &bundle) {
                Ok(cand) => (cand, Some(bundle)),
                Err(patch_diags) => {
                    let mapped = patch_diags
                        .iter()
                        .map(DiagnosticError::from_patch_diagnostic)
                        .collect();
                    return Ok(AttemptEvaluation::Diagnostics {
                        diagnostics: mapped,
                        repairs,
                    });
                }
            }
        }
        (Some(_), ShapeOutput::CreateIsland(_)) => {
            return Ok(AttemptEvaluation::Diagnostics {
                diagnostics: vec![DiagnosticError::sanitized(
                    1,
                    "shape_output.kind",
                    "wrong_shape_output_kind",
                    "\"patch\"",
                    "\"create_island\"",
                    "Current session edits an existing island; output `{\"kind\":\"patch\", ...}`",
                )],
                repairs,
            });
        }
        (None, ShapeOutput::CreateIsland(ir)) => (ir, None),
        (None, ShapeOutput::Patch(_)) => {
            return Ok(AttemptEvaluation::Diagnostics {
                diagnostics: vec![
                    DiagnosticError::sanitized(
                        1,
                        "shape_output.kind",
                        "wrong_shape_output_kind",
                        "\"create_island\"",
                        "\"patch\"",
                        "Current session creates a new island; output `{\"kind\":\"create_island\", ...}`",
                    ),
                ],
                repairs,
            });
        }
    };

    let is_create = session.original_base_ir.is_none();
    let remaining_repairs = crate::normalize::MAX_REPAIRS_PER_ROUND.saturating_sub(repairs.len());
    repairs.extend(crate::normalize::auto_repair_candidate_ir_with_budget(
        in_flight.working_base_ir.as_ref(),
        &mut candidate_ir,
        remaining_repairs,
    ));

    if is_create && storage.get_island(&candidate_ir.meta.island_id)?.is_some() {
        return Ok(AttemptEvaluation::Diagnostics {
            diagnostics: vec![DiagnosticError::sanitized(
                1,
                "meta.island_id",
                "island_already_exists",
                "unique new island_id",
                candidate_ir.meta.island_id,
                "Choose a fresh `meta.island_id` not already taken in storage",
            )],
            repairs,
        });
    }

    let report = validate_candidate(
        session.original_base_ir.as_ref(),
        &candidate_ir,
        Some(storage),
        now_ms,
        tz_offset_secs,
    );
    if !report.is_valid() {
        return Ok(AttemptEvaluation::Diagnostics {
            diagnostics: report.errors,
            repairs,
        });
    }

    // Item120 N6 additive guard: a cross-island overview must read real catalog source islands
    // (and carry a catalog-target navigation entry when the instruction asks for one). Runs only
    // after every existing Gate passes, so it never weakens or replaces earlier checks.
    if let Some(guard) = &session.cross_island_overview_guard {
        let mut guard_diagnostics = evaluate_overview_guard(&candidate_ir, guard);
        if !guard_diagnostics.is_empty() {
            // Gate-2 diagnostics are capped/sanitized by `DiagnosticError::sanitized`; the
            // concrete hints tell the model to use real ids and delete local mirrors so healing
            // converges within the limited rounds.
            guard_diagnostics.sort_by(|a, b| a.code.cmp(&b.code));
            return Ok(AttemptEvaluation::Diagnostics {
                diagnostics: guard_diagnostics,
                repairs,
            });
        }
    }

    let diff_summary = build_diff_and_summary(session, &candidate_ir, patch_bundle_opt)?;

    let shadow = storage.clone_to_memory()?;
    let preview_arena = build_resolved_arena(
        &candidate_ir,
        &shadow,
        &candidate_ir.meta.island_id,
        "home",
        &BTreeMap::new(),
        &BTreeMap::new(),
        EvalClock::new(now_ms, tz_offset_secs),
        1,
        diff_summary.ir_diff.as_ref(),
    )?;

    Ok(AttemptEvaluation::Valid {
        candidate_ir: Box::new(candidate_ir),
        patch_json: diff_summary.patch_json,
        summary: diff_summary.summary,
        change_items: diff_summary.change_items,
        preview_arena,
        is_create,
        repairs,
        accumulated_patch_ops: diff_summary.accumulated_patch_ops,
        degradation_note,
    })
}

/// Deserializes an already-normalized JSON value into [`ShapeOutput`], pinpointing the failing
/// path with [`diagnose_shape_value_error`] on schema mismatch.
fn parse_normalized_shape_output(value: &Value) -> Result<ShapeOutput, Box<DiagnosticError>> {
    let pretty = serde_json::to_string_pretty(value).map_err(|err| {
        Box::new(DiagnosticError::sanitized(
            1,
            "shape_output",
            "llm_output_parse_error",
            "valid ShapeOutput JSON",
            "json_reserialize_failed",
            format!("Fix JSON structure: {err}"),
        ))
    })?;
    serde_json::from_str::<ShapeOutput>(&pretty).map_err(|err| {
        let (diag_path, specific_err) = diagnose_shape_value_error(value, &err.to_string());
        Box::new(DiagnosticError::sanitized(
            1,
            diag_path,
            "llm_output_parse_error",
            "valid ShapeOutput JSON (`kind`: \"patch\", \"create_island\", or \"unsupported\")",
            "invalid_json_or_schema",
            build_shape_schema_hint(&specific_err),
        ))
    })
}

/// Stable FNV-1a fingerprint of the sorted diagnostic failure set.
///
/// For `Gate 1` `llm_output_parse_error` diagnostics, includes the normalized error summary
/// (e.g. `expected ',' or '}' at line 1 column 2475`, without any context snippet text) so
/// distinct syntax/schema failures at different positions or categories do not falsely trip the
/// stall detector, while repeated identical errors still abort cleanly.
fn failure_fingerprint(diagnostics: &[DiagnosticError]) -> u64 {
    let mut keys: Vec<String> = diagnostics
        .iter()
        .map(|d| {
            if d.code == "llm_output_parse_error" {
                let first_line = d.hint.lines().next().unwrap_or("");
                format!(
                    "{}|{}|{}|{}|{}",
                    d.gate, d.code, d.path, d.actual, first_line
                )
            } else {
                format!("{}|{}|{}", d.gate, d.code, d.path)
            }
        })
        .collect();
    keys.sort();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for key in keys {
        for byte in key.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0x1f;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Probes the repaired JSON tree segment-by-segment to pinpoint the exact failing field path
/// even when `#[serde(tag = "...")]` or `#[serde(flatten)]` hides line/column information.
fn diagnose_shape_value_error(value: &Value, fallback_err: &str) -> (String, String) {
    let Some(root) = value.as_object() else {
        return ("shape_output".to_string(), fallback_err.to_string());
    };

    match root.get("kind").and_then(Value::as_str) {
        Some("create_island") => diagnose_create_island_error(root, fallback_err),
        Some("patch") => diagnose_patch_error(root, fallback_err),
        Some("unsupported") => ("shape_output".to_string(), fallback_err.to_string()),
        _ => (
            "shape_output.kind".to_string(),
            "missing field `kind` (expected \"create_island\", \"patch\", or \"unsupported\")"
                .to_string(),
        ),
    }
}

fn diagnose_create_island_error(root: &Map<String, Value>, fallback_err: &str) -> (String, String) {
    for req in ["ir_version", "meta", "schema", "views"] {
        if !root.contains_key(req) {
            return ("shape_output".to_string(), format!("missing field `{req}`"));
        }
    }

    if let Some(meta) = root.get("meta") {
        if let Err(e) = serde_json::from_value::<IslandMeta>(meta.clone()) {
            return ("meta".to_string(), e.to_string());
        }
    }

    if let Some(schema) = root.get("schema") {
        if let Err(e) = serde_json::from_value::<SchemaSpec>(schema.clone()) {
            if let Some(Value::Object(entities)) = schema.get("entities") {
                for (eid, entity_val) in entities {
                    if let Some(Value::Object(fields)) = entity_val.get("fields") {
                        for (fid, fspec) in fields {
                            if let Err(fe) = serde_json::from_value::<FieldSpec>(fspec.clone()) {
                                return (
                                    format!("schema.entities.{eid}.fields.{fid}"),
                                    fe.to_string(),
                                );
                            }
                        }
                    } else {
                        return (
                            format!("schema.entities.{eid}"),
                            "missing field `fields`".to_string(),
                        );
                    }
                }
            }
            return ("schema".to_string(), e.to_string());
        }
    }

    if let Some(Value::Object(state)) = root.get("state") {
        for (k, spec) in state {
            if let Err(e) = serde_json::from_value::<StateFieldSpec>(spec.clone()) {
                return (format!("state.{k}"), e.to_string());
            }
        }
    } else if root.get("state").is_some() {
        return (
            "state".to_string(),
            "expected object mapping state keys to {\"field_type\":...,\"default\":...}"
                .to_string(),
        );
    }

    if let Some(Value::Object(queries)) = root.get("queries") {
        for (qid, qspec) in queries {
            if let Err(e) = serde_json::from_value::<QuerySpec>(qspec.clone()) {
                return (format!("queries.{qid}"), e.to_string());
            }
        }
    } else if root.get("queries").is_some() {
        return (
            "queries".to_string(),
            "expected object mapping query_id to QuerySpec".to_string(),
        );
    }

    if let Some(Value::Object(actions)) = root.get("actions") {
        for (aid, adef) in actions {
            if let Err(e) = serde_json::from_value::<ActionDef>(adef.clone()) {
                if let Some(Value::Array(steps)) = adef.get("steps") {
                    for (idx, step) in steps.iter().enumerate() {
                        if let Err(se) = serde_json::from_value::<ActionStep>(step.clone()) {
                            let step_path = format!("actions.{aid}.steps[{idx}]");
                            if let Some(step_obj) = step.as_object() {
                                for map_key in ["data", "params"] {
                                    if let Some(Value::Object(entries)) = step_obj.get(map_key) {
                                        for (ek, ev) in entries {
                                            if !ev.is_string() {
                                                return (
                                                    format!("{step_path}.{map_key}.{ek}"),
                                                    format!(
                                                        "expected a string value, got {}",
                                                        json_type_label(ev)
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            return (step_path, se.to_string());
                        }
                    }
                }
                return (format!("actions.{aid}"), e.to_string());
            }
        }
    } else if root.get("actions").is_some() {
        return (
            "actions".to_string(),
            "expected object mapping action_id to {\"confirm\":null,\"steps\":[...]}".to_string(),
        );
    }

    if let Some(Value::Object(views)) = root.get("views") {
        for (vid, vnode) in views {
            if let Err(e) = serde_json::from_value::<ViewNode>(vnode.clone()) {
                return diagnose_view_node_error(&format!("views.{vid}"), vnode, &e.to_string());
            }
        }
    }

    ("shape_output".to_string(), fallback_err.to_string())
}

fn json_type_label(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "map",
    }
}

fn diagnose_view_node_error(path: &str, node: &Value, fallback_err: &str) -> (String, String) {
    if let Some(obj) = node.as_object() {
        for slot in ["toolbar", "children"] {
            if let Some(Value::Array(items)) = obj.get(slot) {
                for (idx, child) in items.iter().enumerate() {
                    if let Err(e) = serde_json::from_value::<ViewNode>(child.clone()) {
                        return diagnose_view_node_error(
                            &format!("{path}.{slot}[{idx}]"),
                            child,
                            &e.to_string(),
                        );
                    }
                }
            }
        }
        for box_slot in ["item_template", "empty_state"] {
            if let Some(child) = obj.get(box_slot) {
                if let Err(e) = serde_json::from_value::<ViewNode>(child.clone()) {
                    return diagnose_view_node_error(
                        &format!("{path}.{box_slot}"),
                        child,
                        &e.to_string(),
                    );
                }
            }
        }
    }
    (path.to_string(), fallback_err.to_string())
}

fn diagnose_patch_error(root: &Map<String, Value>, fallback_err: &str) -> (String, String) {
    if !root.contains_key("summary") {
        return (
            "shape_output.summary".to_string(),
            "missing field `summary`".to_string(),
        );
    }
    let Some(Value::Array(ops)) = root.get("ops") else {
        return (
            "shape_output.ops".to_string(),
            "missing or non-array field `ops`".to_string(),
        );
    };
    for (idx, op) in ops.iter().enumerate() {
        if let Err(e) = serde_json::from_value::<PatchOp>(op.clone()) {
            let op_path = format!("ops[{idx}]");
            if let Some(node) = op.get("node").or_else(|| op.get("new_node")) {
                if let Err(ne) = serde_json::from_value::<ViewNode>(node.clone()) {
                    let sub_key = if op.get("node").is_some() {
                        "node"
                    } else {
                        "new_node"
                    };
                    return diagnose_view_node_error(
                        &format!("{op_path}.{sub_key}"),
                        node,
                        &ne.to_string(),
                    );
                }
            }
            return (op_path, e.to_string());
        }
    }
    ("shape_output".to_string(), fallback_err.to_string())
}

fn build_shape_schema_hint(err_msg: &str) -> String {
    if err_msg.contains("missing field `steps`") || err_msg.contains("ActionDef") {
        return format!(
            "Each actions.<id> must be {{\"confirm\":null,\"steps\":[{{\"op\":...}}]}}, not a bare array or string. {err_msg}"
        );
    }
    if err_msg.contains("missing field `field_type`") {
        return format!(
            "Schema fields & state must use \"field_type\":\"text|number|timestamp|enum|bool\" (not \"type\"). {err_msg}"
        );
    }
    if err_msg.contains("missing field `else_steps`") {
        return format!("Branch step must use \"else_steps\":[...] (not \"else\"). {err_msg}");
    }
    if err_msg.contains("missing field `empty_state`")
        || err_msg.contains("missing field `item_template`")
    {
        return "List requires \"data\":\"queries.<id>\", \"item_template\":{\"id\":...,\"type\":\"record_row\",...}, \"empty_state\":{\"id\":...,\"type\":\"empty_state\",\"title\":\"...\"}."
            .to_string();
    }
    if err_msg.contains("missing field `ir_version`")
        || err_msg.contains("missing field `views`")
        || err_msg.contains("missing field `schema`")
    {
        return format!(
            "CreateIsland puts kind:\"create_island\", ir_version:\"0.5\", meta, schema, state, queries, views:{{home:...}}, actions at top level. {err_msg}"
        );
    }
    if err_msg.contains("missing field `summary`") || err_msg.contains("missing field `ops`") {
        return format!(
            "Patch puts \"kind\":\"patch\", \"summary\":\"...\", \"ops\":[...] at top level. {err_msg}"
        );
    }
    if err_msg.contains("missing field `kind`") {
        return "Top-level JSON must include \"kind\":\"create_island\" (L3), \"kind\":\"patch\" (L1/L2), or \"kind\":\"unsupported\"."
            .to_string();
    }
    if err_msg.contains("missing field `position`") {
        return "PatchOp anchor must be {\"position\":\"append\"|\"prepend\"} or {\"position\":\"before\"|\"after\",\"sibling_id\":\"...\"}."
            .to_string();
    }
    if err_msg.contains("missing field `submit_action`") {
        return format!(
            "Form requires entity, mode:\"create\"|\"edit\", submit_action, children:[field_input]. {err_msg}"
        );
    }
    if err_msg.contains("unknown variant") {
        if err_msg.contains("insert_record") || err_msg.contains("validate") {
            return "ActionStep.op must be: validate, set_state, branch, insert_record, update_record, delete_record, navigate, dismiss, toast, haptic."
                .to_string();
        }
        if err_msg.contains("metric_grid") || err_msg.contains("record_row") {
            return "ViewNode.type must be: page, section, v_stack, h_stack, metric_grid, metric_card, chart, list, record_row, empty_state, text, action_chips, chip_item, button, icon_button, search_bar, progress_bar, segmented_control, form, field_input."
                .to_string();
        }
        if err_msg.contains("ui.insert_node") || err_msg.contains("schema.add_field") {
            return "PatchOp.op: ui.insert_node, ui.update_node, ui.move_node, ui.replace_node, ui.remove_node, schema.add_entity, schema.add_field, schema.deprecate_field, state.upsert, state.remove, query.upsert, query.remove, action.upsert, action.remove, meta.update, theme.update."
                .to_string();
        }
    }
    format!("Fix JSON schema to match ShapeOutput: {err_msg}")
}

struct DiffAndSummary {
    summary: String,
    ir_diff: Option<holm_ir::IrDiff>,
    change_items: Vec<ChangeSummaryItem>,
    patch_json: Option<String>,
    accumulated_patch_ops: Vec<PatchOp>,
}

fn build_diff_and_summary(
    session: &ShaperSession,
    candidate_ir: &IslandIr,
    bundle_opt: Option<PatchBundle>,
) -> Result<DiffAndSummary, BridgeError> {
    let mut accumulated_patch_ops = session
        .pending_commit
        .as_ref()
        .map(|p| p.accumulated_patch_ops.clone())
        .unwrap_or_default();
    if let Some(bundle) = &bundle_opt {
        accumulated_patch_ops.extend(bundle.ops.clone());
    }

    let cur_summary = bundle_opt
        .as_ref()
        .map(|b| b.summary.trim().to_string())
        .filter(|s| !s.is_empty());

    match session.original_base_ir.as_ref() {
        Some(orig) => {
            let diff = diff_ir(orig, candidate_ir);
            let summary = match (&session.pending_commit, cur_summary) {
                (Some(prev), Some(cur)) => format!("{}；{}", prev.summary, cur),
                (Some(prev), None) => prev.summary.clone(),
                (None, Some(cur)) => cur,
                (None, None) => format!("更新岛屿「{}」", candidate_ir.meta.name),
            };
            let audit_bundle = PatchBundle {
                summary: summary.clone(),
                ops: accumulated_patch_ops.clone(),
            };
            let patch_json = Some(serde_json::to_string(&audit_bundle)?);
            let items = diff.summary_items.clone();
            Ok(DiffAndSummary {
                summary,
                ir_diff: Some(diff),
                change_items: items,
                patch_json,
                accumulated_patch_ops,
            })
        }
        None => {
            let summary = match (&session.pending_commit, cur_summary.as_deref()) {
                (Some(prev), Some(cur)) => format!("{}；{}", prev.summary, cur),
                (Some(prev), None) => prev.summary.clone(),
                (None, _) => format!("新建岛屿「{}」", candidate_ir.meta.name),
            };
            let mut items = build_create_summary_items(candidate_ir);
            if let Some(cur) = cur_summary {
                items.push(ChangeSummaryItem {
                    scope: ChangeScope::View,
                    target_id: candidate_ir.meta.island_id.clone(),
                    kind: NodeDiffKind::Modified,
                    description: format!("微调：{cur}"),
                });
            }
            Ok(DiffAndSummary {
                summary,
                ir_diff: None,
                change_items: items,
                patch_json: None,
                accumulated_patch_ops,
            })
        }
    }
}

fn build_create_summary_items(ir: &IslandIr) -> Vec<ChangeSummaryItem> {
    let mut items = vec![ChangeSummaryItem {
        scope: ChangeScope::Meta,
        target_id: ir.meta.island_id.clone(),
        kind: NodeDiffKind::Added,
        description: format!("创建新岛屿「{}」", ir.meta.name),
    }];
    for entity_id in ir.schema.entities.keys() {
        items.push(ChangeSummaryItem {
            scope: ChangeScope::Schema,
            target_id: entity_id.clone(),
            kind: NodeDiffKind::Added,
            description: format!("新增数据实体「{entity_id}」"),
        });
    }
    for view_id in ir.views.keys() {
        items.push(ChangeSummaryItem {
            scope: ChangeScope::View,
            target_id: view_id.clone(),
            kind: NodeDiffKind::Added,
            description: format!("新增页面视图「{view_id}」"),
        });
    }
    items
}

fn is_ab_cycle(recent: &[u64]) -> bool {
    let n = recent.len();
    n >= 4
        && recent[n - 4] == recent[n - 2]
        && recent[n - 3] == recent[n - 1]
        && recent[n - 4] != recent[n - 3]
}

fn build_self_heal_prompt(
    initial_user_prompt: &str,
    previous_raw_output: &str,
    diagnostics: &[DiagnosticError],
    working_base_ir: Option<&IslandIr>,
    heal_round: u8,
    max_heals: u8,
    level: HealLevel,
) -> String {
    // Deterministic ordering: Gate order, then path, then code. Cap the count to keep prompt size
    // bounded across the 6-round loop.
    let mut ordered: Vec<&DiagnosticError> = diagnostics.iter().collect();
    ordered.sort_by(|a, b| {
        a.gate
            .cmp(&b.gate)
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.code.cmp(&b.code))
    });
    let capped: Vec<&DiagnosticError> = ordered.into_iter().take(MAX_HEAL_DIAGNOSTICS).collect();
    let diag_json = serde_json::to_string_pretty(&capped).unwrap_or_else(|_| "[]".to_string());
    let clipped_prev = clip_utf8_bytes(
        &crate::normalize::redact_snippet_tokens(previous_raw_output),
        MAX_HEAL_PREV_OUTPUT_BYTES,
    );

    let syntax_context_block = capped
        .iter()
        .find(|d| d.code == "llm_output_parse_error" && d.actual == "invalid_json_syntax")
        .and_then(|d| {
            crate::normalize::extract_syntax_error_context(previous_raw_output, &d.hint)
        })
        .map(|(line, col, snippet)| {
            format!(
                "\n\n### JSON 语法错误位置 (Context (line {line}, col {col}))\n```text\n{snippet}\n```"
            )
        })
        .unwrap_or_default();

    let is_create_mode = working_base_ir.is_none();
    let kind_contract = if is_create_mode {
        "注意：当前为新建小岛（L3），只允许输出 `kind: \"create_island\"` 的完整合法 JSON，严禁输出 `kind: \"patch\"`。"
    } else {
        "请严格根据以下结构化诊断信息修复所有错误并重新输出完整合法的 `ShapeOutput` JSON（切勿包含多余解释）。"
    };
    let escalation = match level {
        HealLevel::L1 => String::new(),
        HealLevel::L2 => {
            let examples = canonical_examples_for_diagnostics(&capped, working_base_ir);
            if examples.is_empty() {
                String::new()
            } else {
                format!("\n\n### 规范最小示例（Rust 静态校验表，仅示范合法形态）\n{examples}")
            }
        }
        HealLevel::L3 => {
            let examples = canonical_examples_for_diagnostics(&capped, working_base_ir);
            let extra_examples = if examples.is_empty() {
                String::new()
            } else {
                format!("\n\n### 规范最小示例\n{examples}")
            };
            let mode_rule = if is_create_mode {
                "只允许修改下列诊断 `path` 指向的字段，其余部分尽量与上一轮保持一致，并始终保持 `kind: \"create_island\"`。"
            } else {
                "只允许修改下列诊断 `path` 指向的字段，其余内容必须与上一轮输出逐字保持一致，不要重写整棵 IR。"
            };
            format!(
                "\n\n### 最小改动模式（L3）\n{mode_rule}\n{}{extra_examples}",
                capped
                    .iter()
                    .map(|d| format!("- `{}`: {}", d.path, d.hint))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        }
    };

    format!(
        "【自动修复校验问题 ({heal_round}/{max_heals}) · {level_tag}】\n你上一次生成的输出未通过 Holm 确定性校验闸门。{kind_contract}\n\n### 校验诊断（已脱敏，不含任何用户记录值；最多 {MAX_HEAL_DIAGNOSTICS} 条）\n```json\n{diag_json}\n```{syntax_context_block}{escalation}\n\n### 上一次输出（受控截断 ≤ {MAX_HEAL_PREV_OUTPUT_BYTES} 字节）\n```json\n{clipped_prev}\n```\n\n### 原始上下文与需求\n{initial_user_prompt}",
        level_tag = level.tag(),
    )
}

/// Clips a string to at most `max_bytes` UTF-8 bytes on a char boundary.
fn clip_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…[truncated]", &s[..end])
}

/// Static canonical minimal examples for the distinct diagnostic codes present in a round.
/// The table lives in Rust (never in the System Prompt) and only shows structural shape.
fn canonical_examples_for_diagnostics(
    diagnostics: &[&DiagnosticError],
    working_base_ir: Option<&IslandIr>,
) -> String {
    let mut codes: BTreeSet<&str> = BTreeSet::new();
    let mut arity_expected: BTreeSet<&str> = BTreeSet::new();
    for d in diagnostics {
        codes.insert(d.code.as_str());
        if d.code == "expr_invalid_arity" && !d.expected.is_empty() {
            arity_expected.insert(d.expected.as_str());
        }
    }
    let mut blocks = Vec::new();
    for code in codes {
        if let Some(example) = canonical_example_for_code(code) {
            let mut details = example.to_string();
            if code == "expr_invalid_arity" && !arity_expected.is_empty() {
                let expected_list = arity_expected
                    .iter()
                    .copied()
                    .collect::<Vec<_>>()
                    .join("; ");
                details = format!("{example} | 本轮要求: {expected_list}");
            }
            if code == "unknown_field_input_id" {
                if let Some(ir) = working_base_ir {
                    let ids = collect_field_input_ids(ir, 6);
                    if !ids.is_empty() {
                        details = format!("{example} | 候选 field_input.id: {}", ids.join(", "));
                    }
                }
            }
            if code == "unknown_field_ref" {
                if let Some(ir) = working_base_ir {
                    let schema_hint = collect_schema_field_summary(ir);
                    if !schema_hint.is_empty() {
                        details = format!("{example} | 可用字段: {schema_hint}");
                    }
                }
            }
            blocks.push(format!("- `{code}`:\n  ```json\n{details}\n  ```"));
        }
    }
    blocks.join("\n")
}

fn collect_field_input_ids(ir: &IslandIr, limit: usize) -> Vec<String> {
    let mut ids = BTreeSet::new();
    fn visit(node: &ViewNode, out: &mut BTreeSet<String>) {
        if matches!(node.kind, holm_ir::ViewNodeKind::FieldInput { .. }) {
            out.insert(node.id.clone());
        }
        for (_, child) in node.all_child_nodes() {
            visit(child, out);
        }
    }
    for root in ir.views.values() {
        visit(root, &mut ids);
    }
    ids.into_iter().take(limit).collect()
}

fn collect_schema_field_summary(ir: &IslandIr) -> String {
    let mut parts = Vec::new();
    for (eid, spec) in ir.schema.entities.iter().take(4) {
        let mut fields: Vec<&str> = spec.fields.keys().map(String::as_str).collect();
        fields.push("_id");
        parts.push(format!("{eid}[{}]", fields.join(",")));
    }
    parts.join(" ")
}

fn canonical_example_for_code(code: &str) -> Option<&'static str> {
    match code {
        "llm_output_parse_error" => Some(
            "输出裸合法 JSON（双引号、无尾逗号、无注释），顶层含 kind:\"create_island\"（含 ir_version:\"0.5\", meta, schema, state, queries, views:{home:...}, actions）或 kind:\"patch\"（含 summary, ops:[...]）",
        ),
        "unknown_field_input_id" => Some(
            "validate.field_id 必须引用表单内 field_input 节点的 id（而非 schema 字段名），如 {\"op\":\"validate\",\"condition\":\"form.amount > 0\",\"field_id\":\"input_amount\",\"message\":\"金额须大于 0\"}",
        ),
        "expr_invalid_path" => Some(
            "合法根命名空间仅限: item.<field>（列表行，主键固定 item._id，严禁 item.record_id）、queries.<q>.<col>（聚合）、state.<k>、form.<field>、params.<k>",
        ),
        "expr_lex_error" => Some(
            "检查未闭合引号、反引号、中文全角标点或误用 `=` 替代 `==`；合法运算符为 == != < <= > >= && || 及三元 cond ? a : b（无 if()/and/or 关键字）",
        ),
        "expr_invalid_arity" => Some(
            "严格按 holm-expr 真实签名传参（无 if()/format_date()）: count() | sum(x) | avg(x) | min(x)/min(a,b) | max(x)/max(a,b) | round(x, digits?) | coalesce(a, b, ...) | concat(a, b, ...) | clamp(x, lo, hi) | in_month(ts, ym) | format_month(ts)",
        ),
        "unknown_field_ref" => Some(
            "只引用对应实体 schema.entities.<e>.fields 中真实声明的字段名或查询 aggregate/compute 输出列名（列表行主键为 _id）",
        ),
        "shadow_arena_node_error" => Some(
            "影子库演练渲染出错：检查 edit form 的 record_id 绑定、模板 {{...}} 引用键是否存在、chart 的 x/y 列名与数值类型是否匹配查询输出",
        ),
        "unknown_state_key" => Some("\"state\": { \"kind_filter\": { \"field_type\": \"text\", \"default\": \"all\" } }"),
        "invalid_segmented_state_type" => Some("state 绑定字段的 field_type 必须是 text 或 enum"),
        "segmented_default_not_in_options" => Some(
            "state.default 必须等于某个 options[*].value，例如 default:\"all\" 且 options 含 {\"value\":\"all\",\"label\":\"全部\"}",
        ),
        "invalid_segmented_options_count" => Some(
            "options 长度必须在 2..=6，例如 [{\"value\":\"all\",\"label\":\"全部\"},{\"value\":\"expense\",\"label\":\"支出\"}]",
        ),
        "duplicate_segmented_option_value" => Some("每个 option 的 value 必须在控件内唯一"),
        "invalid_progress_target" => Some("target 必须是大于 0 的数值或可解析为正数的表达式，如 \"2000\" 或 \"queries.goal.target_ml\""),
        "unknown_entity" => Some("queries.<id>.entity / form.entity 必须先在 schema.entities 中声明"),
        "unknown_query" => Some("引用的 queries.<id> 必须在 queries 中声明"),
        "unknown_icon" => Some("icon 必须取自 SHAPER_SYSTEM_PROMPT 的 SF Symbols 白名单，如 \"plus.circle.fill\""),
        "unknown_field" => Some("data / params 引用的字段必须存在于对应 schema entity"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_examples_cover_all_v020_top_failure_codes() {
        for code in [
            "llm_output_parse_error",
            "unknown_field_input_id",
            "expr_invalid_path",
            "expr_lex_error",
            "expr_invalid_arity",
            "unknown_field_ref",
            "shadow_arena_node_error",
        ] {
            assert!(
                canonical_example_for_code(code).is_some(),
                "missing canonical example for {code}"
            );
        }
    }

    #[test]
    fn canonical_examples_for_diagnostics_injects_arity_expected() {
        let diag = DiagnosticError::sanitized(
            2,
            "views.home.card",
            "expr_invalid_arity",
            "coalesce expects 2 args",
            "1 args",
            "Pass the exact number of arguments",
        );
        let rendered = canonical_examples_for_diagnostics(&[&diag], None);
        assert!(rendered.contains("coalesce expects 2 args"));
        assert!(rendered.contains("coalesce(a, b, ...)"));
        assert!(rendered.contains("count()"));
    }

    #[test]
    fn ab_cycle_detection_requires_alternating_four_rounds() {
        assert!(!is_ab_cycle(&[1, 2, 1]));
        assert!(!is_ab_cycle(&[1, 1, 1, 1]));
        assert!(is_ab_cycle(&[1, 2, 1, 2]));
        assert!(is_ab_cycle(&[9, 1, 2, 1, 2]));
    }
}
