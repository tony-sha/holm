use std::collections::BTreeMap;

use holm_expr::{
    analyze_template, eval_row, eval_template, parse_expr, parse_prefixed_expr, EvalClock,
    EvalLevel, Expr, ExprError, ExprValue, RefreshPolicy, RowEvalContext,
};
use holm_ir::{
    ActionBinding, ButtonStyle, ChartType, ConfirmSpec, DesktopColumn, DesktopLayout, FieldType,
    FormMode, HolmValue, IrDiff, IslandIr, NodeDiffKind, PickerStyle, StackAlignment, TextStyle,
    ThresholdLine, TimerMode, Tone, ViewNode, ViewNodeKind,
};
use holm_storage::HolmStorage;
use serde::{Deserialize, Serialize};

use crate::error::RuntimeError;
use crate::query::{evaluate_queries, EvaluatedQueries, QueryDegradation, QueryDegradationStatus};
use crate::value::{
    entity_field_defaults, expr_to_holm, holm_map_to_expr, hydrate_record, resolve_view_state,
    validate_clock,
};

/// Standardized placeholder code when a cross-island query's target island is missing or deleted.
pub const CROSS_ISLAND_TARGET_MISSING_CODE: &str = "cross_island_target_missing";
/// Standardized placeholder code when a cross-island query's target entity is missing.
pub const CROSS_ISLAND_ENTITY_MISSING_CODE: &str = "cross_island_entity_missing";
/// Standardized placeholder code when a cross-island query references a removed target field.
pub const CROSS_ISLAND_FIELD_MISSING_CODE: &str = "cross_island_field_missing";
/// Standardized placeholder code when a cross-island query's target schema is incompatible.
pub const CROSS_ISLAND_SCHEMA_INCOMPATIBLE_CODE: &str = "cross_island_schema_incompatible";

/// Ghost Diff status attached to a resolved arena node.
pub type DiffStatus = NodeDiffKind;

/// Action binding with parameters resolved into typed [`HolmValue`]s for the native shell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedActionBinding {
    pub action: String,
    pub params: BTreeMap<String, HolmValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<ConfirmSpec>,
}

/// A single evaluated chart data point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChartPoint {
    pub x: HolmValue,
    pub x_label: String,
    pub y: f64,
}

/// A single resolved option of a [`FlatNodeKind::SegmentedControl`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedSegmentedOption {
    pub value: String,
    pub label: String,
    pub icon: Option<String>,
}

/// Pre-aggregated date bucket cell for [`FlatNodeKind::HeatmapGrid`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeatmapCell {
    pub date_iso: String,
    pub count: u32,
    pub value: f64,
    pub level: u8,
}

/// Flat timeline entry for [`FlatNodeKind::Timeline`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineEntry {
    pub record_id: String,
    pub date_label: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub badge: Option<String>,
    pub attachment_id: Option<String>,
    pub on_tap: Option<ResolvedActionBinding>,
}

/// Flat cover shelf item for [`FlatNodeKind::CoverShelf`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoverItem {
    pub record_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub cover_attachment_id: Option<String>,
    pub cover_seed: String,
    pub badge: Option<String>,
    pub progress: Option<f64>,
    pub on_tap: Option<ResolvedActionBinding>,
}

/// Flat column header metadata for [`FlatNodeKind::KanbanBoard`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KanbanColumnMeta {
    pub key: String,
    pub label: String,
    pub count: u32,
}

/// Flat board card item for [`FlatNodeKind::KanbanBoard`] (no nested `Vec<Vec<T>>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KanbanItem {
    pub column_key: String,
    pub record_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub trailing: Option<String>,
    pub on_tap: Option<ResolvedActionBinding>,
}

/// Normalized 2D scatter point for [`FlatNodeKind::QuadrantBoard`] (`x_norm`, `y_norm` in `[0.0, 1.0]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuadrantPoint {
    pub record_id: String,
    pub label: String,
    pub x_norm: f64,
    pub y_norm: f64,
    pub raw_x: f64,
    pub raw_y: f64,
    pub on_tap: Option<ResolvedActionBinding>,
}

/// Individual stamp cell for [`FlatNodeKind::StampGrid`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StampCell {
    pub date_iso: String,
    pub stamped: bool,
    pub label: String,
}

/// Candidate item for [`FlatNodeKind::RandomPicker`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickerCandidate {
    pub id: String,
    pub label: String,
    pub value: String,
}

/// Flat gallery media item for [`FlatNodeKind::MediaGallery`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MediaGalleryItem {
    pub record_id: String,
    pub attachment_id: Option<String>,
    pub caption: Option<String>,
    pub date_label: Option<String>,
    pub has_thumb: bool,
    pub on_tap: Option<ResolvedActionBinding>,
}

/// Resolved, FFI-friendly node kind with zero `serde_json::Value` and zero recursion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FlatNodeKind {
    Page {
        title: String,
        subtitle: Option<String>,
        desktop_layout: Option<DesktopLayout>,
        toolbar_indices: Vec<u32>,
    },
    Section {
        title: Option<String>,
        subtitle: Option<String>,
    },
    VStack {
        spacing: Option<u32>,
        alignment: Option<StackAlignment>,
    },
    HStack {
        spacing: Option<u32>,
        alignment: Option<StackAlignment>,
    },
    MetricGrid {
        columns: Option<u8>,
    },
    MetricCard {
        label: String,
        value: String,
        subtitle: Option<String>,
        tone: Option<Tone>,
    },
    Chart {
        chart_type: ChartType,
        title: Option<String>,
        y_label: Option<String>,
        threshold_line: Option<ThresholdLine>,
        tone: Option<Tone>,
        points: Vec<ChartPoint>,
    },
    List {
        is_empty: bool,
        on_delete_actions: Vec<Option<ResolvedActionBinding>>,
    },
    RecordRow {
        title: String,
        subtitle: Option<String>,
        trailing: Option<String>,
        badge: Option<String>,
        tone: Option<Tone>,
        progress: Option<f64>,
        on_tap: Option<ResolvedActionBinding>,
    },
    EmptyState {
        icon: Option<String>,
        title: String,
        subtitle: Option<String>,
        action: Option<ResolvedActionBinding>,
        action_label: Option<String>,
    },
    Text {
        content: String,
        style: Option<TextStyle>,
        tone: Option<Tone>,
    },
    ActionChips,
    ChipItem {
        label: String,
        icon: Option<String>,
        active: bool,
        tone: Option<Tone>,
        action: ResolvedActionBinding,
    },
    Button {
        label: String,
        icon: Option<String>,
        style: Option<ButtonStyle>,
        shortcut: Option<String>,
        disabled: bool,
        action: ResolvedActionBinding,
    },
    IconButton {
        icon: String,
        label: String,
        shortcut: Option<String>,
        disabled: bool,
        action: ResolvedActionBinding,
    },
    SearchBar {
        state_key: String,
        placeholder: Option<String>,
        current_value: String,
    },
    ProgressBar {
        label: Option<String>,
        current: f64,
        target: f64,
        /// `(current / target).clamp(0.0, 1.0)`; always finite.
        ratio: f64,
        subtitle: Option<String>,
        show_percentage: bool,
        tone: Option<Tone>,
    },
    SegmentedControl {
        state_key: String,
        label: Option<String>,
        /// Always one of `options[*].value` (invalid / missing state falls back to the first option).
        current_value: String,
        options: Vec<ResolvedSegmentedOption>,
    },
    Form {
        entity: String,
        mode: FormMode,
        record_id: Option<String>,
        submit_action: String,
        submit_label: Option<String>,
        initial_values: BTreeMap<String, HolmValue>,
        field_defaults: BTreeMap<String, HolmValue>,
    },
    FieldInput {
        field: String,
        field_type: Option<FieldType>,
        label: String,
        placeholder: Option<String>,
        required: bool,
        min: Option<f64>,
        max: Option<f64>,
        enum_values: Option<Vec<String>>,
    },
    // --- v0.4.0 WS-B/C/D: 9 Creative Primitives (strictly flat, Kotlin/Swift-safe) ---
    HeatmapGrid {
        title: Option<String>,
        days: u32,
        scale_max: f64,
        tone: Option<Tone>,
        cells: Vec<HeatmapCell>,
        on_day_tap: Option<ResolvedActionBinding>,
    },
    LiveTimer {
        title: Option<String>,
        mode: TimerMode,
        default_seconds: u32,
        preset_seconds: Vec<u32>,
        tone: Option<Tone>,
        on_complete: Option<ResolvedActionBinding>,
    },
    Timeline {
        date_field: String,
        tone: Option<Tone>,
        is_empty: bool,
        entries: Vec<TimelineEntry>,
    },
    CoverShelf {
        columns: u8,
        tone: Option<Tone>,
        is_empty: bool,
        items: Vec<CoverItem>,
    },
    KanbanBoard {
        group_field: String,
        tone: Option<Tone>,
        columns: Vec<KanbanColumnMeta>,
        items: Vec<KanbanItem>,
        on_move: ResolvedActionBinding,
    },
    QuadrantBoard {
        label: String,
        quadrant_labels: Vec<String>,
        tone: Option<Tone>,
        points: Vec<QuadrantPoint>,
    },
    StampGrid {
        title: Option<String>,
        target_count: u32,
        current_streak: u32,
        longest_streak: u32,
        stamp_icon: String,
        tone: Option<Tone>,
        cells: Vec<StampCell>,
        on_stamp: Option<ResolvedActionBinding>,
    },
    RandomPicker {
        title: Option<String>,
        button_label: String,
        style: PickerStyle,
        tone: Option<Tone>,
        candidates: Vec<PickerCandidate>,
        on_pick: Option<ResolvedActionBinding>,
    },
    MediaGallery {
        columns: u8,
        is_empty: bool,
        items: Vec<MediaGalleryItem>,
        on_add: Option<ResolvedActionBinding>,
    },
    ErrorPlaceholder {
        code: String,
        message: String,
        suggested_fix_prompt: String,
    },
}

