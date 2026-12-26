//! Flat UniFFI 0.29 bindings for Holm v0.5.0 WS-D:
//! - 0-second deterministic layout tweaks (with Gate 1–4 + Shadow Dry-Run & 5.0s undo duration)
//! - Island Evolution Story (`build_evolution_frames` + `fork_island_from_revision`)
//! - Local community theme pack export & island application (WCAG AA >= 4.5:1, zero oplog on pack CRUD)

use holm_expr::EvalClock;
use holm_ir::{
    parse_and_validate_theme_pack, ChartType, DesktopColumn, DesktopLayout, IslandIr, ThemeSpec,
};
use holm_runtime::evolution::{
    build_evolution_frames as runtime_build_evolution_frames,
    fork_island_from_revision as runtime_fork_island_from_revision, prepare_layout_tweak,
    EvolutionError, LayoutTweakOp, LAYOUT_UNDO_DURATION_MS,
};
use holm_storage::HolmStorage;
use holm_validator::validate_candidate;

use crate::{
    current_unix_ms, format_diagnostics, FfiEvolutionFrame, FfiRevisionInfo, HolmEngine,
    HolmFfiError,
};

/// Flat desktop layout choice exposed across UniFFI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDesktopLayoutMode {
    SingleColumn,
    TwoColumn,
    Split,
}

impl From<FfiDesktopLayoutMode> for DesktopLayout {
    fn from(v: FfiDesktopLayoutMode) -> Self {
        match v {
            FfiDesktopLayoutMode::SingleColumn => Self::SingleColumn,
            FfiDesktopLayoutMode::TwoColumn => Self::TwoColumn,
            FfiDesktopLayoutMode::Split => Self::Split,
        }
    }
}

/// Flat desktop column placement choice exposed across UniFFI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDesktopColumnChoice {
    Left,
    Right,
    Full,
}

impl From<FfiDesktopColumnChoice> for DesktopColumn {
    fn from(v: FfiDesktopColumnChoice) -> Self {
        match v {
            FfiDesktopColumnChoice::Left => Self::Left,
            FfiDesktopColumnChoice::Right => Self::Right,
            FfiDesktopColumnChoice::Full => Self::Full,
        }
    }
}

/// Flat chart type choice exposed across UniFFI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiChartTypeChoice {
    Bar,
    HorizontalBar,
    Line,
    Area,
    Pie,
}

impl From<FfiChartTypeChoice> for ChartType {
    fn from(v: FfiChartTypeChoice) -> Self {
        match v {
            FfiChartTypeChoice::Bar => Self::Bar,
            FfiChartTypeChoice::HorizontalBar => Self::HorizontalBar,
            FfiChartTypeChoice::Line => Self::Line,
            FfiChartTypeChoice::Area => Self::Area,
            FfiChartTypeChoice::Pie => Self::Pie,
        }
    }
}

/// Flat deterministic 0-second layout tweak operation exposed across UniFFI.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiLayoutTweakKind {
    MoveNodeUp {
        node_id: String,
    },
    MoveNodeDown {
        node_id: String,
    },
    SetPageLayout {
        layout: FfiDesktopLayoutMode,
    },
    SetNodeColumn {
        node_id: String,
        column: FfiDesktopColumnChoice,
    },
    RenameNode {
        node_id: String,
        new_title: String,
    },
    RemoveNode {
        node_id: String,
    },
    SetGridColumns {
        node_id: String,
        columns: u8,
    },
    SetChartType {
        node_id: String,
        chart_type: FfiChartTypeChoice,
    },
    /// Clear the explicit layout marker and return an archetype page to its
    /// authored/default composition. Unit variant: the request carries the view.
    ResetPageLayout,
}

/// Request payload for `HolmEngine::apply_layout_tweak`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLayoutTweakRequest {
    pub island_id: String,
    pub view_id: String,
    pub tweak: FfiLayoutTweakKind,
    pub now_ms: i64,
    pub tz_offset_secs: i32,
}

