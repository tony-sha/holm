//! Deterministic 0-second layout tweak engine, island evolution story builder,
//! and revision-forking primitives for Holm v0.5.0 (WS-D).
//!
//! Zero LLM calls, zero network IO, zero raw field names in user-facing summaries.

use std::collections::{BTreeMap, BTreeSet};

use holm_expr::EvalClock;
use holm_ir::{
    apply_patch_bundle, diff_ir, ActionBinding, ActionStep, ChangeScope, ChartType, DesktopColumn,
    DesktopLayout, IslandIr, NodeDiffKind, PatchBundle, PatchErrorCode, PatchOp, PositionAnchor,
    ViewNode, ViewNodeKind,
};
use holm_storage::{HolmStorage, RevisionRow};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::error::RuntimeError;
use crate::query::evaluate_queries;
use crate::value::ir_entity_binding;

/// Maximum Unicode scalar characters permitted when renaming a block title or label.
pub const MAX_BLOCK_TITLE_CHARS: usize = 64;

/// Unified undo toast duration (milliseconds) for deterministic layout tweaks (INV-9).
pub const LAYOUT_UNDO_DURATION_MS: u64 = 5_000;

/// Maximum length of a generated `island_id` slug (Gate 1 identifier rule: `2..=48`).
const MAX_ISLAND_ID_LEN: usize = 48;

/// Structured errors returned by the 0-second layout tweak and evolution engine.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EvolutionError {
    #[error("未找到指定小岛")]
    IslandNotFound { island_id: String },

    #[error("未找到指定历史版本")]
    RevisionNotFound { rev_id: String },

    #[error("未找到指定页面")]
    ViewNotFound { view_id: String },

    #[error("未找到指定内容区块")]
    NodeNotFound { view_id: String, node_id: String },

    #[error("{message}")]
    GuardRejected { code: &'static str, message: String },

    #[error("无效输入：{message}")]
    InvalidInput { message: String },

    #[error("布局补丁执行失败：{message}")]
    PatchFailed { message: String },

    #[error("数据解析失败：{message}")]
    Serialization { message: String },

    #[error("存储操作失败：{source}")]
    Runtime {
        #[from]
        source: RuntimeError,
    },
}

impl EvolutionError {
    /// Returns a stable machine-readable error code suitable for FFI/UI branching.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::IslandNotFound { .. } => "island_not_found",
            Self::RevisionNotFound { .. } => "revision_not_found",
            Self::ViewNotFound { .. } => "view_not_found",
            Self::NodeNotFound { .. } => "node_not_found",
            Self::GuardRejected { code, .. } => code,
            Self::InvalidInput { .. } => "invalid_input",
            Self::PatchFailed { .. } => "patch_failed",
            Self::Serialization { .. } => "serialization_error",
            Self::Runtime { .. } => "runtime_error",
        }
    }
}

/// Deterministic 0-second layout tweak operations (zero LLM calls).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayoutTweakOp {
    /// Move a node one slot earlier inside its parent container.
    MoveNodeUp { view_id: String, node_id: String },
    /// Move a node one slot later inside its parent container.
    MoveNodeDown { view_id: String, node_id: String },
    /// Switch page desktop layout (`single_column`, `two_column`, `split`).
    SetPageLayout {
        view_id: String,
        layout: DesktopLayout,
    },
    /// Assign desktop column placement (`left`, `right`, `full`) on a direct `Page.children` node.
    SetNodeColumn {
        view_id: String,
        node_id: String,
        column: DesktopColumn,
    },
    /// Rename a block/chart title, label, or text content (trimmed, `1..=64` chars).
    RenameNode {
        view_id: String,
        node_id: String,
        new_title: String,
    },
    /// Safely remove a block (enforces non-empty page guard and unique detail-entry guard;
    /// never auto-deletes `actions.*`).
    RemoveNode { view_id: String, node_id: String },
    /// Update grid columns (`2`, `3`, or `4`) on `metric_grid`, `cover_shelf`, or `media_gallery`.
    SetGridColumns {
        view_id: String,
        node_id: String,
        columns: u8,
    },
    /// Switch chart presentation type; blocks `pie` when live chart data contains negative values.
    SetChartType {
        view_id: String,
        node_id: String,
        chart_type: ChartType,
    },
    /// Clear the explicit layout marker so an archetype page returns to its
    /// authored/default composition. The authored archetype nodes are never
    /// removed; only `layout_explicit` is reset to `false`.
    ResetPageLayout { view_id: String },
}

/// Pure result of preparing a deterministic layout tweak before committing to storage.
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedLayoutTweak {
    pub candidate_ir: IslandIr,
    pub patch_bundle: PatchBundle,
    pub summary_zh: String,
    pub summary_en: String,
}

/// Human-readable frame on the island evolution filmstrip timeline ("成长年轮").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvolutionFrame {
    pub rev_id: String,
    pub parent_rev_id: Option<String>,
    pub schema_rev: i64,
    pub created_at: i64,
    pub summary: String,
    pub change_lines: Vec<String>,
    pub is_head: bool,
}

/// Result of forking a historical revision into an independent new island.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkIslandOutcome {
    pub new_island_id: String,
    pub new_island_name: String,
    pub head_rev: RevisionRow,
    pub copied_record_count: u64,
}

/// Applies a deterministic [`LayoutTweakOp`] to a cloned [`IslandIr`] without touching storage.
///
/// When `storage` is provided, switching a chart to `pie` evaluates the live query data and
/// rejects negative values with a clear Chinese message.
pub fn prepare_layout_tweak(
    ir: &IslandIr,
    op: &LayoutTweakOp,
    storage: Option<(&HolmStorage, &str, EvalClock)>,
) -> Result<PreparedLayoutTweak, EvolutionError> {
    let (patch_ops, summary_zh, summary_en) = match op {
        LayoutTweakOp::MoveNodeUp { view_id, node_id } => {
            plan_move_node(ir, view_id, node_id, MoveDirection::Up)?
        }
        LayoutTweakOp::MoveNodeDown { view_id, node_id } => {
            plan_move_node(ir, view_id, node_id, MoveDirection::Down)?
        }
        LayoutTweakOp::SetPageLayout { view_id, layout } => {
            plan_set_page_layout(ir, view_id, *layout)?
        }
        LayoutTweakOp::SetNodeColumn {
            view_id,
            node_id,
            column,
        } => plan_set_node_column(ir, view_id, node_id, *column)?,
        LayoutTweakOp::RenameNode {
            view_id,
            node_id,
            new_title,
        } => plan_rename_node(ir, view_id, node_id, new_title)?,
        LayoutTweakOp::RemoveNode { view_id, node_id } => plan_remove_node(ir, view_id, node_id)?,
        LayoutTweakOp::SetGridColumns {
            view_id,
            node_id,
            columns,
        } => plan_set_grid_columns(ir, view_id, node_id, *columns)?,
        LayoutTweakOp::SetChartType {
            view_id,
            node_id,
            chart_type,
        } => plan_set_chart_type(ir, view_id, node_id, *chart_type, storage)?,
        LayoutTweakOp::ResetPageLayout { view_id } => plan_reset_page_layout(ir, view_id)?,
    };

    let patch_bundle = PatchBundle {
        summary: summary_zh.clone(),
        ops: patch_ops,
    };

    let candidate_ir = apply_patch_bundle(ir, &patch_bundle).map_err(|diags| {
        if let Some(last_child) = diags
            .iter()
            .find(|d| d.code == PatchErrorCode::CannotRemoveLastPageChild)
        {
            return EvolutionError::GuardRejected {
                code: "cannot_remove_last_block",
                message: last_child.message.clone(),
            };
        }
        let joined = diags
            .iter()
            .map(|d| d.message.as_str())
            .collect::<Vec<_>>()
            .join("；");
        EvolutionError::PatchFailed { message: joined }
    })?;

    // Explicitly preserve all existing actions (guardrail: never auto-delete `actions.*`).
    debug_assert_eq!(candidate_ir.actions.len(), ir.actions.len());

    Ok(PreparedLayoutTweak {
        candidate_ir,
        patch_bundle,
        summary_zh,
        summary_en,
    })
}