/// Single flat node stored inside [`ResolvedArena::nodes`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlatResolvedNode {
    pub ir_node_id: String,
    pub render_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_column: Option<DesktopColumn>,
    pub kind: FlatNodeKind,
    pub children_indices: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_status: Option<DiffStatus>,
}

/// Flat arena representation of a resolved view tree ready for UniFFI and SwiftUI/Compose rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedArena {
    pub snapshot_seq: u64,
    pub refresh_policy: RefreshPolicy,
    pub root_index: u32,
    pub nodes: Vec<FlatResolvedNode>,
}

impl ResolvedArena {
    /// Returns the root node of the arena.
    #[must_use]
    pub fn root(&self) -> Option<&FlatResolvedNode> {
        self.nodes.get(self.root_index as usize)
    }

    /// Collects all [`FlatNodeKind::ErrorPlaceholder`] nodes in arena order with `(render_id, ir_node_id, code, message)`.
    #[must_use]
    pub fn error_placeholders(&self) -> Vec<(&str, &str, &str, &str)> {
        self.nodes
            .iter()
            .filter_map(|n| match &n.kind {
                FlatNodeKind::ErrorPlaceholder { code, message, .. } => Some((
                    n.render_id.as_str(),
                    n.ir_node_id.as_str(),
                    code.as_str(),
                    message.as_str(),
                )),
                _ => None,
            })
            .collect()
    }
}

/// Builds a [`ResolvedArena`] for `view_id` using live storage records, view state, route params, and clock.
#[allow(clippy::too_many_arguments)]
pub fn build_resolved_arena(
    ir: &IslandIr,
    storage: &HolmStorage,
    island_id: &str,
    view_id: &str,
    view_state: &BTreeMap<String, HolmValue>,
    route_params: &BTreeMap<String, HolmValue>,
    clock: EvalClock,
    snapshot_seq: u64,
    ir_diff: Option<&IrDiff>,
) -> Result<ResolvedArena, RuntimeError> {
    validate_clock(clock)?;

    let root_view = ir
        .views
        .get(view_id)
        .ok_or_else(|| RuntimeError::ViewNotFound {
            view_id: view_id.to_string(),
        })?;

    let evaluated = evaluate_queries(ir, storage, island_id, view_state, route_params, clock)?;
    build_resolved_arena_with_queries(
        ir,
        storage,
        island_id,
        root_view,
        &evaluated,
        view_state,
        route_params,
        clock,
        snapshot_seq,
        ir_diff,
    )
}

/// Builds a [`ResolvedArena`] from pre-evaluated queries.
#[allow(clippy::too_many_arguments)]
pub fn build_resolved_arena_with_queries(
    ir: &IslandIr,
    storage: &HolmStorage,
    island_id: &str,
    root_view: &ViewNode,
    evaluated: &EvaluatedQueries,
    view_state: &BTreeMap<String, HolmValue>,
    route_params: &BTreeMap<String, HolmValue>,
    clock: EvalClock,
    snapshot_seq: u64,
    ir_diff: Option<&IrDiff>,
) -> Result<ResolvedArena, RuntimeError> {
    let effective_state = resolve_view_state(&ir.state, view_state);
    let state_expr = holm_map_to_expr(&effective_state)?;
    let params_expr = holm_map_to_expr(route_params)?;

    let mut base_ctx = RowEvalContext::new(clock);
    base_ctx.state = state_expr;
    base_ctx.params = params_expr;
    base_ctx.queries = evaluated.scalar_by_query.clone();

    let mut builder = ArenaBuilder {
        ir,
        storage,
        island_id,
        evaluated,
        effective_state: &effective_state,
        ir_diff,
        nodes: Vec::new(),
        refresh_policy: evaluated.refresh_policy,
    };

    let root_index = builder.build_node(root_view, &base_ctx, None, None);

    Ok(ResolvedArena {
        snapshot_seq,
        refresh_policy: builder.refresh_policy,
        root_index,
        nodes: builder.nodes,
    })
}

struct ArenaBuilder<'a> {
    ir: &'a IslandIr,
    storage: &'a HolmStorage,
    island_id: &'a str,
    evaluated: &'a EvaluatedQueries,
    effective_state: &'a BTreeMap<String, HolmValue>,
    ir_diff: Option<&'a IrDiff>,
    nodes: Vec<FlatResolvedNode>,
    refresh_policy: RefreshPolicy,
}

impl<'a> ArenaBuilder<'a> {
    fn diff_for(&self, ir_node_id: &str) -> Option<DiffStatus> {
        self.ir_diff
            .and_then(|d| d.node_diffs.get(ir_node_id))
            .map(|entry| entry.kind)
    }

    fn make_render_id(ir_node_id: &str, row_key: Option<&str>) -> String {
        match row_key {
            Some(key) => format!("{ir_node_id}#{key}"),
            None => ir_node_id.to_string(),
        }
    }

    fn degradation_placeholder(&self, deg: &QueryDegradation) -> (&'static str, String, String) {
        let code = match deg.status {
            QueryDegradationStatus::TargetIslandMissing => CROSS_ISLAND_TARGET_MISSING_CODE,
            QueryDegradationStatus::TargetEntityMissing => CROSS_ISLAND_ENTITY_MISSING_CODE,
            QueryDegradationStatus::TargetFieldMissing => CROSS_ISLAND_FIELD_MISSING_CODE,
            QueryDegradationStatus::TargetSchemaIncompatible | QueryDegradationStatus::None => {
                CROSS_ISLAND_SCHEMA_INCOMPATIBLE_CODE
            }
        };
        let message = deg
            .fallback_empty_label
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(deg.message.as_str())
            .to_string();
        let fix_prompt = format!(
            "跨岛查询 `{}` 引用的源小岛 `{}`（实体 `{}`）已移除或变更，请帮我重新绑定或移除该跨岛组件。",
            deg.query_id, deg.target_island_id, deg.target_entity
        );
        (code, message, fix_prompt)
    }

    fn first_degraded_query_in_template(&self, tmpl: &str) -> Option<&QueryDegradation> {
        if self.evaluated.degradation_by_query.is_empty() {
            return None;
        }
        let mut cursor = tmpl;
        while let Some(pos) = cursor.find("queries.") {
            let rest = &cursor[pos + "queries.".len()..];
            let qid_len = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            if qid_len > 0 {
                let qid = &rest[..qid_len];
                if let Some(deg) = self.evaluated.degradation(qid) {
                    return Some(deg);
                }
            }
            cursor = &rest[qid_len..];
        }
        None
    }

    fn push_placeholder(
        &mut self,
        ir_node_id: &str,
        row_key: Option<&str>,
        code: &str,
        message: String,
        suggested_fix_prompt: String,
    ) -> u32 {
        let idx = self.nodes.len() as u32;
        self.nodes.push(FlatResolvedNode {
            ir_node_id: ir_node_id.to_string(),
            render_id: Self::make_render_id(ir_node_id, row_key),
            desktop_column: None,
            kind: FlatNodeKind::ErrorPlaceholder {
                code: code.to_string(),
                message,
                suggested_fix_prompt,
            },
            children_indices: Vec::new(),
            diff_status: self.diff_for(ir_node_id),
        });
        idx
    }

    fn eval_tmpl(&mut self, tmpl: &str, ctx: &RowEvalContext) -> Result<String, ExprError> {
        let analysis = analyze_template(tmpl, EvalLevel::Row)?;
        self.refresh_policy = self.refresh_policy.merge(analysis.refresh_policy);
        eval_template(tmpl, ctx)
    }

    fn eval_opt_tmpl(
        &mut self,
        tmpl: Option<&str>,
        ctx: &RowEvalContext,
    ) -> Result<Option<String>, ExprError> {
        tmpl.map(|t| self.eval_tmpl(t, ctx)).transpose()
    }