/// Outcome returned after a deterministic 0-second layout tweak commits a new revision.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLayoutTweakResult {
    pub revision: FfiRevisionInfo,
    pub previous_rev_id: String,
    pub summary_zh: String,
    pub summary_en: String,
    pub undo_duration_ms: u64,
}

/// Request payload for `HolmEngine::fork_island_from_revision`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiForkIslandRequest {
    pub source_island_id: String,
    pub target_rev_id: String,
    pub new_island_name: Option<String>,
    pub copy_records: bool,
    pub now_ms: i64,
}

/// Outcome returned after forking a historical revision into an independent new island.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiForkIslandResult {
    pub new_island_id: String,
    pub new_island_name: String,
    pub revision: FfiRevisionInfo,
    pub copied_record_count: u64,
}

impl From<EvolutionError> for HolmFfiError {
    fn from(err: EvolutionError) -> Self {
        match err {
            EvolutionError::IslandNotFound { .. }
            | EvolutionError::RevisionNotFound { .. }
            | EvolutionError::ViewNotFound { .. }
            | EvolutionError::NodeNotFound { .. } => Self::NotFound {
                message: err.to_string(),
            },
            EvolutionError::GuardRejected { .. } | EvolutionError::PatchFailed { .. } => {
                Self::ValidationFailed {
                    message: err.to_string(),
                }
            }
            EvolutionError::InvalidInput { .. } => Self::InvalidInput {
                message: err.to_string(),
            },
            EvolutionError::Serialization { .. } | EvolutionError::Runtime { .. } => {
                Self::Runtime {
                    message: err.to_string(),
                }
            }
        }
    }
}

/// Computes chronological, human-readable evolution frames using `holm-ir::diff`.
///
/// Stage 2 Integrator can also delegate `HolmEngine::list_evolution_frames` in `lib.rs`
/// directly to this helper.
pub fn compute_evolution_frames_for_island(
    storage: &HolmStorage,
    island_id: &str,
) -> Result<Vec<FfiEvolutionFrame>, HolmFfiError> {
    let frames = runtime_build_evolution_frames(storage, island_id)?;
    Ok(frames
        .into_iter()
        .map(|f| FfiEvolutionFrame {
            rev_id: f.rev_id,
            parent_rev_id: f.parent_rev_id,
            schema_rev: f.schema_rev,
            created_at: f.created_at,
            summary: f.summary,
            change_lines: f.change_lines,
            is_head: f.is_head,
        })
        .collect())
}