/// Applies a deterministic layout tweak and commits it as a new immutable [`RevisionRow`].
///
/// Never calls any LLM or network endpoint; preserves `schema_rev` since layout tweaks do not
/// mutate entity schemas.
pub fn commit_layout_tweak(
    storage: &HolmStorage,
    island_id: &str,
    op: &LayoutTweakOp,
    now_ms: i64,
    tz_offset_secs: i32,
) -> Result<(RevisionRow, PreparedLayoutTweak), EvolutionError> {
    let head =
        storage
            .get_head_revision(island_id)
            .map_err(|_| EvolutionError::IslandNotFound {
                island_id: island_id.to_string(),
            })?;
    let ir: IslandIr =
        serde_json::from_str(&head.ir_json).map_err(|e| EvolutionError::Serialization {
            message: format!("无法解析当前版本结构：{e}"),
        })?;

    let clock = EvalClock::new(now_ms, tz_offset_secs);
    let prepared = prepare_layout_tweak(&ir, op, Some((storage, island_id, clock)))?;

    let next_ir_json = serde_json::to_string(&prepared.candidate_ir).map_err(|e| {
        EvolutionError::Serialization {
            message: format!("无法序列化新版本结构：{e}"),
        }
    })?;
    let patch_json = serde_json::to_string(&prepared.patch_bundle).map_err(|e| {
        EvolutionError::Serialization {
            message: format!("无法序列化变更记录：{e}"),
        }
    })?;

    let rev = storage
        .commit_revision(
            island_id,
            None,
            &next_ir_json,
            Some(&patch_json),
            &prepared.summary_zh,
            false,
            now_ms,
        )
        .map_err(|e| EvolutionError::Runtime {
            source: RuntimeError::from(e),
        })?;

    Ok((rev, prepared))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MoveDirection {
    Up,
    Down,
}

fn find_parent_and_index<'a>(
    node: &'a ViewNode,
    target_id: &str,
) -> Option<(&'a ViewNode, holm_ir::ContainerSlot, usize)> {
    for slot in [
        holm_ir::ContainerSlot::Children,
        holm_ir::ContainerSlot::Toolbar,
    ] {
        if let Some(children) = node.slot_vec(slot) {
            if let Some(idx) = children.iter().position(|c| c.id == target_id) {
                return Some((node, slot, idx));
            }
        }
    }
    for (_, child) in node.all_child_nodes() {
        if let Some(found) = find_parent_and_index(child, target_id) {
            return Some(found);
        }
    }
    None
}