    fn eval_bool_expr(&mut self, expr_str: &str, ctx: &RowEvalContext) -> Result<bool, ExprError> {
        let ast = parse_expr_or_prefixed(expr_str)?;
        let analysis = holm_expr::analyze_expr(&ast, EvalLevel::Row)?;
        self.refresh_policy = self.refresh_policy.merge(analysis.refresh_policy);
        match eval_row(&ast, ctx)? {
            ExprValue::Bool(b) => Ok(b),
            other => Err(ExprError::TypeMismatch {
                context: "boolean expression".to_string(),
                expected: "bool".to_string(),
                actual: other.type_name().to_string(),
            }),
        }
    }

    fn resolve_binding(
        &mut self,
        binding: &ActionBinding,
        ctx: &RowEvalContext,
    ) -> Result<ResolvedActionBinding, RuntimeError> {
        let mut resolved_params = BTreeMap::new();
        for (k, raw) in &binding.params {
            let trimmed = raw.trim();
            let val = if trimmed.contains("{{") || trimmed.starts_with("expr(") {
                let s = self.eval_tmpl(raw, ctx).map_err(|e| RuntimeError::Expr {
                    context: format!("action_binding.{}.params.{k}", binding.action),
                    source: e,
                })?;
                HolmValue::Text(s)
            } else {
                match parse_expr(trimmed) {
                    Ok(ast) => {
                        let analysis =
                            holm_expr::analyze_expr(&ast, EvalLevel::Row).map_err(|e| {
                                RuntimeError::Expr {
                                    context: format!(
                                        "action_binding.{}.params.{k}",
                                        binding.action
                                    ),
                                    source: e,
                                }
                            })?;
                        self.refresh_policy = self.refresh_policy.merge(analysis.refresh_policy);
                        let ev = eval_row(&ast, ctx).map_err(|e| RuntimeError::Expr {
                            context: format!("action_binding.{}.params.{k}", binding.action),
                            source: e,
                        })?;
                        expr_to_holm(&ev)
                    }
                    Err(_) => HolmValue::Text(raw.clone()),
                }
            };
            resolved_params.insert(k.clone(), val);
        }

        let confirm = self
            .ir
            .actions
            .get(&binding.action)
            .and_then(|def| def.confirm.clone());

        Ok(ResolvedActionBinding {
            action: binding.action.clone(),
            params: resolved_params,
            confirm,
        })
    }

    fn build_node(
        &mut self,
        node: &ViewNode,
        ctx: &RowEvalContext,
        row_key: Option<&str>,
        form_entity_ctx: Option<&str>,
    ) -> u32 {
        let idx = self.build_node_inner(node, ctx, row_key, form_entity_ctx);
        if let Some(placed) = self.nodes.get_mut(idx as usize) {
            if !matches!(placed.kind, FlatNodeKind::ErrorPlaceholder { .. }) {
                placed.desktop_column = node.column;
            }
        }
        idx
    }