#[uniffi::export]
impl HolmEngine {
    /// Applies a 0-second deterministic layout tweak (zero LLM calls), verifies Gate 1–4 +
    /// Shadow Dry-Run, and commits a new formal `RevisionRow` with a 5.0s undo duration contract.
    pub fn apply_layout_tweak(
        &self,
        req: FfiLayoutTweakRequest,
    ) -> Result<FfiLayoutTweakResult, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&req.island_id)?;
        let previous_rev_id = head.rev_id.clone();
        let base_ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;

        let op = match req.tweak {
            FfiLayoutTweakKind::MoveNodeUp { node_id } => LayoutTweakOp::MoveNodeUp {
                view_id: req.view_id,
                node_id,
            },
            FfiLayoutTweakKind::MoveNodeDown { node_id } => LayoutTweakOp::MoveNodeDown {
                view_id: req.view_id,
                node_id,
            },
            FfiLayoutTweakKind::SetPageLayout { layout } => LayoutTweakOp::SetPageLayout {
                view_id: req.view_id,
                layout: layout.into(),
            },
            FfiLayoutTweakKind::SetNodeColumn { node_id, column } => LayoutTweakOp::SetNodeColumn {
                view_id: req.view_id,
                node_id,
                column: column.into(),
            },
            FfiLayoutTweakKind::RenameNode { node_id, new_title } => LayoutTweakOp::RenameNode {
                view_id: req.view_id,
                node_id,
                new_title,
            },
            FfiLayoutTweakKind::RemoveNode { node_id } => LayoutTweakOp::RemoveNode {
                view_id: req.view_id,
                node_id,
            },
            FfiLayoutTweakKind::SetGridColumns { node_id, columns } => {
                LayoutTweakOp::SetGridColumns {
                    view_id: req.view_id,
                    node_id,
                    columns,
                }
            }
            FfiLayoutTweakKind::SetChartType {
                node_id,
                chart_type,
            } => LayoutTweakOp::SetChartType {
                view_id: req.view_id,
                node_id,
                chart_type: chart_type.into(),
            },
            FfiLayoutTweakKind::ResetPageLayout => LayoutTweakOp::ResetPageLayout {
                view_id: req.view_id,
            },
        };

        let ts = if req.now_ms > 0 {
            req.now_ms
        } else {
            current_unix_ms()
        };
        let clock = EvalClock::new(ts, req.tz_offset_secs);
        let prepared =
            prepare_layout_tweak(&base_ir, &op, Some((&storage, &req.island_id, clock)))?;

        // Run Gate 1–4 + Shadow Dry-Run before committing the revision.
        let report = validate_candidate(
            Some(&base_ir),
            &prepared.candidate_ir,
            Some(&storage),
            ts,
            req.tz_offset_secs,
        );
        if !report.is_valid() {
            let missing_param_hit = report
                .errors
                .iter()
                .any(|d| d.code == "missing_route_param");
            if missing_param_hit {
                return Err(HolmFfiError::ValidationFailed {
                    message: "该区块是详情页唯一入口，请保留或先调整跳转".to_string(),
                });
            }
            return Err(HolmFfiError::ValidationFailed {
                message: format_diagnostics(&report.errors),
            });
        }

        let next_ir_json =
            serde_json::to_string(&prepared.candidate_ir).map_err(|e| HolmFfiError::Runtime {
                message: format!("failed to serialize candidate IR: {e}"),
            })?;
        let patch_json =
            serde_json::to_string(&prepared.patch_bundle).map_err(|e| HolmFfiError::Runtime {
                message: format!("failed to serialize patch bundle: {e}"),
            })?;

        let rev = storage.commit_revision(
            &req.island_id,
            None,
            &next_ir_json,
            Some(&patch_json),
            &prepared.summary_zh,
            false,
            ts,
        )?;

        Ok(FfiLayoutTweakResult {
            revision: rev.into(),
            previous_rev_id,
            summary_zh: prepared.summary_zh,
            summary_en: prepared.summary_en,
            undo_duration_ms: LAYOUT_UNDO_DURATION_MS,
        })
    }

    /// Returns chronological, human-readable evolution story frames for the horizontal timeline slider.
    pub fn build_evolution_frames(
        &self,
        island_id: String,
    ) -> Result<Vec<FfiEvolutionFrame>, HolmFfiError> {
        let storage = self.lock_storage()?;
        compute_evolution_frames_for_island(&storage, &island_id)
    }

    /// Forks a historical revision into an independent new island (defaults to 0 real records;
    /// source island is never modified).
    pub fn fork_island_from_revision(
        &self,
        req: FfiForkIslandRequest,
    ) -> Result<FfiForkIslandResult, HolmFfiError> {
        let storage = self.lock_storage()?;
        let ts = if req.now_ms > 0 {
            req.now_ms
        } else {
            current_unix_ms()
        };

        // Pre-validate source revision IR before forking.
        let source_rev =
            storage
                .get_revision(&req.target_rev_id)?
                .ok_or_else(|| HolmFfiError::NotFound {
                    message: "未找到指定的历史版本".to_string(),
                })?;
        if source_rev.island_id != req.source_island_id {
            return Err(HolmFfiError::NotFound {
                message: "历史版本不属于当前小岛".to_string(),
            });
        }
        let target_ir: IslandIr =
            serde_json::from_str(&source_rev.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid revision IR JSON: {e}"),
            })?;
        let report = validate_candidate(None, &target_ir, None, ts, 0);
        if !report.is_valid() {
            return Err(HolmFfiError::ValidationFailed {
                message: format_diagnostics(&report.errors),
            });
        }

        let outcome = runtime_fork_island_from_revision(
            &storage,
            &req.source_island_id,
            &req.target_rev_id,
            req.new_island_name.as_deref(),
            req.copy_records,
            ts,
        )?;

        Ok(FfiForkIslandResult {
            new_island_id: outcome.new_island_id,
            new_island_name: outcome.new_island_name,
            revision: outcome.head_rev.into(),
            copied_record_count: outcome.copied_record_count,
        })
    }

    /// Exports the raw validated `holm.theme-pack/v1` JSON for a locally saved theme pack.
    pub fn export_theme_pack_json(&self, pack_id: String) -> Result<String, HolmFfiError> {
        let storage = self.lock_storage()?;
        let pack = storage
            .get_theme_pack(&pack_id)?
            .ok_or_else(|| HolmFfiError::NotFound {
                message: format!("未找到主题包「{pack_id}」"),
            })?;
        Ok(pack.pack_json)
    }

    /// Applies a locally stored theme pack's validated 6×2 `pack_palette` to an island's
    /// `ThemeSpec`, running Gate 1–4 validation and committing a new immutable `RevisionRow`.
    pub fn apply_theme_pack_to_island(
        &self,
        island_id: String,
        pack_id: String,
        now_ms: i64,
    ) -> Result<FfiRevisionInfo, HolmFfiError> {
        let storage = self.lock_storage()?;
        let stored = storage
            .get_theme_pack(&pack_id)?
            .ok_or_else(|| HolmFfiError::NotFound {
                message: format!("未找到主题包「{pack_id}」"),
            })?;

        let validated_pack = parse_and_validate_theme_pack(&stored.pack_json).map_err(|errs| {
            HolmFfiError::ValidationFailed {
                message: errs
                    .into_iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("；"),
            }
        })?;

        let head = storage.get_head_revision(&island_id)?;
        let base_ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;
        let mut candidate_ir = base_ir.clone();
        let mut theme = candidate_ir.theme.take().unwrap_or_default();
        theme.pack_palette = Some(validated_pack.palette);
        candidate_ir.theme = Some(theme);

        let ts = if now_ms > 0 {
            now_ms
        } else {
            current_unix_ms()
        };
        let report = validate_candidate(Some(&base_ir), &candidate_ir, Some(&storage), ts, 0);
        if !report.is_valid() {
            return Err(HolmFfiError::ValidationFailed {
                message: format_diagnostics(&report.errors),
            });
        }

        let next_ir_json =
            serde_json::to_string(&candidate_ir).map_err(|e| HolmFfiError::Runtime {
                message: format!("failed to serialize updated IR JSON: {e}"),
            })?;
        let summary = format!("应用主题包「{}」", validated_pack.name);
        let rev =
            storage.commit_revision(&island_id, None, &next_ir_json, None, &summary, false, ts)?;
        Ok(rev.into())
    }

    /// Clears any custom `pack_palette` from an island's `ThemeSpec`, reverting to built-in style colors.
    pub fn clear_island_theme_pack(
        &self,
        island_id: String,
        now_ms: i64,
    ) -> Result<FfiRevisionInfo, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let base_ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON: {e}"),
            })?;
        let mut candidate_ir = base_ir.clone();
        if let Some(ref mut theme) = candidate_ir.theme {
            theme.pack_palette = None;
            if *theme == ThemeSpec::default() {
                candidate_ir.theme = None;
            }
        }
        let next_ir_json =
            serde_json::to_string(&candidate_ir).map_err(|e| HolmFfiError::Runtime {
                message: format!("failed to serialize updated IR JSON: {e}"),
            })?;
        let ts = if now_ms > 0 {
            now_ms
        } else {
            current_unix_ms()
        };
        let rev = storage.commit_revision(
            &island_id,
            None,
            &next_ir_json,
            None,
            "恢复内置主题配色",
            false,
            ts,
        )?;
        Ok(rev.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAFFEINE_SEED: &str = include_str!("../../../seeds/caffeine_tracker.json");

    fn kyoto_matcha_json() -> String {
        serde_json::json!({
            "schema_version": "holm.theme-pack/v1",
            "pack_id": "kyoto_matcha",
            "name": "京都抹茶",
            "name_en": "Kyoto Matcha",
            "author": "Holm Community",
            "palette": {
                "light": {
                    "bg_surface": "#F4F6F0",
                    "bg_card": "#FFFFFF",
                    "text_primary": "#1D261C",
                    "text_secondary": "#4A5947",
                    "accent": "#2E6A43",
                    "accent_fg": "#FFFFFF"
                },
                "dark": {
                    "bg_surface": "#121712",
                    "bg_card": "#1A211A",
                    "text_primary": "#ECF2EA",
                    "text_secondary": "#A7B8A3",
                    "accent": "#76C48D",
                    "accent_fg": "#0F1B12"
                }
            }
        })
        .to_string()
    }

    fn count_oplog(engine: &HolmEngine) -> i64 {
        let storage = engine.lock_storage().expect("lock storage");
        storage
            .list_unsynced_oplog()
            .map(|ops| ops.len() as i64)
            .unwrap_or(0)
    }

    #[test]
    fn tc_v050_27_28_38_ffi_layout_tweak_and_evolution_fork() {
        let engine = HolmEngine::open_in_memory().expect("open engine");
        let island_id = engine
            .install_seed_if_empty(CAFFEINE_SEED.to_string())
            .expect("install seed");

        // Switch page to two-column layout.
        let res = engine
            .apply_layout_tweak(FfiLayoutTweakRequest {
                island_id: island_id.clone(),
                view_id: "home".to_string(),
                tweak: FfiLayoutTweakKind::SetPageLayout {
                    layout: FfiDesktopLayoutMode::TwoColumn,
                },
                now_ms: 1_797_818_500_000,
                tz_offset_secs: 0,
            })
            .expect("switch to two column");
        assert_eq!(res.undo_duration_ms, 5_000);
        assert!(res.summary_zh.contains("双列"));

        // Evolution frames chronological and jargon-free.
        let frames = engine
            .build_evolution_frames(island_id.clone())
            .expect("evolution frames");
        assert!(frames.len() >= 2);
        assert!(frames.last().unwrap().is_head);
        assert!(!frames.first().unwrap().is_head);

        // Fork frame 0 into a fresh island (0 real records by default).
        let forked = engine
            .fork_island_from_revision(FfiForkIslandRequest {
                source_island_id: island_id.clone(),
                target_rev_id: frames[0].rev_id.clone(),
                new_island_name: Some("咖啡因实验岛".to_string()),
                copy_records: false,
                now_ms: 1_797_818_510_000,
            })
            .expect("fork island");
        assert_eq!(forked.copied_record_count, 0);
        assert_eq!(forked.revision.schema_rev, 1);
        assert_ne!(forked.new_island_id, island_id);

        let all_islands = engine.list_islands().expect("list islands");
        assert_eq!(all_islands.len(), 2);
    }

    #[test]
    fn tc_v050_39_40_theme_pack_crud_wcag_and_zero_oplog() {
        let engine = HolmEngine::open_in_memory().expect("open engine");
        let island_id = engine
            .install_seed_if_empty(CAFFEINE_SEED.to_string())
            .expect("install seed");

        let oplog_before = count_oplog(&engine);

        // Valid theme pack import/list/export/delete — zero oplog writes.
        let valid_json = kyoto_matcha_json();
        let validation = engine
            .validate_theme_pack_json(valid_json.clone())
            .expect("validate valid");
        assert!(validation.valid);
        assert_eq!(validation.pack_id.as_deref(), Some("kyoto_matcha"));

        let stored = engine
            .import_theme_pack(valid_json.clone(), 1_797_818_600_000)
            .expect("import kyoto_matcha");
        assert_eq!(stored.pack_id, "kyoto_matcha");
        assert_eq!(engine.list_theme_packs().unwrap().len(), 1);
        assert_eq!(
            engine
                .export_theme_pack_json("kyoto_matcha".to_string())
                .unwrap(),
            valid_json
        );
        assert_eq!(
            count_oplog(&engine),
            oplog_before,
            "theme_packs import must emit 0 oplog"
        );

        // Malicious / low-contrast pack rejected with clear measured ratio / invalid field details.
        let low_contrast = serde_json::json!({
            "schema_version": "holm.theme-pack/v1",
            "pack_id": "low_contrast",
            "name": "低对比",
            "name_en": "Low Contrast",
            "author": "Test",
            "palette": {
                "light": {
                    "bg_surface": "#FFFFFF",
                    "bg_card": "#FFFFFF",
                    "text_primary": "#929292",
                    "text_secondary": "#4A5947",
                    "accent": "#2E6A43",
                    "accent_fg": "#FFFFFF"
                },
                "dark": {
                    "bg_surface": "#121712",
                    "bg_card": "#1A211A",
                    "text_primary": "#ECF2EA",
                    "text_secondary": "#A7B8A3",
                    "accent": "#76C48D",
                    "accent_fg": "#0F1B12"
                }
            }
        })
        .to_string();
        let bad_res = engine
            .validate_theme_pack_json(low_contrast.clone())
            .unwrap();
        assert!(!bad_res.valid);
        assert!(bad_res
            .error_details
            .iter()
            .any(|d| d.contains("3.1") || d.contains("4.5:1")));
        assert!(engine
            .import_theme_pack(low_contrast, 1_797_818_601_000)
            .is_err());

        let css_injection = valid_json.replace("#2E6A43", "url(<external-url>)");
        let inj_res = engine
            .validate_theme_pack_json(css_injection.clone())
            .unwrap();
        assert!(!inj_res.valid);
        assert!(engine
            .import_theme_pack(css_injection, 1_797_818_602_000)
            .is_err());

        let mut unknown_val: serde_json::Value = serde_json::from_str(&valid_json).unwrap();
        unknown_val
            .as_object_mut()
            .unwrap()
            .insert("custom_css".to_string(), serde_json::json!("body{}"));
        let unknown_field = unknown_val.to_string();
        let unk_res = engine
            .validate_theme_pack_json(unknown_field.clone())
            .unwrap();
        assert!(!unk_res.valid);
        assert!(engine
            .import_theme_pack(unknown_field, 1_797_818_603_000)
            .is_err());

        assert_eq!(engine.list_theme_packs().unwrap().len(), 1);
        assert_eq!(count_oplog(&engine), oplog_before);

        // Apply pack to island (commits revision with ThemeSpec.pack_palette) and clear it.
        let applied_rev = engine
            .apply_theme_pack_to_island(
                island_id.clone(),
                "kyoto_matcha".to_string(),
                1_797_818_610_000,
            )
            .expect("apply theme pack");
        assert!(applied_rev.summary.contains("京都抹茶"));

        let cleared_rev = engine
            .clear_island_theme_pack(island_id, 1_797_818_620_000)
            .expect("clear theme pack");
        assert!(cleared_rev.summary.contains("内置"));

        // Delete from local pack library — zero extra oplog writes.
        let oplog_before_delete = count_oplog(&engine);
        assert!(engine
            .delete_theme_pack("kyoto_matcha".to_string())
            .unwrap());
        assert!(engine.list_theme_packs().unwrap().is_empty());
        assert_eq!(count_oplog(&engine), oplog_before_delete);
    }
}