fn plan_move_node(
    ir: &IslandIr,
    view_id: &str,
    node_id: &str,
    direction: MoveDirection,
) -> Result<(Vec<PatchOp>, String, String), EvolutionError> {
    let root = ir
        .views
        .get(view_id)
        .ok_or_else(|| EvolutionError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;
    if root.id == node_id {
        return Err(EvolutionError::GuardRejected {
            code: "cannot_move_root",
            message: "无法移动页面根节点".to_string(),
        });
    }
    let Some((parent, slot, idx)) = find_parent_and_index(root, node_id) else {
        return Err(EvolutionError::NodeNotFound {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
        });
    };
    let siblings = parent
        .slot_vec(slot)
        .ok_or_else(|| EvolutionError::GuardRejected {
            code: "invalid_container",
            message: "该区域不支持调整顺序".to_string(),
        })?;

    let (anchor, dir_zh, dir_en) = match direction {
        MoveDirection::Up => {
            if idx == 0 {
                return Err(EvolutionError::GuardRejected {
                    code: "already_first",
                    message: "该区块已经在最前面，无法继续上移".to_string(),
                });
            }
            let prev = &siblings[idx - 1];
            (
                PositionAnchor::Before {
                    sibling_id: prev.id.clone(),
                },
                "上移",
                "Move up",
            )
        }
        MoveDirection::Down => {
            if idx + 1 >= siblings.len() {
                return Err(EvolutionError::GuardRejected {
                    code: "already_last",
                    message: "该区块已经在最后面，无法继续下移".to_string(),
                });
            }
            let next = &siblings[idx + 1];
            (
                PositionAnchor::After {
                    sibling_id: next.id.clone(),
                },
                "下移",
                "Move down",
            )
        }
    };

    let label = human_block_label(&siblings[idx]);
    let op = PatchOp::UiMoveNode {
        view_id: view_id.to_string(),
        node_id: node_id.to_string(),
        target_parent_id: parent.id.clone(),
        slot: Some(slot),
        anchor,
    };
    Ok((
        vec![op],
        format!("{dir_zh}{label}"),
        format!("{dir_en} {label}"),
    ))
}

fn plan_set_page_layout(
    ir: &IslandIr,
    view_id: &str,
    layout: DesktopLayout,
) -> Result<(Vec<PatchOp>, String, String), EvolutionError> {
    let root = ir
        .views
        .get(view_id)
        .ok_or_else(|| EvolutionError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;
    let (layout_wire, label_zh, label_en) = match layout {
        DesktopLayout::SingleColumn => ("single_column", "单列", "Single column"),
        DesktopLayout::TwoColumn => ("two_column", "双列", "Two columns"),
        DesktopLayout::Split => ("split", "分栏", "Split"),
    };
    let mut props = Map::new();
    props.insert(
        "desktop_layout".to_string(),
        Value::String(layout_wire.to_string()),
    );
    // Any explicit editor choice is authoritative: persist the marker so the
    // renderer forces the selected branch (notably single_column -> stack)
    // even when the page also carries an archetype default.
    props.insert("layout_explicit".to_string(), Value::Bool(true));
    Ok((
        vec![PatchOp::UiUpdateNode {
            view_id: view_id.to_string(),
            node_id: root.id.clone(),
            props_patch: props,
        }],
        format!("切换为{label_zh}布局"),
        format!("Switched to {label_en} layout"),
    ))
}

/// Restores the authored/default page composition by clearing the explicit
/// layout marker and the concrete persisted layout. The archetype composition
/// nodes are untouched; Apple's truth table
/// (`!layout_explicit && has_archetype -> archetype composition`) renders the
/// original design again, while Android is mode-driven and falls back to its
/// default single-column stack once `desktop_layout` is removed. Clearing both
/// fields keeps the two platforms at the same semantic "Default" entry.
fn plan_reset_page_layout(
    ir: &IslandIr,
    view_id: &str,
) -> Result<(Vec<PatchOp>, String, String), EvolutionError> {
    let root = ir
        .views
        .get(view_id)
        .ok_or_else(|| EvolutionError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;
    let mut props = Map::new();
    props.insert("layout_explicit".to_string(), Value::Bool(false));
    // JSON null deletes the flattened `desktop_layout` key via RFC 7396 merge.
    props.insert("desktop_layout".to_string(), Value::Null);
    Ok((
        vec![PatchOp::UiUpdateNode {
            view_id: view_id.to_string(),
            node_id: root.id.clone(),
            props_patch: props,
        }],
        "恢复默认布局".to_string(),
        "Restored default layout".to_string(),
    ))
}

fn plan_set_node_column(
    ir: &IslandIr,
    view_id: &str,
    node_id: &str,
    column: DesktopColumn,
) -> Result<(Vec<PatchOp>, String, String), EvolutionError> {
    let root = ir
        .views
        .get(view_id)
        .ok_or_else(|| EvolutionError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;
    let ViewNodeKind::Page {
        desktop_layout,
        children,
        ..
    } = &root.kind
    else {
        return Err(EvolutionError::GuardRejected {
            code: "not_a_page",
            message: "仅页面级视图支持分栏设置".to_string(),
        });
    };

    if matches!(desktop_layout, None | Some(DesktopLayout::SingleColumn)) {
        return Err(EvolutionError::GuardRejected {
            code: "single_column_mode",
            message: "当前为单列布局，请先切换为双列后再调整左/右/通栏".to_string(),
        });
    }

    let Some(target) = children.iter().find(|child| child.id == node_id) else {
        return Err(EvolutionError::GuardRejected {
            code: "not_top_level_child",
            message: "仅页面直属区块支持切换左栏、右栏或通栏".to_string(),
        });
    };

    let (col_wire, col_zh, col_en) = match column {
        DesktopColumn::Left => ("left", "左栏", "left column"),
        DesktopColumn::Right => ("right", "右栏", "right column"),
        DesktopColumn::Full => ("full", "通栏", "full width"),
    };
    let mut props = Map::new();
    props.insert("column".to_string(), Value::String(col_wire.to_string()));
    let label = human_block_label(target);
    Ok((
        vec![PatchOp::UiUpdateNode {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
            props_patch: props,
        }],
        format!("将{label}调整至{col_zh}"),
        format!("Moved {label} to {col_en}"),
    ))
}

fn plan_rename_node(
    ir: &IslandIr,
    view_id: &str,
    node_id: &str,
    new_title: &str,
) -> Result<(Vec<PatchOp>, String, String), EvolutionError> {
    let trimmed = new_title.trim();
    if trimmed.is_empty() {
        return Err(EvolutionError::InvalidInput {
            message: "标题不能为空".to_string(),
        });
    }
    if trimmed.chars().count() > MAX_BLOCK_TITLE_CHARS {
        return Err(EvolutionError::InvalidInput {
            message: format!("标题长度不能超过 {MAX_BLOCK_TITLE_CHARS} 个字符"),
        });
    }

    let root = ir
        .views
        .get(view_id)
        .ok_or_else(|| EvolutionError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;
    let node = root
        .find_node(node_id)
        .ok_or_else(|| EvolutionError::NodeNotFound {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
        })?;

    let allowed = node.kind.allowed_patch_fields();
    let target_field = if allowed.contains(&"title") {
        "title"
    } else if allowed.contains(&"label") {
        "label"
    } else if allowed.contains(&"content") {
        "content"
    } else {
        return Err(EvolutionError::GuardRejected {
            code: "rename_unsupported",
            message: format!("{}不支持直接重命名", node.kind.display_name_zh()),
        });
    };

    let mut props = Map::new();
    props.insert(target_field.to_string(), Value::String(trimmed.to_string()));
    Ok((
        vec![PatchOp::UiUpdateNode {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
            props_patch: props,
        }],
        format!("将{}重命名为「{trimmed}」", node.kind.display_name_zh()),
        format!("Renamed {} to \"{trimmed}\"", node.kind.display_name_zh()),
    ))
}

fn plan_remove_node(
    ir: &IslandIr,
    view_id: &str,
    node_id: &str,
) -> Result<(Vec<PatchOp>, String, String), EvolutionError> {
    let root = ir
        .views
        .get(view_id)
        .ok_or_else(|| EvolutionError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;
    if root.id == node_id {
        return Err(EvolutionError::GuardRejected {
            code: "cannot_remove_root",
            message: "无法删除页面根节点".to_string(),
        });
    }
    let Some(target) = root.find_node(node_id) else {
        return Err(EvolutionError::NodeNotFound {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
        });
    };

    // Guard 1: Non-empty page guard.
    if let ViewNodeKind::Page { children, .. } = &root.kind {
        if children.len() == 1 && children[0].id == node_id {
            return Err(EvolutionError::GuardRejected {
                code: "cannot_remove_last_block",
                message: "页面至少需要保留一个内容区块，无法删除最后一个区块".to_string(),
            });
        }
    }

    // Guard 2: Unique detail-entry guard (never auto-deletes `actions.*`).
    // If any surviving non-home view requires a route parameter (like `params.record_id`)
    // and removing this node's subtree eliminates the only UI binding navigating there
    // with that param, reject clearly.
    if let Some((target_view_id, param_name)) = find_orphaned_detail_entry(ir, view_id, target) {
        let _ = (target_view_id, param_name);
        return Err(EvolutionError::GuardRejected {
            code: "missing_route_param",
            message: "该区块是详情页唯一入口，请保留或先调整跳转".to_string(),
        });
    }

    let label = human_block_label(target);
    Ok((
        vec![PatchOp::UiRemoveNode {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
        }],
        format!("移除{label}"),
        format!("Removed {label}"),
    ))
}

fn plan_set_grid_columns(
    ir: &IslandIr,
    view_id: &str,
    node_id: &str,
    columns: u8,
) -> Result<(Vec<PatchOp>, String, String), EvolutionError> {
    if !matches!(columns, 2..=4) {
        return Err(EvolutionError::InvalidInput {
            message: "列数仅支持 2、3 或 4".to_string(),
        });
    }
    let root = ir
        .views
        .get(view_id)
        .ok_or_else(|| EvolutionError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;
    let node = root
        .find_node(node_id)
        .ok_or_else(|| EvolutionError::NodeNotFound {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
        })?;
    // Captured G12 dialect: the model calls `set_columns` with an explicit
    // node_id equal to the current view's page root (`ledger_home_page`). A
    // column count aimed at the page root expresses a page-level desktop-layout
    // change — identical intent to omitting node_id (the bridge parser maps
    // that shape to SetPageLayout). Reuse that planner so the patch binds
    // `desktop_layout` to the real view root instead of being rejected as a
    // non-grid node. Explicit targets that are real grids keep the grid path.
    if node.id == root.id || matches!(node.kind, ViewNodeKind::Page { .. }) {
        let layout = match columns {
            1 => DesktopLayout::SingleColumn,
            3 | 4 => DesktopLayout::Split,
            _ => DesktopLayout::TwoColumn,
        };
        return plan_set_page_layout(ir, view_id, layout);
    }
    if !matches!(
        node.kind,
        ViewNodeKind::MetricGrid { .. }
            | ViewNodeKind::CoverShelf { .. }
            | ViewNodeKind::MediaGallery { .. }
    ) {
        // Agent-facing error: name the legal targets in this view so the model
        // can retarget on its next call instead of guessing.
        let legal_targets = list_grid_column_targets(root);
        let mut message = format!("{}不支持调整列数", node.kind.display_name_zh());
        if !legal_targets.is_empty() {
            message.push_str("；当前视图可调整列数的区块：");
            message.push_str(&legal_targets.join("、"));
        }
        return Err(EvolutionError::GuardRejected {
            code: "columns_unsupported",
            message,
        });
    }
    let mut props = Map::new();
    props.insert("columns".to_string(), Value::from(columns));
    let label = human_block_label(node);
    Ok((
        vec![PatchOp::UiUpdateNode {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
            props_patch: props,
        }],
        format!("将{label}切换为 {columns} 列"),
        format!("Changed {label} to {columns} columns"),
    ))
}

/// Lists every grid-like node in a view that accepts a `columns` update
/// (metric grid / cover shelf / media gallery), rendered as
/// `中文类型（stable_id）` so `columns_unsupported` is actionable.
fn list_grid_column_targets(root: &ViewNode) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(node: &ViewNode, out: &mut Vec<String>) {
        if matches!(
            node.kind,
            ViewNodeKind::MetricGrid { .. }
                | ViewNodeKind::CoverShelf { .. }
                | ViewNodeKind::MediaGallery { .. }
        ) {
            out.push(format!("{}（{}）", human_block_label(node), node.id));
        }
        for (_, child) in node.all_child_nodes() {
            walk(child, out);
        }
    }
    walk(root, &mut out);
    out
}

fn plan_set_chart_type(
    ir: &IslandIr,
    view_id: &str,
    node_id: &str,
    chart_type: ChartType,
    storage: Option<(&HolmStorage, &str, EvalClock)>,
) -> Result<(Vec<PatchOp>, String, String), EvolutionError> {
    let root = ir
        .views
        .get(view_id)
        .ok_or_else(|| EvolutionError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;
    let node = root
        .find_node(node_id)
        .ok_or_else(|| EvolutionError::NodeNotFound {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
        })?;
    let ViewNodeKind::Chart { data, y, .. } = &node.kind else {
        return Err(EvolutionError::GuardRejected {
            code: "not_a_chart",
            message: "仅图表区块支持切换形态".to_string(),
        });
    };

    if chart_type == ChartType::Pie {
        if let Some((st, island_id, clock)) = storage {
            let evaluated =
                evaluate_queries(ir, st, island_id, &BTreeMap::new(), &BTreeMap::new(), clock)?;
            if let Some(rows) = evaluated.rows(data) {
                for row in rows {
                    if let Some(val) = row.get(y) {
                        if let Some(n) = val.as_number_f64() {
                            if n.is_finite() && n < 0.0 {
                                return Err(EvolutionError::GuardRejected {
                                    code: "negative_pie_value",
                                    message: "数据包含负数，暂无法切换为饼图".to_string(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    let (chart_wire, chart_zh, chart_en) = match chart_type {
        ChartType::Bar => ("bar", "柱状图", "bar chart"),
        ChartType::HorizontalBar => ("horizontal_bar", "条形图", "horizontal bar chart"),
        ChartType::Line => ("line", "折线图", "line chart"),
        ChartType::Area => ("area", "面积图", "area chart"),
        ChartType::Pie => ("pie", "饼图", "pie chart"),
    };
    let mut props = Map::new();
    props.insert(
        "chart_type".to_string(),
        Value::String(chart_wire.to_string()),
    );
    let label = human_block_label(node);
    Ok((
        vec![PatchOp::UiUpdateNode {
            view_id: view_id.to_string(),
            node_id: node_id.to_string(),
            props_patch: props,
        }],
        format!("将{label}切换为{chart_zh}"),
        format!("Switched {label} to {chart_en}"),
    ))
}

/// Checks whether removing `target` (and its subtree) in `source_view_id` leaves any other view
/// without an entry point that supplies its required `params.<key>` route parameter.
fn find_orphaned_detail_entry(
    ir: &IslandIr,
    source_view_id: &str,
    target: &ViewNode,
) -> Option<(String, String)> {
    let removed_ids: BTreeSet<String> = target.collect_subtree_ids().into_iter().collect();

    // Collect actions referenced by surviving nodes vs removed nodes.
    let mut surviving_actions: BTreeSet<String> = BTreeSet::new();
    let mut removed_actions: BTreeSet<String> = BTreeSet::new();
    for (vid, root) in &ir.views {
        collect_referenced_actions(
            root,
            if vid == source_view_id {
                Some(&removed_ids)
            } else {
                None
            },
            &mut surviving_actions,
            &mut removed_actions,
        );
    }

    // Only inspect routes that were referenced by the removed subtree.
    let mut removed_routes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for action_id in &removed_actions {
        if let Some(def) = ir.actions.get(action_id) {
            collect_navigate_params(&def.steps, &mut removed_routes);
        }
    }
    if removed_routes.is_empty() {
        return None;
    }

    let mut surviving_routes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for action_id in &surviving_actions {
        if let Some(def) = ir.actions.get(action_id) {
            collect_navigate_params(&def.steps, &mut surviving_routes);
        }
    }

    for (target_view_id, params_from_removed) in removed_routes {
        if target_view_id == "home" {
            continue;
        }
        let Some(detail_root) = ir.views.get(&target_view_id) else {
            continue;
        };
        let used_params = collect_used_params(detail_root);
        let surviving_for_view = surviving_routes.get(&target_view_id);
        for param_key in params_from_removed {
            if !used_params.contains(&param_key) {
                continue;
            }
            let still_supplied = surviving_for_view.is_some_and(|set| set.contains(&param_key));
            if !still_supplied {
                return Some((target_view_id, param_key));
            }
        }
    }

    None
}

fn collect_referenced_actions(
    node: &ViewNode,
    removed_ids: Option<&BTreeSet<String>>,
    surviving: &mut BTreeSet<String>,
    removed: &mut BTreeSet<String>,
) {
    let is_removed = removed_ids.is_some_and(|set| set.contains(&node.id));
    let bucket = if is_removed {
        &mut *removed
    } else {
        &mut *surviving
    };

    let push_binding = |b: &ActionBinding, out: &mut BTreeSet<String>| {
        if !b.action.is_empty() {
            out.insert(b.action.clone());
        }
    };

    match &node.kind {
        ViewNodeKind::List {
            on_delete: Some(b), ..
        }
        | ViewNodeKind::EmptyState {
            action: Some(b), ..
        }
        | ViewNodeKind::HeatmapGrid {
            on_day_tap: Some(b),
            ..
        }
        | ViewNodeKind::LiveTimer {
            on_complete: Some(b),
            ..
        }
        | ViewNodeKind::StampGrid {
            on_stamp: Some(b), ..
        }
        | ViewNodeKind::RandomPicker {
            on_pick: Some(b), ..
        }
        | ViewNodeKind::TactileDial {
            on_change: Some(b), ..
        }
        | ViewNodeKind::VisualPlot {
            on_select: Some(b), ..
        }
        | ViewNodeKind::PebbleJar {
            on_pebble_tap: Some(b),
            ..
        } => {
            push_binding(b, bucket);
        }
        ViewNodeKind::RecordRow { on_tap, .. }
        | ViewNodeKind::Timeline { on_tap, .. }
        | ViewNodeKind::CoverShelf { on_tap, .. }
        | ViewNodeKind::QuadrantBoard { on_tap, .. }
        | ViewNodeKind::MediaGallery { on_tap, .. }
        | ViewNodeKind::Filmstrip { on_tap, .. } => {
            if let Some(b) = on_tap {
                push_binding(b, bucket);
            }
            if let ViewNodeKind::MediaGallery {
                on_add: Some(b), ..
            } = &node.kind
            {
                push_binding(b, bucket);
            }
        }
        ViewNodeKind::ChipItem { action, .. }
        | ViewNodeKind::Button { action, .. }
        | ViewNodeKind::IconButton { action, .. } => {
            push_binding(action, bucket);
        }
        ViewNodeKind::Form { submit_action, .. } => {
            if !submit_action.is_empty() {
                bucket.insert(submit_action.clone());
            }
        }
        ViewNodeKind::KanbanBoard {
            on_move, on_tap, ..
        } => {
            push_binding(on_move, bucket);
            if let Some(b) = on_tap {
                push_binding(b, bucket);
            }
        }
        ViewNodeKind::ImagePinboard {
            on_pin_tap,
            on_pin_add,
            ..
        } => {
            if let Some(b) = on_pin_tap {
                push_binding(b, bucket);
            }
            if let Some(b) = on_pin_add {
                push_binding(b, bucket);
            }
        }
        ViewNodeKind::CreativeCanvas {
            on_save_sketch,
            on_move_item,
            ..
        } => {
            if let Some(b) = on_save_sketch {
                push_binding(b, bucket);
            }
            if let Some(b) = on_move_item {
                push_binding(b, bucket);
            }
        }
        _ => {}
    }

    for (_, child) in node.all_child_nodes() {
        collect_referenced_actions(child, removed_ids, surviving, removed);
    }
}

fn collect_navigate_params(steps: &[ActionStep], out: &mut BTreeMap<String, BTreeSet<String>>) {
    for step in steps {
        match step {
            ActionStep::Navigate {
                view_id, params, ..
            } => {
                let entry = out.entry(view_id.clone()).or_default();
                for key in params.keys() {
                    entry.insert(key.clone());
                }
            }
            ActionStep::Branch {
                then, else_steps, ..
            } => {
                collect_navigate_params(then, out);
                collect_navigate_params(else_steps, out);
            }
            _ => {}
        }
    }
}

fn collect_used_params(node: &ViewNode) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let json = serde_json::to_string(node).unwrap_or_default();
    let needle = "params.";
    let mut rest = json.as_str();
    while let Some(pos) = rest.find(needle) {
        rest = &rest[pos + needle.len()..];
        let key: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !key.is_empty() {
            out.insert(key);
        }
    }
    out
}

/// Returns a human-readable block label without exposing raw node IDs or `snake_case` identifiers.
fn human_block_label(node: &ViewNode) -> String {
    let kind_zh = node.kind.display_name_zh();
    match node.display_label().map(str::trim) {
        Some(lbl) if !lbl.is_empty() && !looks_like_raw_identifier(lbl) => {
            format!("{kind_zh}「{lbl}」")
        }
        _ => kind_zh.to_string(),
    }
}

/// Detects raw technical identifiers (`snake_case`, leading `_`, ULIDs, or `id` suffixes)
/// so user-facing evolution summaries stay strictly jargon-free (INV-5).
#[must_use]
pub fn looks_like_raw_identifier(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lowered = trimmed.to_ascii_lowercase();
    if matches!(
        lowered.as_str(),
        "ir_json" | "payload_json" | "schema_rev" | "board_label" | "_id" | "record_id"
    ) {
        return true;
    }
    if trimmed.contains('_') && trimmed.is_ascii() {
        return true;
    }
    if trimmed.starts_with('_') {
        return true;
    }
    false
}

/// Computes chronological (`created_at ASC`) human-readable evolution frames for an island.
///
/// Every frame compares against the previous revision to produce plain-language Chinese
/// change lines with zero raw field names, node IDs, or technical jargon (INV-5).
pub fn build_evolution_frames(
    storage: &HolmStorage,
    island_id: &str,
) -> Result<Vec<EvolutionFrame>, EvolutionError> {
    let head =
        storage
            .get_head_revision(island_id)
            .map_err(|_| EvolutionError::IslandNotFound {
                island_id: island_id.to_string(),
            })?;
    let mut revisions = storage
        .list_revisions(island_id)
        .map_err(|e| EvolutionError::Runtime {
            source: RuntimeError::from(e),
        })?;
    // Chronological order for the horizontal "成长年轮" timeline slider.
    revisions.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.rev_id.cmp(&b.rev_id))
    });

    let mut frames = Vec::with_capacity(revisions.len());
    let mut prev_ir: Option<IslandIr> = None;

    for (idx, rev) in revisions.iter().enumerate() {
        let curr_ir: Option<IslandIr> = serde_json::from_str(&rev.ir_json).ok();
        let change_lines = match (idx, prev_ir.as_ref(), curr_ir.as_ref()) {
            (0, _, Some(curr)) => build_initial_frame_lines(curr),
            (_, Some(before), Some(after)) => build_human_diff_lines(before, after),
            _ => vec!["更新小岛配置".to_string()],
        };
        let sanitized_summary = sanitize_evolution_summary(&rev.summary, &change_lines, idx == 0);
        frames.push(EvolutionFrame {
            rev_id: rev.rev_id.clone(),
            parent_rev_id: rev.parent_rev_id.clone(),
            schema_rev: rev.schema_rev,
            created_at: rev.created_at,
            summary: sanitized_summary,
            change_lines,
            is_head: rev.rev_id == head.rev_id,
        });
        prev_ir = curr_ir;
    }

    Ok(frames)
}

fn build_initial_frame_lines(ir: &IslandIr) -> Vec<String> {
    let mut lines = Vec::new();
    let entity_count = ir.schema.entities.len();
    let view_count = ir.views.len();
    let widget_count = count_display_blocks(ir);
    lines.push(format!("创建「{}」", ir.meta.name.trim()));
    if entity_count > 0 || widget_count > 0 {
        lines.push(format!(
            "包含 {entity_count} 类记录、{view_count} 个页面与 {widget_count} 个内容区块"
        ));
    }
    if let Some(theme) = &ir.theme {
        if theme.pack_palette.is_some() {
            lines.push("应用自定义主题包配色".to_string());
        } else if theme.style != holm_ir::ThemeStyle::Native {
            lines.push(format!(
                "使用「{}」视觉风格",
                theme_style_label_zh(theme.style)
            ));
        }
    }
    lines
}

fn count_display_blocks(ir: &IslandIr) -> usize {
    ir.views
        .values()
        .map(|root| match &root.kind {
            ViewNodeKind::Page { children, .. } => children.len(),
            _ => 1,
        })
        .sum()
}

fn build_human_diff_lines(before: &IslandIr, after: &IslandIr) -> Vec<String> {
    let mut lines = Vec::new();

    // Theme changes.
    if before.theme != after.theme {
        let before_style = before.theme.as_ref().map(|t| t.style);
        let after_style = after.theme.as_ref().map(|t| t.style);
        let before_pack = before.theme.as_ref().and_then(|t| t.pack_palette.as_ref());
        let after_pack = after.theme.as_ref().and_then(|t| t.pack_palette.as_ref());
        if before_pack != after_pack {
            if after_pack.is_some() {
                lines.push("应用自定义主题包配色".to_string());
            } else {
                lines.push("恢复内置主题配色".to_string());
            }
        } else if before_style != after_style {
            let style = after_style.unwrap_or_default();
            lines.push(format!("切换视觉风格为「{}」", theme_style_label_zh(style)));
        } else {
            lines.push("微调主题细节样式".to_string());
        }
    }

    // Island display name change.
    if before.meta.name != after.meta.name {
        lines.push(format!("更新小岛名称为「{}」", after.meta.name.trim()));
    } else if before.meta.accent != after.meta.accent {
        lines.push("调整主题强调色".to_string());
    }

    let diff = diff_ir(before, after);

    // Aggregate schema/state/query/action counts without exposing raw identifiers.
    let mut schema_added = 0usize;
    let mut schema_modified = 0usize;
    let mut schema_removed = 0usize;
    let mut query_changed = 0usize;
    let mut action_changed = 0usize;
    let mut state_changed = 0usize;

    let before_node_labels = index_node_kind_labels(before);
    let after_node_labels = index_node_kind_labels(after);

    for item in &diff.summary_items {
        match item.scope {
            ChangeScope::Schema => match item.kind {
                NodeDiffKind::Added => schema_added += 1,
                NodeDiffKind::Modified | NodeDiffKind::Moved => schema_modified += 1,
                NodeDiffKind::Removed => schema_removed += 1,
            },
            ChangeScope::Query => query_changed += 1,
            ChangeScope::Action => action_changed += 1,
            ChangeScope::State => state_changed += 1,
            ChangeScope::Meta => {}
            ChangeScope::Theme => {
                let line = item.description.clone();
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
            ChangeScope::View => {
                let label = after_node_labels
                    .get(&item.target_id)
                    .or_else(|| before_node_labels.get(&item.target_id))
                    .cloned()
                    .unwrap_or_else(|| "内容区块".to_string());
                let verb = match item.kind {
                    NodeDiffKind::Added => "新增",
                    NodeDiffKind::Modified => "调整",
                    NodeDiffKind::Moved => "移动",
                    NodeDiffKind::Removed => "移除",
                };
                let line = format!("{verb}{label}");
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
        }
    }

    if schema_added > 0 {
        lines.push(format!("新增 {schema_added} 项记录属性"));
    }
    if schema_modified > 0 {
        lines.push(format!("调整 {schema_modified} 项记录属性"));
    }
    if schema_removed > 0 {
        lines.push(format!("移除 {schema_removed} 项记录属性"));
    }
    if query_changed > 0 {
        lines.push(format!("更新 {query_changed} 项数据汇总规则"));
    }
    if action_changed > 0 {
        lines.push(format!("更新 {action_changed} 项交互流程"));
    }
    if state_changed > 0 {
        lines.push(format!("调整 {state_changed} 项视图状态"));
    }

    // Desktop layout changes on home/pages.
    for (view_id, after_root) in &after.views {
        if let (
            Some(before_root),
            ViewNodeKind::Page {
                desktop_layout: after_layout,
                ..
            },
        ) = (before.views.get(view_id), &after_root.kind)
        {
            if let ViewNodeKind::Page {
                desktop_layout: before_layout,
                ..
            } = &before_root.kind
            {
                if before_layout != after_layout {
                    let desc = match after_layout {
                        Some(DesktopLayout::TwoColumn) => "切换为双列布局",
                        Some(DesktopLayout::Split) => "切换为分栏布局",
                        None | Some(DesktopLayout::SingleColumn) => "切换为单列布局",
                    };
                    let s = desc.to_string();
                    if !lines.contains(&s) {
                        lines.push(s);
                    }
                }
            }
        }
    }

    if lines.is_empty() {
        lines.push("保存当前结构快照".to_string());
    }

    // Cap to a scannable digest for the timeline card.
    if lines.len() > 8 {
        let extra = lines.len() - 7;
        lines.truncate(7);
        lines.push(format!("其余 {extra} 项细微调整"));
    }
    lines
}

fn index_node_kind_labels(ir: &IslandIr) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for root in ir.views.values() {
        walk_labels(root, &mut map);
    }
    map
}

fn walk_labels(node: &ViewNode, map: &mut BTreeMap<String, String>) {
    map.insert(node.id.clone(), human_block_label(node));
    for (_, child) in node.all_child_nodes() {
        walk_labels(child, map);
    }
}

fn sanitize_evolution_summary(raw: &str, fallback_lines: &[String], is_initial: bool) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || contains_forbidden_jargon(trimmed) {
        if is_initial {
            return "初始创建".to_string();
        }
        return fallback_lines
            .first()
            .cloned()
            .unwrap_or_else(|| "更新小岛版本".to_string());
    }
    trimmed.to_string()
}

fn contains_forbidden_jargon(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    for forbidden in [
        "ir_json",
        "payload_json",
        "schema_rev",
        "board_label",
        "gate 1",
        "gate 2",
        "gate 3",
        "gate 4",
        "rollback to 01",
    ] {
        if lower.contains(forbidden) {
            return true;
        }
    }
    if lower.contains("_id") {
        return true;
    }
    // Reject obvious snake_case identifiers embedded inside summary strings.
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|tok| {
            tok.len() >= 3 && tok.contains('_') && tok.bytes().any(|b| b.is_ascii_lowercase())
        })
}

const fn theme_style_label_zh(style: holm_ir::ThemeStyle) -> &'static str {
    match style {
        holm_ir::ThemeStyle::Native => "原生极简",
        holm_ir::ThemeStyle::EditorialPaper => "纸墨志",
        holm_ir::ThemeStyle::SwissBrutal => "波普野兽派",
        holm_ir::ThemeStyle::CyberTelemetry => "暗夜遥测",
        holm_ir::ThemeStyle::BentoGlass => "柔光玻璃",
        holm_ir::ThemeStyle::EinkMono => "墨水屏",
        holm_ir::ThemeStyle::WashiJournal => "和纸手账",
        holm_ir::ThemeStyle::RetroArcade => "复古掌机",
        holm_ir::ThemeStyle::FilmStudio => "胶片暗房",
        holm_ir::ThemeStyle::BotanicalZen => "森系茶室",
        holm_ir::ThemeStyle::BlueprintArch => "建筑蓝图",
        holm_ir::ThemeStyle::WarmClay => "温润陶瓷",
    }
}

/// Forks any historical revision of `source_island_id` into a brand-new independent island.
///
/// The original island and its revisions/records are never modified. By default
/// `copy_records == false`, producing a clean island with 0 real records.
pub fn fork_island_from_revision(
    storage: &HolmStorage,
    source_island_id: &str,
    target_rev_id: &str,
    new_island_name: Option<&str>,
    copy_records: bool,
    now_ms: i64,
) -> Result<ForkIslandOutcome, EvolutionError> {
    let source_rev = storage
        .get_revision(target_rev_id)
        .map_err(|e| EvolutionError::Runtime {
            source: RuntimeError::from(e),
        })?
        .ok_or_else(|| EvolutionError::RevisionNotFound {
            rev_id: target_rev_id.to_string(),
        })?;
    if source_rev.island_id != source_island_id {
        return Err(EvolutionError::RevisionNotFound {
            rev_id: target_rev_id.to_string(),
        });
    }

    let mut forked_ir: IslandIr =
        serde_json::from_str(&source_rev.ir_json).map_err(|e| EvolutionError::Serialization {
            message: format!("无法解析历史版本结构：{e}"),
        })?;

    let final_name = new_island_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{} 副本", forked_ir.meta.name.trim()));
    if final_name.chars().count() > MAX_BLOCK_TITLE_CHARS {
        return Err(EvolutionError::InvalidInput {
            message: format!("新小岛名称不能超过 {MAX_BLOCK_TITLE_CHARS} 个字符"),
        });
    }

    let new_island_id = allocate_fork_island_id(storage, &forked_ir.meta.island_id)?;
    forked_ir.meta.island_id = new_island_id.clone();
    forked_ir.meta.name = final_name.clone();

    let forked_ir_json =
        serde_json::to_string(&forked_ir).map_err(|e| EvolutionError::Serialization {
            message: format!("无法序列化新小岛结构：{e}"),
        })?;

    let summary = format!("从历史版本分叉创建「{final_name}」");
    let head_rev = storage
        .create_island(
            &new_island_id,
            &final_name,
            &forked_ir_json,
            &summary,
            now_ms,
        )
        .map_err(|e| EvolutionError::Runtime {
            source: RuntimeError::from(e),
        })?;

    let mut copied_record_count = 0u64;
    if copy_records {
        for entity_name in forked_ir.schema.entities.keys() {
            let binding = ir_entity_binding(&forked_ir, entity_name);
            let existing = storage
                .list_records(source_island_id, entity_name, None)
                .map_err(|e| EvolutionError::Runtime {
                    source: RuntimeError::from(e),
                })?;
            for rec in existing {
                storage
                    .insert_record(
                        &new_island_id,
                        entity_name,
                        head_rev.schema_rev,
                        rec.payload,
                        &binding,
                        now_ms,
                    )
                    .map_err(|e| EvolutionError::Runtime {
                        source: RuntimeError::from(e),
                    })?;
                copied_record_count += 1;
            }
        }
    }

    Ok(ForkIslandOutcome {
        new_island_id,
        new_island_name: final_name,
        head_rev,
        copied_record_count,
    })
}

/// Generates a unique Gate 1-compliant `island_id` (`^[a-z][a-z0-9_]{1,47}$`).
fn allocate_fork_island_id(storage: &HolmStorage, base_id: &str) -> Result<String, EvolutionError> {
    let sanitized_base: String = base_id
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' {
                c
            } else if c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized_base.trim_matches('_');
    let stem = if trimmed.starts_with(|c: char| c.is_ascii_lowercase()) {
        trimmed.to_string()
    } else {
        format!("i_{trimmed}")
    };

    for counter in 1..=9999u32 {
        let suffix = format!("_f{counter}");
        let max_stem = MAX_ISLAND_ID_LEN.saturating_sub(suffix.len());
        let prefix: String = stem.chars().take(max_stem).collect();
        let candidate = format!("{}{}", prefix.trim_end_matches('_'), suffix);
        let exists = storage
            .get_island(&candidate)
            .map_err(|e| EvolutionError::Runtime {
                source: RuntimeError::from(e),
            })?
            .is_some();
        if !exists && candidate.len() >= 2 && candidate.len() <= MAX_ISLAND_ID_LEN {
            return Ok(candidate);
        }
    }

    Err(EvolutionError::GuardRejected {
        code: "fork_id_exhausted",
        message: "无法生成新的小岛编号，请稍后重试".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use holm_ir::{FieldSpec, FieldType, HolmValue, IndexSlot, IslandMeta, QuerySpec, SchemaSpec};
    use holm_storage::IndexSlotBinding;

    fn sample_expense_ir(include_negative_chart: bool) -> IslandIr {
        let mut entities = BTreeMap::new();
        let mut fields = BTreeMap::new();
        fields.insert(
            "title".to_string(),
            FieldSpec {
                field_type: FieldType::Text,
                required: true,
                default: None,
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: Some(IndexSlot::Text1),
                deprecated_at: None,
                system: false,
            },
        );
        fields.insert(
            "amount".to_string(),
            FieldSpec {
                field_type: FieldType::Number,
                required: true,
                default: Some(HolmValue::Int(0)),
                min: None,
                max: None,
                enum_values: None,
                enum_labels: None,
                index_slot: Some(IndexSlot::Num1),
                deprecated_at: None,
                system: false,
            },
        );
        entities.insert(
            "expense".to_string(),
            holm_ir::EntitySpec {
                label: Some("支出".to_string()),
                fields,
            },
        );

        let mut queries = BTreeMap::new();
        queries.insert(
            "expense_chart".to_string(),
            QuerySpec {
                source_island_id: None,
                fallback_empty_label: None,
                entity: "expense".to_string(),
                filter: None,
                group_by: None,
                group_alias: None,
                fill_empty_buckets: None,
                aggregate: BTreeMap::new(),
                compute: BTreeMap::new(),
                order_by: None,
                limit: Some(20),
            },
        );

        let mut nav_params = BTreeMap::new();
        nav_params.insert("record_id".to_string(), "item._id".to_string());
        let mut actions = BTreeMap::new();
        actions.insert(
            "open_detail".to_string(),
            holm_ir::ActionDef {
                confirm: None,
                steps: vec![ActionStep::Navigate {
                    view_id: "detail".to_string(),
                    presentation: holm_ir::PresentationMode::Push,
                    params: nav_params,
                }],
            },
        );

        let list_node = ViewNode {
            id: "expense_list".to_string(),
            column: None,
            kind: ViewNodeKind::List {
                data: "expense_chart".to_string(),
                item_template: Box::new(ViewNode {
                    id: "expense_row".to_string(),
                    column: None,
                    kind: ViewNodeKind::RecordRow {
                        title: "{{title}}".to_string(),
                        subtitle: None,
                        trailing: Some("{{amount}}".to_string()),
                        badge: None,
                        tone: None,
                        progress: None,
                        on_tap: Some(ActionBinding {
                            action: "open_detail".to_string(),
                            params: BTreeMap::new(),
                        }),
                        card_layout: None,
                        variant: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                }),
                empty_state: Box::new(ViewNode {
                    id: "empty_list".to_string(),
                    column: None,
                    kind: ViewNodeKind::EmptyState {
                        icon: Some("tray".to_string()),
                        title: "暂无记录".to_string(),
                        subtitle: None,
                        action: None,
                        action_label: None,
                        starter_prompts: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                }),
                on_delete: None,
                card_layout: None,
                sortable: false,
                sort_field: None,
                sortable_filter_state_key: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        };

        let chart_node = ViewNode {
            id: "spend_chart".to_string(),
            column: None,
            kind: ViewNodeKind::Chart {
                chart_type: ChartType::Bar,
                data: "expense_chart".to_string(),
                x: "title".to_string(),
                y: "amount".to_string(),
                title: Some("支出走势".to_string()),
                y_label: None,
                threshold_line: None,
                tone: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        };

        let grid_node = ViewNode {
            id: "kpi_grid".to_string(),
            column: None,
            kind: ViewNodeKind::MetricGrid {
                columns: Some(2),
                children: vec![ViewNode {
                    id: "kpi_total".to_string(),
                    column: None,
                    kind: ViewNodeKind::MetricCard {
                        label: "总笔数".to_string(),
                        value: "0".to_string(),
                        subtitle: None,
                        tone: None,
                        spark_data: None,
                        target: None,
                        variant: None,
                    },
                    cross_filter: None,
                    node_style: None,
                    tone_expr: None,
                }],
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        };

        let mut views = BTreeMap::new();
        views.insert(
            "home".to_string(),
            ViewNode {
                id: "home_page".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "日常账本".to_string(),
                    subtitle: None,
                    desktop_layout: Some(DesktopLayout::SingleColumn),
                    toolbar: Vec::new(),
                    children: vec![grid_node, chart_node, list_node],
                    archetype: None,
                    layout_explicit: false,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            },
        );
        views.insert(
            "detail".to_string(),
            ViewNode {
                id: "detail_page".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "记录详情".to_string(),
                    subtitle: Some("{{params.record_id}}".to_string()),
                    desktop_layout: None,
                    toolbar: Vec::new(),
                    children: vec![ViewNode {
                        id: "detail_text".to_string(),
                        column: None,
                        kind: ViewNodeKind::Text {
                            content: "详情内容 {{params.record_id}}".to_string(),
                            style: None,
                            tone: None,
                        },
                        cross_filter: None,
                        node_style: None,
                        tone_expr: None,
                    }],
                    archetype: None,
                    layout_explicit: false,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
            },
        );

        let _ = include_negative_chart;
        IslandIr {
            ir_version: "0.5".to_string(),
            meta: IslandMeta {
                island_id: "expense_demo".to_string(),
                name: "日常账本".to_string(),
                description: None,
                icon: "yensign.circle".to_string(),
                accent: "amber".to_string(),
                capabilities: Vec::new(),
                cover_attachment_id: None,
            },
            theme: None,
            schema: SchemaSpec { entities },
            state: BTreeMap::new(),
            queries,
            views,
            actions,
            integrations: None,
            reminders: Vec::new(),
        }
    }

    fn setup_storage_with_ir(ir: &IslandIr) -> HolmStorage {
        let storage = HolmStorage::open_in_memory().expect("open memory storage");
        let ir_json = serde_json::to_string(ir).expect("serialize ir");
        storage
            .create_island(
                &ir.meta.island_id,
                &ir.meta.name,
                &ir_json,
                "初始创建",
                1_000,
            )
            .expect("create island");
        storage
    }

    #[test]
    fn tc_v050_27_layout_tweaks_move_columns_rename_grid_chart() {
        let ir = sample_expense_ir(false);
        let storage = setup_storage_with_ir(&ir);
        let id = "expense_demo";

        // 1. Move chart up
        let (r1, p1) = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::MoveNodeUp {
                view_id: "home".to_string(),
                node_id: "spend_chart".to_string(),
            },
            2_000,
            0,
        )
        .expect("move chart up");
        assert!(p1.summary_zh.contains("上移"));
        let ir1: IslandIr = serde_json::from_str(&r1.ir_json).unwrap();
        if let ViewNodeKind::Page { children, .. } = &ir1.views["home"].kind {
            assert_eq!(children[0].id, "spend_chart");
            assert_eq!(children[1].id, "kpi_grid");
        } else {
            panic!("expected page");
        }

        // 2. Column placement rejected in single-column mode
        let err = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetNodeColumn {
                view_id: "home".to_string(),
                node_id: "spend_chart".to_string(),
                column: DesktopColumn::Left,
            },
            2_500,
            0,
        )
        .unwrap_err();
        assert_eq!(err.code(), "single_column_mode");

        // 3. Switch to two-column, then left/right/full
        commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetPageLayout {
                view_id: "home".to_string(),
                layout: DesktopLayout::TwoColumn,
            },
            3_000,
            0,
        )
        .expect("set two column");

        let (r3, _) = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetNodeColumn {
                view_id: "home".to_string(),
                node_id: "spend_chart".to_string(),
                column: DesktopColumn::Full,
            },
            3_500,
            0,
        )
        .expect("set full width");
        let ir3: IslandIr = serde_json::from_str(&r3.ir_json).unwrap();
        assert_eq!(
            ir3.views["home"].find_node("spend_chart").unwrap().column,
            Some(DesktopColumn::Full)
        );

        // 4. Grid columns 2 -> 3
        let (r4, _) = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetGridColumns {
                view_id: "home".to_string(),
                node_id: "kpi_grid".to_string(),
                columns: 3,
            },
            4_000,
            0,
        )
        .expect("set grid 3 cols");
        let ir4: IslandIr = serde_json::from_str(&r4.ir_json).unwrap();
        match &ir4.views["home"].find_node("kpi_grid").unwrap().kind {
            ViewNodeKind::MetricGrid { columns, .. } => assert_eq!(*columns, Some(3)),
            _ => panic!("expected metric_grid"),
        }

        // 5. Rename chart
        let (r5, _) = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::RenameNode {
                view_id: "home".to_string(),
                node_id: "spend_chart".to_string(),
                new_title: "  月度花销  ".to_string(),
            },
            5_000,
            0,
        )
        .expect("rename chart");
        let ir5: IslandIr = serde_json::from_str(&r5.ir_json).unwrap();
        match &ir5.views["home"].find_node("spend_chart").unwrap().kind {
            ViewNodeKind::Chart { title, .. } => assert_eq!(title.as_deref(), Some("月度花销")),
            _ => panic!("expected chart"),
        }

        // 6. Chart bar -> pie (no negative values)
        let (r6, _) = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetChartType {
                view_id: "home".to_string(),
                node_id: "spend_chart".to_string(),
                chart_type: ChartType::Pie,
            },
            6_000,
            0,
        )
        .expect("switch bar to pie");
        let ir6: IslandIr = serde_json::from_str(&r6.ir_json).unwrap();
        match &ir6.views["home"].find_node("spend_chart").unwrap().kind {
            ViewNodeKind::Chart { chart_type, .. } => assert_eq!(*chart_type, ChartType::Pie),
            _ => panic!("expected chart"),
        }

        // 7. Non-last safe remove keeps actions.* intact
        let (r7, _) = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::RemoveNode {
                view_id: "home".to_string(),
                node_id: "kpi_grid".to_string(),
            },
            7_000,
            0,
        )
        .expect("remove kpi grid");
        let ir7: IslandIr = serde_json::from_str(&r7.ir_json).unwrap();
        assert!(ir7.views["home"].find_node("kpi_grid").is_none());
        assert!(ir7.actions.contains_key("open_detail"));
    }

    #[test]
    fn tc_v050_28_guards_last_block_unique_detail_entry_and_negative_pie() {
        // 1. Unique detail entry guard & actions.* preserved
        let ir = sample_expense_ir(true);
        let storage = setup_storage_with_ir(&ir);
        let id = "expense_demo";

        let err = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::RemoveNode {
                view_id: "home".to_string(),
                node_id: "expense_list".to_string(),
            },
            2_000,
            0,
        )
        .unwrap_err();
        assert_eq!(err.code(), "missing_route_param");
        assert!(err.to_string().contains("详情页唯一入口"));
        assert_eq!(storage.list_revisions(id).unwrap().len(), 1);

        // 2. Last block guard on detail view
        let err_last = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::RemoveNode {
                view_id: "detail".to_string(),
                node_id: "detail_text".to_string(),
            },
            2_500,
            0,
        )
        .unwrap_err();
        assert_eq!(err_last.code(), "cannot_remove_last_block");
        assert_eq!(storage.list_revisions(id).unwrap().len(), 1);

        // 3. Negative value blocks switching chart to pie
        let binding = IndexSlotBinding {
            ts_1: None,
            num_1: Some("amount".to_string()),
            text_1: Some("title".to_string()),
        };
        let mut payload = BTreeMap::new();
        payload.insert("title".to_string(), serde_json::json!("退款"));
        payload.insert("amount".to_string(), serde_json::json!(-28.5));
        storage
            .insert_record(id, "expense", 1, payload, &binding, 2_800)
            .expect("insert negative record");

        let err_pie = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetChartType {
                view_id: "home".to_string(),
                node_id: "spend_chart".to_string(),
                chart_type: ChartType::Pie,
            },
            3_000,
            0,
        )
        .unwrap_err();
        assert_eq!(err_pie.code(), "negative_pie_value");
        assert!(err_pie.to_string().contains("负数"));
        assert_eq!(storage.list_revisions(id).unwrap().len(), 1);
    }

    #[test]
    fn tc_v050_38_evolution_frames_human_readable_and_fork_island() {
        let ir = sample_expense_ir(false);
        let storage = setup_storage_with_ir(&ir);
        let id = "expense_demo";

        // Add one real record to source island.
        let binding = IndexSlotBinding {
            ts_1: None,
            num_1: Some("amount".to_string()),
            text_1: Some("title".to_string()),
        };
        let mut payload = BTreeMap::new();
        payload.insert("title".to_string(), serde_json::json!("午饭"));
        payload.insert("amount".to_string(), serde_json::json!(38.0));
        storage
            .insert_record(id, "expense", 1, payload, &binding, 1_500)
            .unwrap();

        // Build 5 revisions total.
        commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetPageLayout {
                view_id: "home".to_string(),
                layout: DesktopLayout::TwoColumn,
            },
            2_000,
            0,
        )
        .unwrap();
        commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::RenameNode {
                view_id: "home".to_string(),
                node_id: "spend_chart".to_string(),
                new_title: "餐饮支出".to_string(),
            },
            3_000,
            0,
        )
        .unwrap();
        commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetGridColumns {
                view_id: "home".to_string(),
                node_id: "kpi_grid".to_string(),
                columns: 3,
            },
            4_000,
            0,
        )
        .unwrap();
        commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetChartType {
                view_id: "home".to_string(),
                node_id: "spend_chart".to_string(),
                chart_type: ChartType::Line,
            },
            5_000,
            0,
        )
        .unwrap();

        let frames = build_evolution_frames(&storage, id).expect("build frames");
        assert_eq!(frames.len(), 5);
        assert!(!frames[0].is_head);
        assert!(frames[4].is_head);

        for frame in &frames {
            assert!(
                !contains_forbidden_jargon(&frame.summary),
                "raw jargon in summary: {}",
                frame.summary
            );
            for line in &frame.change_lines {
                assert!(
                    !contains_forbidden_jargon(line),
                    "raw field/jargon leaked in change line: {line}"
                );
            }
        }

        // Fork frame #2 (index 1) with default 0 records.
        let forked = fork_island_from_revision(
            &storage,
            id,
            &frames[1].rev_id,
            Some("日常账本实验版"),
            false,
            6_000,
        )
        .expect("fork island");
        assert_eq!(forked.copied_record_count, 0);
        assert_eq!(forked.head_rev.schema_rev, 1);
        assert_eq!(
            storage
                .list_records(&forked.new_island_id, "expense", None)
                .unwrap()
                .len(),
            0
        );
        // Source island untouched.
        assert_eq!(storage.list_revisions(id).unwrap().len(), 5);
        assert_eq!(storage.list_records(id, "expense", None).unwrap().len(), 1);

        // Fork again with copy_records = true.
        let forked_with_data = fork_island_from_revision(
            &storage,
            id,
            &frames[1].rev_id,
            Some("日常账本快照版"),
            true,
            7_000,
        )
        .expect("fork island with records");
        assert_eq!(forked_with_data.copied_record_count, 1);
        assert_eq!(
            storage
                .list_records(&forked_with_data.new_island_id, "expense", None)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn set_page_layout_persists_explicit_marker_and_legacy_json_defaults_false() {
        let ir = sample_expense_ir(false);
        let storage = setup_storage_with_ir(&ir);
        let id = "expense_demo";

        // The authored sample page starts without an explicit marker.
        match &ir.views["home"].kind {
            ViewNodeKind::Page {
                layout_explicit, ..
            } => assert!(!layout_explicit),
            _ => panic!("expected page"),
        }

        // Every editor-driven layout switch stamps the explicit marker.
        let (rev, _) = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetPageLayout {
                view_id: "home".to_string(),
                layout: DesktopLayout::SingleColumn,
            },
            9_000,
            0,
        )
        .expect("set single column");
        let updated: IslandIr = serde_json::from_str(&rev.ir_json).unwrap();
        match &updated.views["home"].kind {
            ViewNodeKind::Page {
                desktop_layout,
                layout_explicit,
                ..
            } => {
                assert_eq!(*desktop_layout, Some(DesktopLayout::SingleColumn));
                assert!(*layout_explicit);
            }
            _ => panic!("expected page"),
        }

        // The marker survives a JSON round trip and is omitted when false.
        let json = serde_json::to_string(&updated).unwrap();
        assert!(json.contains("\"layout_explicit\":true"));
        let reparsed: IslandIr = serde_json::from_str(&json).unwrap();
        match &reparsed.views["home"].kind {
            ViewNodeKind::Page {
                layout_explicit, ..
            } => assert!(*layout_explicit),
            _ => panic!("expected page"),
        }

        // Old DB/seed documents lacking the marker deserialize to false, so the
        // archetype default keeps owning the legacy look.
        let legacy: ViewNode = serde_json::from_str(
            r#"{"id":"p","type":"page","title":"P","desktop_layout":"single_column","archetype":"artifact_card"}"#,
        )
        .unwrap();
        match legacy.kind {
            ViewNodeKind::Page {
                layout_explicit,
                desktop_layout,
                archetype,
                ..
            } => {
                assert!(!layout_explicit);
                assert_eq!(desktop_layout, Some(DesktopLayout::SingleColumn));
                assert_eq!(archetype, Some(holm_ir::PageArchetype::ArtifactCard));
            }
            _ => panic!("expected page"),
        }
    }

    #[test]
    fn reset_page_layout_clears_explicit_layout_without_touching_children() {
        let ir = sample_expense_ir(false);
        let storage = setup_storage_with_ir(&ir);
        let id = "expense_demo";

        // Choose an explicit two-column preset first.
        let (dual_rev, _) = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::SetPageLayout {
                view_id: "home".to_string(),
                layout: DesktopLayout::TwoColumn,
            },
            9_000,
            0,
        )
        .expect("set two column");
        let dual: IslandIr = serde_json::from_str(&dual_rev.ir_json).unwrap();
        let child_count_after_dual = match &dual.views["home"].kind {
            ViewNodeKind::Page { children, .. } => children.len(),
            _ => panic!("expected page"),
        };
        match &dual.views["home"].kind {
            ViewNodeKind::Page {
                layout_explicit,
                desktop_layout,
                ..
            } => {
                assert!(*layout_explicit);
                assert_eq!(*desktop_layout, Some(DesktopLayout::TwoColumn));
            }
            _ => panic!("expected page"),
        }

        // Reset to the authored default: marker and concrete layout are
        // cleared; children are untouched.
        let (reset_rev, prepared) = commit_layout_tweak(
            &storage,
            id,
            &LayoutTweakOp::ResetPageLayout {
                view_id: "home".to_string(),
            },
            9_001,
            0,
        )
        .expect("reset page layout");
        assert_eq!(prepared.summary_zh, "恢复默认布局");
        assert_eq!(prepared.summary_en, "Restored default layout");

        let reset: IslandIr = serde_json::from_str(&reset_rev.ir_json).unwrap();
        match &reset.views["home"].kind {
            ViewNodeKind::Page {
                layout_explicit,
                desktop_layout,
                children,
                ..
            } => {
                assert!(!*layout_explicit, "marker must be cleared");
                // Android is mode-driven: the concrete wire value must be
                // removed so it falls back to its default single stack.
                assert_eq!(*desktop_layout, None);
                assert_eq!(children.len(), child_count_after_dual);
            }
            _ => panic!("expected page"),
        }

        // The reset is a real committed revision with a safe summary.
        assert_eq!(reset_rev.schema_rev, dual_rev.schema_rev);
        assert_ne!(reset_rev.rev_id, dual_rev.rev_id);
    }
}