    fn build_node_inner(
        &mut self,
        node: &ViewNode,
        ctx: &RowEvalContext,
        row_key: Option<&str>,
        form_entity_ctx: Option<&str>,
    ) -> u32 {
        let ir_node_id = node.id.as_str();
        match &node.kind {
            ViewNodeKind::Page {
                title,
                subtitle,
                desktop_layout,
                toolbar,
                children,
            } => {
                let Ok(res_title) = self.eval_tmpl(title, ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "page_eval_error",
                        format!("页面「{ir_node_id}」标题表达式求值失败"),
                        format!("请检查节点 {ir_node_id} 的 title 表达式引用是否有效"),
                    );
                };
                let Ok(res_subtitle) = self.eval_opt_tmpl(subtitle.as_deref(), ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "page_eval_error",
                        format!("页面「{ir_node_id}」副标题表达式求值失败"),
                        format!("请检查节点 {ir_node_id} 的 subtitle 表达式引用是否有效"),
                    );
                };

                let toolbar_indices = toolbar
                    .iter()
                    .map(|c| self.build_node(c, ctx, row_key, form_entity_ctx))
                    .collect();
                let children_indices = children
                    .iter()
                    .map(|c| self.build_node(c, ctx, row_key, form_entity_ctx))
                    .collect();

                let idx = self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::Page {
                        title: res_title,
                        subtitle: res_subtitle,
                        desktop_layout: *desktop_layout,
                        toolbar_indices,
                    },
                    children_indices,
                );
                self.nodes[idx as usize].desktop_column = node.column;
                idx
            }
            ViewNodeKind::Section {
                title,
                subtitle,
                children,
            } => {
                let Ok(res_title) = self.eval_opt_tmpl(title.as_deref(), ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "section_eval_error",
                        format!("分区「{ir_node_id}」标题求值失败"),
                        format!("请检查节点 {ir_node_id} 的 title 表达式"),
                    );
                };
                let Ok(res_subtitle) = self.eval_opt_tmpl(subtitle.as_deref(), ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "section_eval_error",
                        format!("分区「{ir_node_id}」副标题求值失败"),
                        format!("请检查节点 {ir_node_id} 的 subtitle 表达式"),
                    );
                };
                let children_indices = children
                    .iter()
                    .map(|c| self.build_node(c, ctx, row_key, form_entity_ctx))
                    .collect();
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::Section {
                        title: res_title,
                        subtitle: res_subtitle,
                    },
                    children_indices,
                )
            }
            ViewNodeKind::VStack {
                spacing,
                alignment,
                children,
            } => {
                let children_indices = children
                    .iter()
                    .map(|c| self.build_node(c, ctx, row_key, form_entity_ctx))
                    .collect();
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::VStack {
                        spacing: *spacing,
                        alignment: *alignment,
                    },
                    children_indices,
                )
            }
            ViewNodeKind::HStack {
                spacing,
                alignment,
                children,
            } => {
                let children_indices = children
                    .iter()
                    .map(|c| self.build_node(c, ctx, row_key, form_entity_ctx))
                    .collect();
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::HStack {
                        spacing: *spacing,
                        alignment: *alignment,
                    },
                    children_indices,
                )
            }
            ViewNodeKind::MetricGrid { columns, children } => {
                let children_indices = children
                    .iter()
                    .map(|c| self.build_node(c, ctx, row_key, form_entity_ctx))
                    .collect();
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::MetricGrid { columns: *columns },
                    children_indices,
                )
            }
            ViewNodeKind::MetricCard {
                label,
                value,
                subtitle,
                tone,
            } => {
                if let Some(deg) = self
                    .first_degraded_query_in_template(value)
                    .or_else(|| self.first_degraded_query_in_template(label))
                    .or_else(|| {
                        subtitle
                            .as_deref()
                            .and_then(|s| self.first_degraded_query_in_template(s))
                    })
                {
                    let (code, message, fix_prompt) = self.degradation_placeholder(deg);
                    return self.push_placeholder(ir_node_id, row_key, code, message, fix_prompt);
                }
                let res_label = match self.eval_tmpl(label, ctx) {
                    Ok(v) => v,
                    Err(e) => {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "metric_card_eval_error",
                            format!("指标卡片「{ir_node_id}」label 求值失败：{e}"),
                            format!("请检查指标卡片 {ir_node_id} 的查询引用或模板语法"),
                        );
                    }
                };
                let res_value = match self.eval_tmpl(value, ctx) {
                    Ok(v) => v,
                    Err(e) => {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "metric_card_eval_error",
                            format!("指标卡片「{ir_node_id}」value 求值失败：{e}"),
                            format!("请检查指标卡片 {ir_node_id} 的查询引用或模板语法"),
                        );
                    }
                };
                let res_subtitle = match self.eval_opt_tmpl(subtitle.as_deref(), ctx) {
                    Ok(v) => v,
                    Err(e) => {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "metric_card_eval_error",
                            format!("指标卡片「{ir_node_id}」subtitle 求值失败：{e}"),
                            format!("请检查指标卡片 {ir_node_id} 的查询引用或模板语法"),
                        );
                    }
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::MetricCard {
                        label: res_label,
                        value: res_value,
                        subtitle: res_subtitle,
                        tone: *tone,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::Chart {
                chart_type,
                data,
                x,
                y,
                title,
                y_label,
                threshold_line,
                tone,
            } => {
                let Some(query_id) = parse_query_data_ref(data) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "chart_invalid_data_ref",
                        format!("图表「{ir_node_id}」数据源格式无效"),
                        format!("请将图表 {ir_node_id} 的 data 绑定为 queries.<query_id>"),
                    );
                };
                if let Some(deg) = self.evaluated.degradation(query_id) {
                    let (code, message, fix_prompt) = self.degradation_placeholder(deg);
                    return self.push_placeholder(ir_node_id, row_key, code, message, fix_prompt);
                }
                let Some(rows) = self.evaluated.rows(query_id) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "chart_missing_query",
                        format!("图表「{ir_node_id}」引用的查询 `{query_id}` 不存在"),
                        format!("请确认查询 `{query_id}` 已定义在 queries 中"),
                    );
                };

                let mut points = Vec::with_capacity(rows.len());
                for row in rows {
                    let Some(x_val) = row.get(x) else {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "chart_missing_axis_field",
                            format!("图表「{ir_node_id}」缺少 x 轴字段 `{x}`"),
                            format!("请检查查询 `{query_id}` 是否输出字段 `{x}`"),
                        );
                    };
                    let Some(y_val) = row.get(y).and_then(HolmValue::as_number_f64) else {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "chart_missing_axis_field",
                            format!("图表「{ir_node_id}」y 轴字段 `{y}` 缺失或非数值"),
                            format!("请检查查询 `{query_id}` 是否输出数值字段 `{y}`"),
                        );
                    };
                    if !y_val.is_finite() {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "chart_non_finite_value",
                            format!("图表「{ir_node_id}」存在非有限数值"),
                            format!("请检查图表 {ir_node_id} 的 y 轴聚合公式"),
                        );
                    }
                    points.push(ChartPoint {
                        x: x_val.clone(),
                        x_label: x_val.to_string(),
                        y: y_val,
                    });
                }

                let (Ok(res_title), Ok(res_y_label)) = (
                    self.eval_opt_tmpl(title.as_deref(), ctx),
                    self.eval_opt_tmpl(y_label.as_deref(), ctx),
                ) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "chart_eval_error",
                        format!("图表「{ir_node_id}」标题模板求值失败"),
                        format!("请检查图表 {ir_node_id} 的 title / y_label 模板"),
                    );
                };

                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::Chart {
                        chart_type: *chart_type,
                        title: res_title,
                        y_label: res_y_label,
                        threshold_line: threshold_line.clone(),
                        tone: *tone,
                        points,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::List {
                data,
                item_template,
                empty_state,
                on_delete,
            } => {
                let Some(query_id) = parse_query_data_ref(data) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "list_invalid_data_ref",
                        format!("列表「{ir_node_id}」数据源格式无效"),
                        format!("请将列表 {ir_node_id} 的 data 绑定为 queries.<query_id>"),
                    );
                };
                if let Some(deg) = self.evaluated.degradation(query_id) {
                    let (code, message, fix_prompt) = self.degradation_placeholder(deg);
                    return self.push_placeholder(ir_node_id, row_key, code, message, fix_prompt);
                }
                let Some(rows) = self.evaluated.rows(query_id) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "list_missing_query",
                        format!("列表「{ir_node_id}」引用的查询 `{query_id}` 不存在"),
                        format!("请确认查询 `{query_id}` 已定义在 queries 中"),
                    );
                };

                if rows.is_empty() {
                    let empty_idx = self.build_node(empty_state, ctx, None, None);
                    self.push_node(
                        ir_node_id,
                        row_key,
                        FlatNodeKind::List {
                            is_empty: true,
                            on_delete_actions: Vec::new(),
                        },
                        vec![empty_idx],
                    )
                } else {
                    let mut children_indices = Vec::with_capacity(rows.len());
                    let mut on_delete_actions = Vec::with_capacity(rows.len());

                    for (idx, row) in rows.iter().enumerate() {
                        let key = derive_row_key(row, idx);
                        let mut item_ctx = ctx.clone();
                        match holm_map_to_expr(row) {
                            Ok(fields) => item_ctx.fields = fields,
                            Err(_) => {
                                let err_idx = self.push_placeholder(
                                    &item_template.id,
                                    Some(&key),
                                    "list_row_conversion_error",
                                    "列表行数据转换失败".to_string(),
                                    format!("请检查列表 {ir_node_id} 的字段类型"),
                                );
                                children_indices.push(err_idx);
                                on_delete_actions.push(None);
                                continue;
                            }
                        }

                        let child_idx = self.build_node(item_template, &item_ctx, Some(&key), None);
                        children_indices.push(child_idx);

                        let del_binding = match on_delete {
                            Some(b) => self.resolve_binding(b, &item_ctx).ok(),
                            None => None,
                        };
                        on_delete_actions.push(del_binding);
                    }

                    self.push_node(
                        ir_node_id,
                        row_key,
                        FlatNodeKind::List {
                            is_empty: false,
                            on_delete_actions,
                        },
                        children_indices,
                    )
                }
            }
            ViewNodeKind::RecordRow {
                title,
                subtitle,
                trailing,
                badge,
                tone,
                progress,
                on_tap,
            } => {
                let (Ok(res_title), Ok(res_sub), Ok(res_trail), Ok(res_badge)) = (
                    self.eval_tmpl(title, ctx),
                    self.eval_opt_tmpl(subtitle.as_deref(), ctx),
                    self.eval_opt_tmpl(trailing.as_deref(), ctx),
                    self.eval_opt_tmpl(badge.as_deref(), ctx),
                ) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "record_row_eval_error",
                        format!("记录行「{ir_node_id}」字段模板求值失败"),
                        format!("请检查记录行 {ir_node_id} 的模板变量引用"),
                    );
                };

                let res_progress = match progress.as_deref() {
                    Some(raw) => match self.eval_opt_progress(raw, ctx) {
                        Ok(p) => Some(p),
                        Err(_) => {
                            return self.push_placeholder(
                                ir_node_id,
                                row_key,
                                "record_row_progress_error",
                                format!("记录行「{ir_node_id}」进度值无效"),
                                format!("请检查记录行 {ir_node_id} 的 progress 表达式"),
                            );
                        }
                    },
                    None => None,
                };

                let res_on_tap = match on_tap {
                    Some(b) => match self.resolve_binding(b, ctx) {
                        Ok(resolved) => Some(resolved),
                        Err(_) => {
                            return self.push_placeholder(
                                ir_node_id,
                                row_key,
                                "record_row_action_error",
                                format!("记录行「{ir_node_id}」点击动作参数求值失败"),
                                format!("请检查记录行 {ir_node_id} 的 on_tap 参数"),
                            );
                        }
                    },
                    None => None,
                };

                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::RecordRow {
                        title: res_title,
                        subtitle: res_sub,
                        trailing: res_trail,
                        badge: res_badge,
                        tone: *tone,
                        progress: res_progress,
                        on_tap: res_on_tap,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::EmptyState {
                icon,
                title,
                subtitle,
                action,
                action_label,
            } => {
                let (Ok(res_title), Ok(res_sub), Ok(res_label)) = (
                    self.eval_tmpl(title, ctx),
                    self.eval_opt_tmpl(subtitle.as_deref(), ctx),
                    self.eval_opt_tmpl(action_label.as_deref(), ctx),
                ) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "empty_state_eval_error",
                        format!("空状态「{ir_node_id}」文案模板求值失败"),
                        format!("请检查空状态 {ir_node_id} 的模板变量引用"),
                    );
                };

                let res_action = match action {
                    Some(b) => match self.resolve_binding(b, ctx) {
                        Ok(resolved) => Some(resolved),
                        Err(_) => {
                            return self.push_placeholder(
                                ir_node_id,
                                row_key,
                                "empty_state_action_error",
                                format!("空状态「{ir_node_id}」动作参数求值失败"),
                                format!("请检查空状态 {ir_node_id} 的 action 参数"),
                            );
                        }
                    },
                    None => None,
                };

                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::EmptyState {
                        icon: icon.clone(),
                        title: res_title,
                        subtitle: res_sub,
                        action: res_action,
                        action_label: res_label,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::Text {
                content,
                style,
                tone,
            } => {
                if let Some(deg) = self.first_degraded_query_in_template(content) {
                    let (code, message, fix_prompt) = self.degradation_placeholder(deg);
                    return self.push_placeholder(ir_node_id, row_key, code, message, fix_prompt);
                }
                let res_content = match self.eval_tmpl(content, ctx) {
                    Ok(v) => v,
                    Err(e) => {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "text_eval_error",
                            format!("文本节点「{ir_node_id}」模板求值失败：{e}"),
                            format!("请检查文本节点 {ir_node_id} 的 content 表达式"),
                        );
                    }
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::Text {
                        content: res_content,
                        style: *style,
                        tone: *tone,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::ActionChips { children } => {
                let children_indices = children
                    .iter()
                    .map(|c| self.build_node(c, ctx, row_key, form_entity_ctx))
                    .collect();
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::ActionChips,
                    children_indices,
                )
            }
            ViewNodeKind::ChipItem {
                label,
                icon,
                active,
                tone,
                action,
            } => {
                let Ok(res_label) = self.eval_tmpl(label, ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "chip_eval_error",
                        format!("快捷标签「{ir_node_id}」标题求值失败"),
                        format!("请检查快捷标签 {ir_node_id} 的 label 模板"),
                    );
                };
                let res_active = match active.as_deref() {
                    Some(expr) => match self.eval_bool_expr(expr, ctx) {
                        Ok(b) => b,
                        Err(_) => {
                            return self.push_placeholder(
                                ir_node_id,
                                row_key,
                                "chip_active_eval_error",
                                format!("快捷标签「{ir_node_id}」active 表达式求值失败"),
                                format!("请检查快捷标签 {ir_node_id} 的 active 布尔表达式"),
                            );
                        }
                    },
                    None => false,
                };
                let Ok(res_action) = self.resolve_binding(action, ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "chip_action_error",
                        format!("快捷标签「{ir_node_id}」动作参数求值失败"),
                        format!("请检查快捷标签 {ir_node_id} 的 action 参数"),
                    );
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::ChipItem {
                        label: res_label,
                        icon: icon.clone(),
                        active: res_active,
                        tone: *tone,
                        action: res_action,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::Button {
                label,
                icon,
                style,
                shortcut,
                disabled,
                action,
            } => {
                let Ok(res_label) = self.eval_tmpl(label, ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "button_eval_error",
                        format!("按钮「{ir_node_id}」标题求值失败"),
                        format!("请检查按钮 {ir_node_id} 的 label 模板"),
                    );
                };
                let res_disabled = match disabled.as_deref() {
                    Some(expr) => match self.eval_bool_expr(expr, ctx) {
                        Ok(b) => b,
                        Err(_) => {
                            return self.push_placeholder(
                                ir_node_id,
                                row_key,
                                "button_disabled_eval_error",
                                format!("按钮「{ir_node_id}」disabled 表达式求值失败"),
                                format!("请检查按钮 {ir_node_id} 的 disabled 布尔表达式"),
                            );
                        }
                    },
                    None => false,
                };
                let Ok(res_action) = self.resolve_binding(action, ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "button_action_error",
                        format!("按钮「{ir_node_id}」动作参数求值失败"),
                        format!("请检查按钮 {ir_node_id} 的 action 参数"),
                    );
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::Button {
                        label: res_label,
                        icon: icon.clone(),
                        style: *style,
                        shortcut: shortcut.clone(),
                        disabled: res_disabled,
                        action: res_action,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::IconButton {
                icon,
                label,
                shortcut,
                disabled,
                action,
            } => {
                let Ok(res_label) = self.eval_tmpl(label, ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "icon_button_eval_error",
                        format!("图标按钮「{ir_node_id}」标题求值失败"),
                        format!("请检查图标按钮 {ir_node_id} 的 label 模板"),
                    );
                };
                let res_disabled = match disabled.as_deref() {
                    Some(expr) => match self.eval_bool_expr(expr, ctx) {
                        Ok(b) => b,
                        Err(_) => {
                            return self.push_placeholder(
                                ir_node_id,
                                row_key,
                                "icon_button_disabled_eval_error",
                                format!("图标按钮「{ir_node_id}」disabled 表达式求值失败"),
                                format!("请检查图标按钮 {ir_node_id} 的 disabled 布尔表达式"),
                            );
                        }
                    },
                    None => false,
                };
                let Ok(res_action) = self.resolve_binding(action, ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "icon_button_action_error",
                        format!("图标按钮「{ir_node_id}」动作参数求值失败"),
                        format!("请检查图标按钮 {ir_node_id} 的 action 参数"),
                    );
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::IconButton {
                        icon: icon.clone(),
                        label: res_label,
                        shortcut: shortcut.clone(),
                        disabled: res_disabled,
                        action: res_action,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::SearchBar {
                state_key,
                placeholder,
            } => {
                let current_value = match self.effective_state.get(state_key) {
                    Some(HolmValue::Null) | None => String::new(),
                    Some(v) => v.to_string(),
                };
                let Ok(res_placeholder) = self.eval_opt_tmpl(placeholder.as_deref(), ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "search_bar_eval_error",
                        format!("搜索栏「{ir_node_id}」占位文本求值失败"),
                        format!("请检查搜索栏 {ir_node_id} 的 placeholder 模板"),
                    );
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::SearchBar {
                        state_key: state_key.clone(),
                        placeholder: res_placeholder,
                        current_value,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::ProgressBar {
                label,
                current,
                target,
                subtitle,
                show_percentage,
                tone,
            } => {
                let res_label = match self.eval_opt_tmpl(label.as_deref(), ctx) {
                    Ok(v) => v,
                    Err(e) => {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "progress_bar_eval_error",
                            format!("进度条「{ir_node_id}」label 求值失败：{e}"),
                            format!("请检查进度条 {ir_node_id} 的 label / subtitle 模板"),
                        );
                    }
                };
                let res_subtitle = match self.eval_opt_tmpl(subtitle.as_deref(), ctx) {
                    Ok(v) => v,
                    Err(e) => {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "progress_bar_eval_error",
                            format!("进度条「{ir_node_id}」subtitle 求值失败：{e}"),
                            format!("请检查进度条 {ir_node_id} 的 label / subtitle 模板"),
                        );
                    }
                };
                let (Ok(res_current), Ok(res_target)) = (
                    self.eval_numeric_spec(current, ctx, "progress_bar.current"),
                    self.eval_numeric_spec(target, ctx, "progress_bar.target"),
                ) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "progress_bar_invalid_value",
                        format!("进度条「{ir_node_id}」的 current / target 不是有效数值"),
                        format!("请检查进度条 {ir_node_id} 的 current / target 表达式，并确保 target 大于 0"),
                    );
                };
                if res_target <= 0.0 {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "progress_bar_invalid_value",
                        format!("进度条「{ir_node_id}」的目标值必须大于 0"),
                        format!("请将进度条 {ir_node_id} 的 target 设为大于 0 的数值"),
                    );
                }
                let raw_ratio = res_current / res_target;
                let ratio = if raw_ratio.is_finite() {
                    raw_ratio.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::ProgressBar {
                        label: res_label,
                        current: res_current,
                        target: res_target,
                        ratio,
                        subtitle: res_subtitle,
                        show_percentage: show_percentage.unwrap_or(true),
                        tone: *tone,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::SegmentedControl {
                state_key,
                label,
                options,
            } => {
                if options.is_empty() {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "segmented_control_no_options",
                        format!("分段切换器「{ir_node_id}」没有任何选项"),
                        format!("请为分段切换器 {ir_node_id} 提供 2 到 6 个选项"),
                    );
                }
                let Ok(res_label) = self.eval_opt_tmpl(label.as_deref(), ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "segmented_control_eval_error",
                        format!("分段切换器「{ir_node_id}」标题模板求值失败"),
                        format!("请检查分段切换器 {ir_node_id} 的 label 模板"),
                    );
                };
                let mut resolved_options = Vec::with_capacity(options.len());
                for opt in options {
                    let Ok(opt_label) = self.eval_tmpl(&opt.label, ctx) else {
                        return self.push_placeholder(
                            ir_node_id,
                            row_key,
                            "segmented_control_eval_error",
                            format!("分段切换器「{ir_node_id}」选项标签模板求值失败"),
                            format!("请检查分段切换器 {ir_node_id} 的选项 label 模板"),
                        );
                    };
                    resolved_options.push(ResolvedSegmentedOption {
                        value: opt.value.clone(),
                        label: opt_label,
                        icon: opt.icon.clone(),
                    });
                }
                let state_value = match self.effective_state.get(state_key) {
                    Some(HolmValue::Text(s)) => Some(s.as_str()),
                    _ => None,
                };
                let current_value = match state_value {
                    Some(v) if resolved_options.iter().any(|o| o.value == v) => v.to_string(),
                    _ => resolved_options[0].value.clone(),
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::SegmentedControl {
                        state_key: state_key.clone(),
                        label: res_label,
                        current_value,
                        options: resolved_options,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::Form {
                entity,
                mode,
                record_id,
                submit_action,
                submit_label,
                children,
            } => {
                let Some(entity_spec) = self.ir.schema.entities.get(entity) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "form_unknown_entity",
                        format!("表单「{ir_node_id}」绑定了不存在的实体 `{entity}`"),
                        format!("请确认实体 `{entity}` 已在 schema.entities 中定义"),
                    );
                };

                let field_defaults = entity_field_defaults(entity_spec);
                let resolved_record_id = match record_id.as_deref() {
                    Some(tmpl) => match self.eval_tmpl(tmpl, ctx) {
                        Ok(id) => {
                            let trimmed = id.trim().to_string();
                            if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed)
                            }
                        }
                        Err(_) => {
                            return self.push_placeholder(
                                ir_node_id,
                                row_key,
                                "form_record_id_eval_error",
                                format!("表单「{ir_node_id}」record_id 表达式求值失败"),
                                format!("请检查表单 {ir_node_id} 的 record_id 表达式"),
                            );
                        }
                    },
                    None => None,
                };

                let initial_values = match (*mode, resolved_record_id.as_deref()) {
                    (FormMode::Create, _) => field_defaults.clone(),
                    (FormMode::Edit, Some(rid)) => {
                        match self.storage.get_record(self.island_id, entity, rid) {
                            Ok(Some(stored)) => {
                                match hydrate_record(&stored, entity, entity_spec) {
                                    Ok(mut hydrated) => {
                                        // Keep schema fields in initial_values; strip internal _* metadata keys.
                                        hydrated.retain(|k, _| !k.starts_with('_'));
                                        hydrated
                                    }
                                    Err(_) => {
                                        return self.push_placeholder(
                                            ir_node_id,
                                            row_key,
                                            "form_record_hydrate_error",
                                            format!(
                                                "表单「{ir_node_id}」记录字段与当前 Schema 不兼容"
                                            ),
                                            format!("请检查实体 `{entity}` 的字段类型定义"),
                                        );
                                    }
                                }
                            }
                            Ok(None) => {
                                return self.push_placeholder(
                                    ir_node_id,
                                    row_key,
                                    "form_record_not_found",
                                    format!("表单「{ir_node_id}」未找到待编辑记录"),
                                    "请返回列表刷新后再试".to_string(),
                                );
                            }
                            Err(_) => {
                                return self.push_placeholder(
                                    ir_node_id,
                                    row_key,
                                    "form_storage_error",
                                    format!("表单「{ir_node_id}」读取存储记录失败"),
                                    "请重试或检查本地存储状态".to_string(),
                                );
                            }
                        }
                    }
                    (FormMode::Edit, None) => field_defaults.clone(),
                };

                let Ok(res_submit_label) = self.eval_opt_tmpl(submit_label.as_deref(), ctx) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "form_label_eval_error",
                        format!("表单「{ir_node_id}」提交按钮文案求值失败"),
                        format!("请检查表单 {ir_node_id} 的 submit_label 模板"),
                    );
                };

                let children_indices = children
                    .iter()
                    .map(|c| self.build_node(c, ctx, row_key, Some(entity.as_str())))
                    .collect();

                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::Form {
                        entity: entity.clone(),
                        mode: *mode,
                        record_id: resolved_record_id,
                        submit_action: submit_action.clone(),
                        submit_label: res_submit_label,
                        initial_values,
                        field_defaults,
                    },
                    children_indices,
                )
            }
            ViewNodeKind::FieldInput {
                field,
                label,
                placeholder,
            } => {
                let (Ok(res_label), Ok(res_placeholder)) = (
                    self.eval_tmpl(label, ctx),
                    self.eval_opt_tmpl(placeholder.as_deref(), ctx),
                ) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "field_input_eval_error",
                        format!("表单项「{ir_node_id}」标签模板求值失败"),
                        format!("请检查表单项 {ir_node_id} 的 label / placeholder 模板"),
                    );
                };

                let field_spec = form_entity_ctx
                    .and_then(|e| self.ir.schema.entities.get(e))
                    .and_then(|es| es.fields.get(field));

                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::FieldInput {
                        field: field.clone(),
                        field_type: field_spec.map(|f| f.field_type),
                        label: res_label,
                        placeholder: res_placeholder,
                        required: field_spec.is_some_and(|f| f.required),
                        min: field_spec.and_then(|f| f.min),
                        max: field_spec.and_then(|f| f.max),
                        enum_values: field_spec.and_then(|f| f.enum_values.clone()),
                    },
                    Vec::new(),
                )
            }
            // --- v0.4.0 Phase-0 minimal baseline resolution for the 9 creative primitives ---
            ViewNodeKind::HeatmapGrid {
                data,
                date_field,
                value_field,
                scale_max,
                days,
                title,
                tone,
                on_day_tap,
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let res_title = self.eval_opt_tmpl(title.as_deref(), ctx).ok().flatten();
                let resolved_tap = on_day_tap
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                let mut buckets: BTreeMap<String, (u32, f64)> = BTreeMap::new();
                for row in &rows {
                    let key = row
                        .get(date_field)
                        .map(holm_value_to_date_iso)
                        .unwrap_or_default();
                    if key.is_empty() {
                        continue;
                    }
                    let val = value_field
                        .as_deref()
                        .and_then(|f| row.get(f))
                        .and_then(holm_value_to_finite_f64)
                        .unwrap_or(1.0);
                    let entry = buckets.entry(key).or_insert((0, 0.0));
                    entry.0 = entry.0.saturating_add(1);
                    entry.1 += val;
                }
                let max_val = scale_max
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .unwrap_or_else(|| {
                        buckets
                            .values()
                            .map(|(_, v)| *v)
                            .fold(0.0_f64, f64::max)
                            .max(1.0)
                    });
                let cells = buckets
                    .into_iter()
                    .map(|(date_iso, (count, value))| {
                        let ratio = (value / max_val).clamp(0.0, 1.0);
                        let level = if value <= 0.0 {
                            0
                        } else {
                            ((ratio * 4.0).ceil() as u8).clamp(1, 4)
                        };
                        HeatmapCell {
                            date_iso,
                            count,
                            value,
                            level,
                        }
                    })
                    .collect();
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::HeatmapGrid {
                        title: res_title,
                        days: days.unwrap_or(90).clamp(1, 366),
                        scale_max: max_val,
                        tone: *tone,
                        cells,
                        on_day_tap: resolved_tap,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::LiveTimer {
                title,
                mode,
                default_seconds,
                preset_seconds,
                tone,
                on_complete,
            } => {
                let res_title = self.eval_opt_tmpl(title.as_deref(), ctx).ok().flatten();
                let resolved_complete = on_complete
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::LiveTimer {
                        title: res_title,
                        mode: *mode,
                        default_seconds: (*default_seconds).clamp(1, 14_400),
                        preset_seconds: preset_seconds
                            .clone()
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|s| (1..=14_400).contains(s))
                            .collect(),
                        tone: *tone,
                        on_complete: resolved_complete,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::Timeline {
                data,
                date_field,
                title,
                subtitle,
                badge,
                media_field,
                tone,
                on_tap,
                empty_state,
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let mut entries = Vec::with_capacity(rows.len());
                for (idx, row) in rows.iter().enumerate() {
                    let mut item_ctx = ctx.clone();
                    if let Ok(fields) = holm_map_to_expr(row) {
                        item_ctx.fields = fields;
                    }
                    let record_id = derive_row_key(row, idx);
                    let date_label = row
                        .get(date_field)
                        .map(holm_value_to_date_iso)
                        .unwrap_or_default();
                    let res_title = self
                        .eval_tmpl(title, &item_ctx)
                        .unwrap_or_else(|_| title.clone());
                    let res_sub = self
                        .eval_opt_tmpl(subtitle.as_deref(), &item_ctx)
                        .ok()
                        .flatten();
                    let res_badge = self
                        .eval_opt_tmpl(badge.as_deref(), &item_ctx)
                        .ok()
                        .flatten();
                    let attachment_id = media_field
                        .as_deref()
                        .and_then(|f| row.get(f))
                        .and_then(holm_value_to_valid_attachment_id);
                    let resolved_tap = on_tap
                        .as_ref()
                        .and_then(|b| self.resolve_binding(b, &item_ctx).ok());
                    entries.push(TimelineEntry {
                        record_id,
                        date_label,
                        title: res_title,
                        subtitle: res_sub,
                        badge: res_badge,
                        attachment_id,
                        on_tap: resolved_tap,
                    });
                }
                let is_empty = entries.is_empty();
                let children = if is_empty {
                    empty_state
                        .as_ref()
                        .map(|e| vec![self.build_node(e, ctx, None, None)])
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::Timeline {
                        date_field: date_field.clone(),
                        tone: *tone,
                        is_empty,
                        entries,
                    },
                    children,
                )
            }
            ViewNodeKind::CoverShelf {
                data,
                title,
                subtitle,
                cover_field,
                badge,
                progress,
                columns,
                tone,
                on_tap,
                empty_state,
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let mut items = Vec::with_capacity(rows.len());
                for (idx, row) in rows.iter().enumerate() {
                    let mut item_ctx = ctx.clone();
                    if let Ok(fields) = holm_map_to_expr(row) {
                        item_ctx.fields = fields;
                    }
                    let record_id = derive_row_key(row, idx);
                    let res_title = self
                        .eval_tmpl(title, &item_ctx)
                        .unwrap_or_else(|_| title.clone());
                    let res_sub = self
                        .eval_opt_tmpl(subtitle.as_deref(), &item_ctx)
                        .ok()
                        .flatten();
                    let res_badge = self
                        .eval_opt_tmpl(badge.as_deref(), &item_ctx)
                        .ok()
                        .flatten();
                    let res_progress = progress
                        .as_deref()
                        .and_then(|p| self.eval_opt_progress(p, &item_ctx).ok())
                        .map(|v| v.clamp(0.0, 1.0));
                    let cover_attachment_id = cover_field
                        .as_deref()
                        .and_then(|f| row.get(f))
                        .and_then(holm_value_to_valid_attachment_id);
                    let cover_seed =
                        format!("{}:{}", res_title, res_sub.as_deref().unwrap_or_default());
                    let resolved_tap = on_tap
                        .as_ref()
                        .and_then(|b| self.resolve_binding(b, &item_ctx).ok());
                    items.push(CoverItem {
                        record_id,
                        title: res_title,
                        subtitle: res_sub,
                        cover_attachment_id,
                        cover_seed,
                        badge: res_badge,
                        progress: res_progress,
                        on_tap: resolved_tap,
                    });
                }
                let is_empty = items.is_empty();
                let children = if is_empty {
                    empty_state
                        .as_ref()
                        .map(|e| vec![self.build_node(e, ctx, None, None)])
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::CoverShelf {
                        columns: columns.unwrap_or(3).clamp(2, 5),
                        tone: *tone,
                        is_empty,
                        items,
                    },
                    children,
                )
            }
            ViewNodeKind::KanbanBoard {
                data,
                group_field,
                title,
                subtitle,
                trailing,
                tone,
                on_move,
                on_tap,
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let mut col_counts: BTreeMap<String, u32> = BTreeMap::new();
                let mut items = Vec::with_capacity(rows.len());
                for (idx, row) in rows.iter().enumerate() {
                    let mut item_ctx = ctx.clone();
                    if let Ok(fields) = holm_map_to_expr(row) {
                        item_ctx.fields = fields;
                    }
                    let column_key = row
                        .get(group_field)
                        .map(holm_value_to_display_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "default".to_string());
                    *col_counts.entry(column_key.clone()).or_insert(0) += 1;
                    let record_id = derive_row_key(row, idx);
                    let res_title = self
                        .eval_tmpl(title, &item_ctx)
                        .unwrap_or_else(|_| title.clone());
                    let res_sub = self
                        .eval_opt_tmpl(subtitle.as_deref(), &item_ctx)
                        .ok()
                        .flatten();
                    let res_trailing = self
                        .eval_opt_tmpl(trailing.as_deref(), &item_ctx)
                        .ok()
                        .flatten();
                    let resolved_tap = on_tap
                        .as_ref()
                        .and_then(|b| self.resolve_binding(b, &item_ctx).ok());
                    items.push(KanbanItem {
                        column_key,
                        record_id,
                        title: res_title,
                        subtitle: res_sub,
                        trailing: res_trailing,
                        on_tap: resolved_tap,
                    });
                }
                let columns = col_counts
                    .into_iter()
                    .map(|(key, count)| KanbanColumnMeta {
                        label: key.clone(),
                        key,
                        count,
                    })
                    .collect();
                let resolved_move =
                    self.resolve_binding(on_move, ctx)
                        .unwrap_or_else(|_| ResolvedActionBinding {
                            action: on_move.action.clone(),
                            params: BTreeMap::new(),
                            confirm: None,
                        });
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::KanbanBoard {
                        group_field: group_field.clone(),
                        tone: *tone,
                        columns,
                        items,
                        on_move: resolved_move,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::QuadrantBoard {
                data,
                x_field,
                y_field,
                label,
                x_min,
                x_max,
                y_min,
                y_max,
                quadrant_labels,
                tone,
                on_tap,
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let mut raw_points = Vec::with_capacity(rows.len());
                for (idx, row) in rows.iter().enumerate() {
                    let Some(rx) = row.get(x_field).and_then(holm_value_to_finite_f64) else {
                        continue;
                    };
                    let Some(ry) = row.get(y_field).and_then(holm_value_to_finite_f64) else {
                        continue;
                    };
                    let mut item_ctx = ctx.clone();
                    if let Ok(fields) = holm_map_to_expr(row) {
                        item_ctx.fields = fields;
                    }
                    let record_id = derive_row_key(row, idx);
                    let res_label = self
                        .eval_tmpl(label, &item_ctx)
                        .unwrap_or_else(|_| label.clone());
                    let resolved_tap = on_tap
                        .as_ref()
                        .and_then(|b| self.resolve_binding(b, &item_ctx).ok());
                    raw_points.push((record_id, res_label, rx, ry, resolved_tap));
                }
                let xlo = x_min.filter(|v| v.is_finite()).unwrap_or_else(|| {
                    raw_points.iter().map(|p| p.2).fold(f64::INFINITY, f64::min)
                });
                let xhi = x_max.filter(|v| v.is_finite()).unwrap_or_else(|| {
                    raw_points
                        .iter()
                        .map(|p| p.2)
                        .fold(f64::NEG_INFINITY, f64::max)
                });
                let ylo = y_min.filter(|v| v.is_finite()).unwrap_or_else(|| {
                    raw_points.iter().map(|p| p.3).fold(f64::INFINITY, f64::min)
                });
                let yhi = y_max.filter(|v| v.is_finite()).unwrap_or_else(|| {
                    raw_points
                        .iter()
                        .map(|p| p.3)
                        .fold(f64::NEG_INFINITY, f64::max)
                });
                let norm = |v: f64, lo: f64, hi: f64| -> f64 {
                    if !lo.is_finite() || !hi.is_finite() || (hi - lo).abs() < f64::EPSILON {
                        0.5
                    } else {
                        ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
                    }
                };
                let points = raw_points
                    .into_iter()
                    .map(
                        |(record_id, pt_label, rx, ry, resolved_tap)| QuadrantPoint {
                            record_id,
                            label: pt_label,
                            x_norm: norm(rx, xlo, xhi),
                            y_norm: norm(ry, ylo, yhi),
                            raw_x: rx,
                            raw_y: ry,
                            on_tap: resolved_tap,
                        },
                    )
                    .collect();
                let res_label = self.eval_tmpl(label, ctx).unwrap_or_else(|_| label.clone());
                let qlabels = quadrant_labels
                    .clone()
                    .filter(|v| v.len() == 4)
                    .unwrap_or_else(|| {
                        vec![
                            "Q1".to_string(),
                            "Q2".to_string(),
                            "Q3".to_string(),
                            "Q4".to_string(),
                        ]
                    });
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::QuadrantBoard {
                        label: res_label,
                        quadrant_labels: qlabels,
                        tone: *tone,
                        points,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::StampGrid {
                data,
                date_field,
                title,
                target_count,
                stamp_icon,
                tone,
                on_stamp,
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let res_title = self.eval_opt_tmpl(title.as_deref(), ctx).ok().flatten();
                let resolved_stamp = on_stamp
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                let mut stamped_dates: std::collections::BTreeSet<String> =
                    std::collections::BTreeSet::new();
                for row in &rows {
                    if let Some(d) = row.get(date_field).map(holm_value_to_date_iso) {
                        if !d.is_empty() {
                            stamped_dates.insert(d);
                        }
                    }
                }
                let cells: Vec<StampCell> = stamped_dates
                    .iter()
                    .map(|d| StampCell {
                        date_iso: d.clone(),
                        stamped: true,
                        label: d.clone(),
                    })
                    .collect();
                let count = cells.len() as u32;
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::StampGrid {
                        title: res_title,
                        target_count: target_count.unwrap_or(30).clamp(1, 366),
                        current_streak: count,
                        longest_streak: count,
                        stamp_icon: stamp_icon
                            .clone()
                            .unwrap_or_else(|| "seal.fill".to_string()),
                        tone: *tone,
                        cells,
                        on_stamp: resolved_stamp,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::RandomPicker {
                data,
                options,
                label_field,
                title,
                button_label,
                style,
                tone,
                on_pick,
            } => {
                let res_title = self.eval_opt_tmpl(title.as_deref(), ctx).ok().flatten();
                let res_btn = self
                    .eval_opt_tmpl(button_label.as_deref(), ctx)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| "抽一个".to_string());
                let resolved_pick = on_pick
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                let candidates: Vec<PickerCandidate> = if let Some(opts) = options {
                    opts.iter()
                        .take(64)
                        .enumerate()
                        .map(|(i, s)| PickerCandidate {
                            id: format!("opt_{i}"),
                            label: s.clone(),
                            value: s.clone(),
                        })
                        .collect()
                } else if let Some(data_ref) = data {
                    let rows = parse_query_data_ref(data_ref)
                        .and_then(|qid| self.evaluated.rows(qid))
                        .map(<[_]>::to_vec)
                        .unwrap_or_default();
                    rows.iter()
                        .take(64)
                        .enumerate()
                        .map(|(i, row)| {
                            let val = label_field
                                .as_deref()
                                .and_then(|f| row.get(f))
                                .map(holm_value_to_display_str)
                                .unwrap_or_else(|| format!("#{}", i + 1));
                            PickerCandidate {
                                id: derive_row_key(row, i),
                                label: val.clone(),
                                value: val,
                            }
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::RandomPicker {
                        title: res_title,
                        button_label: res_btn,
                        style: style.unwrap_or(PickerStyle::Wheel),
                        tone: *tone,
                        candidates,
                        on_pick: resolved_pick,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::MediaGallery {
                data,
                media_field,
                caption,
                date_field,
                columns,
                on_tap,
                on_add,
                empty_state,
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let mut items = Vec::with_capacity(rows.len());
                for (idx, row) in rows.iter().enumerate() {
                    let mut item_ctx = ctx.clone();
                    if let Ok(fields) = holm_map_to_expr(row) {
                        item_ctx.fields = fields;
                    }
                    let record_id = derive_row_key(row, idx);
                    let attachment_id = row
                        .get(media_field)
                        .and_then(holm_value_to_valid_attachment_id);
                    let res_caption = self
                        .eval_opt_tmpl(caption.as_deref(), &item_ctx)
                        .ok()
                        .flatten();
                    let date_label = date_field
                        .as_deref()
                        .and_then(|f| row.get(f))
                        .map(holm_value_to_date_iso)
                        .filter(|s| !s.is_empty());
                    let resolved_tap = on_tap
                        .as_ref()
                        .and_then(|b| self.resolve_binding(b, &item_ctx).ok());
                    items.push(MediaGalleryItem {
                        record_id,
                        attachment_id,
                        caption: res_caption,
                        date_label,
                        has_thumb: false,
                        on_tap: resolved_tap,
                    });
                }
                let is_empty = items.is_empty();
                let children = if is_empty {
                    empty_state
                        .as_ref()
                        .map(|e| vec![self.build_node(e, ctx, None, None)])
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                let resolved_add = on_add
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::MediaGallery {
                        columns: columns.unwrap_or(3).clamp(2, 4),
                        is_empty,
                        items,
                        on_add: resolved_add,
                    },
                    children,
                )
            }
        }
    }

    fn eval_opt_progress(&mut self, raw: &str, ctx: &RowEvalContext) -> Result<f64, RuntimeError> {
        self.eval_numeric_spec(raw, ctx, "record_row.progress")
    }

    /// Evaluates a numeric spec written either as a `{{...}}` / `expr(...)` template or as a bare
    /// expression (`queries.today.total_ml`, `2000`). Always returns a finite number or an error.
    fn eval_numeric_spec(
        &mut self,
        raw: &str,
        ctx: &RowEvalContext,
        context: &str,
    ) -> Result<f64, RuntimeError> {
        let trimmed = raw.trim();
        let type_err = |actual: &str| RuntimeError::Expr {
            context: context.to_string(),
            source: ExprError::TypeMismatch {
                context: "numeric spec".to_string(),
                expected: "number".to_string(),
                actual: actual.to_string(),
            },
        };
        let val = if trimmed.contains("{{") || trimmed.starts_with("expr(") {
            let s = self
                .eval_tmpl(trimmed, ctx)
                .map_err(|e| RuntimeError::Expr {
                    context: context.to_string(),
                    source: e,
                })?;
            s.trim().parse::<f64>().map_err(|_| type_err("text"))?
        } else {
            let ast = parse_expr_or_prefixed(trimmed).map_err(|e| RuntimeError::Expr {
                context: context.to_string(),
                source: e,
            })?;
            let analysis =
                holm_expr::analyze_expr(&ast, EvalLevel::Row).map_err(|e| RuntimeError::Expr {
                    context: context.to_string(),
                    source: e,
                })?;
            self.refresh_policy = self.refresh_policy.merge(analysis.refresh_policy);
            let ev = eval_row(&ast, ctx).map_err(|e| RuntimeError::Expr {
                context: context.to_string(),
                source: e,
            })?;
            ev.as_f64().ok_or_else(|| type_err(ev.type_name()))?
        };
        if !val.is_finite() {
            return Err(RuntimeError::Expr {
                context: context.to_string(),
                source: ExprError::MathDomain {
                    message: "numeric spec must be finite".to_string(),
                },
            });
        }
        Ok(val)
    }

    fn push_node(
        &mut self,
        ir_node_id: &str,
        row_key: Option<&str>,
        kind: FlatNodeKind,
        children_indices: Vec<u32>,
    ) -> u32 {
        let idx = self.nodes.len() as u32;
        self.nodes.push(FlatResolvedNode {
            ir_node_id: ir_node_id.to_string(),
            render_id: Self::make_render_id(ir_node_id, row_key),
            desktop_column: None,
            kind,
            children_indices,
            diff_status: self.diff_for(ir_node_id),
        });
        idx
    }
}

fn parse_query_data_ref(data: &str) -> Option<&str> {
    let trimmed = data.trim();
    let rest = trimmed.strip_prefix("queries.")?;
    if rest.is_empty() || rest.contains('.') {
        return None;
    }
    Some(rest)
}

fn derive_row_key(row: &BTreeMap<String, HolmValue>, idx: usize) -> String {
    if let Some(id) = row.get("_id").and_then(HolmValue::as_str) {
        if !id.is_empty() {
            return id.to_string();
        }
    }
    if let Some(group_key) = row.get("_group_key") {
        let s = group_key.to_string();
        if !s.is_empty() {
            return s;
        }
    }
    format!("row_{idx}")
}

fn parse_expr_or_prefixed(input: &str) -> Result<Expr, ExprError> {
    match parse_prefixed_expr(input)? {
        Some(expr) => Ok(expr),
        None => parse_expr(input),
    }
}

fn holm_value_to_date_iso(val: &HolmValue) -> String {
    match val {
        HolmValue::TimestampMs(ms) => chrono::DateTime::from_timestamp_millis(*ms)
            .map(|dt| dt.format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        HolmValue::Text(s) => {
            if s.len() >= 10 {
                s[..10].to_string()
            } else {
                s.clone()
            }
        }
        _ => String::new(),
    }
}

fn holm_value_to_finite_f64(val: &HolmValue) -> Option<f64> {
    match val {
        HolmValue::Int(i) => Some(*i as f64),
        HolmValue::Float(f) if f.is_finite() => Some(*f),
        HolmValue::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn holm_value_to_display_str(val: &HolmValue) -> String {
    match val {
        HolmValue::Null => String::new(),
        HolmValue::Text(s) => s.clone(),
        other => other.to_string(),
    }
}

fn holm_value_to_valid_attachment_id(val: &HolmValue) -> Option<String> {
    let s = val.as_str()?.trim();
    if s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        Some(s.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod cross_island_tests {
    use super::*;
    use holm_ir::{IslandMeta, QuerySpec, SchemaSpec};

    const NOW_MS: i64 = 1_797_480_000_000;
    const TZ_OFFSET: i32 = 8 * 3600;

    #[test]
    fn deleted_source_island_degrades_card_without_blocking_siblings() {
        let storage = HolmStorage::open_in_memory().expect("open storage");
        let mut queries = BTreeMap::new();
        let mut agg = BTreeMap::new();
        agg.insert("total".to_string(), "sum(amount)".to_string());
        queries.insert(
            "ext_ledger".to_string(),
            QuerySpec {
                source_island_id: Some("deleted_ledger".to_string()),
                fallback_empty_label: Some("账本小岛已删除".to_string()),
                entity: "expense".to_string(),
                filter: None,
                group_by: None,
                group_alias: None,
                fill_empty_buckets: None,
                aggregate: agg,
                compute: BTreeMap::new(),
                order_by: None,
                limit: None,
            },
        );

        let mut views = BTreeMap::new();
        views.insert(
            "home".to_string(),
            ViewNode {
                id: "cockpit_page".to_string(),
                column: None,
                kind: ViewNodeKind::Page {
                    title: "驾驶舱".to_string(),
                    subtitle: None,
                    desktop_layout: None,
                    toolbar: Vec::new(),
                    children: vec![
                        ViewNode {
                            id: "local_card".to_string(),
                            column: None,
                            kind: ViewNodeKind::MetricCard {
                                label: "本地状态".to_string(),
                                value: "正常".to_string(),
                                subtitle: None,
                                tone: Some(Tone::Positive),
                            },
                        },
                        ViewNode {
                            id: "ext_metric".to_string(),
                            column: None,
                            kind: ViewNodeKind::MetricCard {
                                label: "本月支出".to_string(),
                                value: "{{queries.ext_ledger.total}}".to_string(),
                                subtitle: None,
                                tone: None,
                            },
                        },
                        ViewNode {
                            id: "ext_chart".to_string(),
                            column: None,
                            kind: ViewNodeKind::Chart {
                                chart_type: ChartType::Bar,
                                data: "queries.ext_ledger".to_string(),
                                x: "day".to_string(),
                                y: "total".to_string(),
                                title: Some("支出趋势".to_string()),
                                y_label: None,
                                threshold_line: None,
                                tone: None,
                            },
                        },
                    ],
                },
            },
        );

        let ir = IslandIr {
            ir_version: holm_ir::IR_VERSION_V0_5.to_string(),
            meta: IslandMeta {
                island_id: "cockpit".to_string(),
                name: "Cockpit".to_string(),
                icon: "square.grid.2x2".to_string(),
                accent: "indigo".to_string(),
                description: None,
                capabilities: Vec::new(),
            },
            schema: SchemaSpec {
                entities: BTreeMap::new(),
            },
            state: BTreeMap::new(),
            queries,
            views,
            actions: BTreeMap::new(),
            integrations: None,
            theme: None,
            reminders: Vec::new(),
        };

        let arena = build_resolved_arena(
            &ir,
            &storage,
            "cockpit",
            "home",
            &BTreeMap::new(),
            &BTreeMap::new(),
            EvalClock::new(NOW_MS, TZ_OFFSET),
            1,
            None,
        )
        .expect("cockpit renders cleanly even when source island is gone");

        let placeholders = arena.error_placeholders();
        assert_eq!(placeholders.len(), 2);
        for (_, _, code, message) in placeholders {
            assert_eq!(code, CROSS_ISLAND_TARGET_MISSING_CODE);
            assert_eq!(message, "账本小岛已删除");
        }

        // Local sibling card renders normally.
        assert!(arena.nodes.iter().any(|n| {
            n.ir_node_id == "local_card"
                && matches!(
                    &n.kind,
                    FlatNodeKind::MetricCard { value, .. } if value == "正常"
                )
        }));
    }
}
