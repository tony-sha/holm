use std::collections::BTreeMap;

use holm_expr::{
    analyze_template, eval_row, eval_template, parse_expr, parse_prefixed_expr, parse_template,
    EvalClock, EvalLevel, Expr, ExprError, ExprValue, PathRef, RefreshPolicy, RowEvalContext,
    TemplatePart,
};
use holm_ir::{
    ActionBinding, ButtonStyle, ChartType, ConfirmSpec, DesktopColumn, DesktopLayout, EntitySpec,
    FieldInputRole, FieldInputStyle, FieldType, FormMode, FormPresentation, HolmValue, IrDiff,
    IslandIr, NodeDiffKind, PickerStyle, StackAlignment, TextStyle, ThresholdLine, TimerMode, Tone,
    ViewNode, ViewNodeKind,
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

/// Resolved lower/upper envelope range paired 1:1 with `VisualPlot.points`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotBandRange {
    pub low: f64,
    pub high: f64,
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

/// Flat pin item for [`FlatNodeKind::ImagePinboard`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinboardPin {
    pub record_id: String,
    pub label: String,
    pub note: Option<String>,
    pub x_norm: f64,
    pub y_norm: f64,
    pub tone: Option<Tone>,
    pub on_tap: Option<ResolvedActionBinding>,
}

/// Flat filmstrip frame for [`FlatNodeKind::Filmstrip`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilmstripItem {
    pub record_id: String,
    pub attachment_id: Option<String>,
    pub date_label: String,
    pub caption: Option<String>,
    pub has_thumb: bool,
    pub on_tap: Option<ResolvedActionBinding>,
}

/// Flat comparison pair item for [`FlatNodeKind::CompareSlider`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparePairItem {
    pub record_id: String,
    pub before_attachment_id: Option<String>,
    pub after_attachment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_text: Option<String>,
    pub date_label: Option<String>,
    pub title: Option<String>,
}

/// Resolved starter prompt card item for [`FlatNodeKind::EmptyState`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedPromptStarterItem {
    pub id: String,
    pub badge: Option<String>,
    pub title: String,
    pub hint: Option<String>,
    /// Canonical JSON object string representing prefill field values (`{}`).
    pub prefill_json: String,
    pub target_form_id: Option<String>,
}

/// Resolved, FFI-friendly node kind with zero `serde_json::Value` and zero recursion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FlatNodeKind {
    Page {
        title: String,
        subtitle: Option<String>,
        desktop_layout: Option<DesktopLayout>,
        toolbar_indices: Vec<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        archetype: Option<holm_ir::PageArchetype>,
        #[serde(default)]
        layout_explicit: bool,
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
        #[serde(default)]
        sortable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort_entity: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort_field: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        row_record_ids: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reorder_disabled_reason: Option<String>,
        #[serde(default)]
        unfiltered_total_count: u32,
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
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        starter_prompts: Vec<ResolvedPromptStarterItem>,
    },
    Text {
        content: String,
        style: Option<TextStyle>,
        tone: Option<Tone>,
    },
    ActionChips {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_form_node_index: Option<u32>,
    },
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
        #[serde(default)]
        presentation: FormPresentation,
        #[serde(default)]
        collapsible: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trigger_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ai_assist_label: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sample_prompts: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        system_fields: Vec<String>,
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
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        enum_labels: BTreeMap<String, String>,
        #[serde(default)]
        input_style: FieldInputStyle,
        #[serde(default)]
        role: FieldInputRole,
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
        title: String,
        date_field: String,
        tone: Option<Tone>,
        is_empty: bool,
        entries: Vec<TimelineEntry>,
    },
    CoverShelf {
        title: String,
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
    // --- v0.5.0 WS-E/F: 4 New Primitives (strictly flat, Kotlin/Swift-safe) ---
    ImagePinboard {
        title: Option<String>,
        base_attachment_id: Option<String>,
        pins: Vec<PinboardPin>,
        on_pin_add: Option<ResolvedActionBinding>,
    },
    Filmstrip {
        title: Option<String>,
        tone: Option<Tone>,
        items: Vec<FilmstripItem>,
    },
    CompareSlider {
        title: Option<String>,
        before_label: Option<String>,
        after_label: Option<String>,
        allow_export_card: bool,
        dual_record_mode: bool,
        pairs: Vec<ComparePairItem>,
    },
    TactileDial {
        field: Option<String>,
        state_key: Option<String>,
        label: String,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        unit: Option<String>,
        tone: Option<Tone>,
        on_change: Option<ResolvedActionBinding>,
    },
    // --- v0.6.0 / IR v1.0 sealed primitives ---
    LayoutFrame {
        frame_kind: holm_ir::LayoutFrameKind,
        columns: Option<u8>,
        state_key: Option<String>,
        data: Option<String>,
        tabs: Vec<holm_ir::FrameTabSpec>,
        lenses: Vec<holm_ir::ViewLensSpec>,
        snap: Option<bool>,
    },
    VisualPlot {
        mark: holm_ir::PlotMark,
        title: Option<String>,
        y_label: Option<String>,
        tone: Option<Tone>,
        cross_filter_key: Option<String>,
        points: Vec<ChartPoint>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        band_ranges: Vec<PlotBandRange>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        reference_lines: Vec<holm_ir::PlotReferenceLine>,
        annotations: Vec<crate::primitives_v10::ResolvedPlotAnnotation>,
        on_select: Option<ResolvedActionBinding>,
    },
    PebbleJar {
        title: Option<String>,
        jar_shape: holm_ir::JarShape,
        shake_enabled: bool,
        pebbles: Vec<crate::primitives_v10::SettledPebble>,
        overflow_count: usize,
        on_pebble_tap: Option<ResolvedActionBinding>,
    },
    LivingScene {
        scene_kind: holm_ir::LivingSceneKind,
        vector_frame: Option<crate::primitives_v10::ResolvedLiveVectorFrame>,
        diorama_state: Option<crate::primitives_v10::ResolvedDioramaState>,
        title: Option<String>,
        caption: Option<String>,
        tone: Option<Tone>,
    },
    CreativeCanvas {
        canvas_kind: holm_ir::CreativeCanvasKind,
        title: Option<String>,
        base_attachment_id: Option<String>,
        on_save_sketch: Option<ResolvedActionBinding>,
        on_move_item: Option<ResolvedActionBinding>,
    },
    // --- v1.2.0 / IR v1.1 developer primitives ---
    CodeDiff {
        title: Option<String>,
        file_path: Option<String>,
        language: String,
        view_mode: String,
        lines: Vec<crate::dev_primitives::ResolvedDiffLine>,
        additions: u32,
        deletions: u32,
        total_lines: u32,
        truncated: bool,
        raw_diff: String,
        empty_message: Option<String>,
    },
    LogStream {
        title: Option<String>,
        entries: Vec<crate::dev_primitives::ResolvedLogStreamEntry>,
        default_collapsed: bool,
        show_level_filter: bool,
        info_count: u32,
        warn_count: u32,
        error_count: u32,
        success_count: u32,
        truncated: bool,
        raw_log: String,
        empty_message: Option<String>,
    },
    JsonTree {
        title: Option<String>,
        nodes: Vec<crate::dev_primitives::ResolvedJsonTreeNode>,
        initial_expand_depth: u32,
        searchable: bool,
        root_summary: String,
        raw_json: String,
        parse_error: Option<String>,
        truncated: bool,
        empty_message: Option<String>,
    },
    // --- v1.3.0 / IR v1.2 universal command primitives ---
    ArtifactCanvas {
        title: Option<String>,
        mode: String,
        items: Vec<crate::dev_primitives::ResolvedArtifactCanvasItem>,
        checks: Vec<crate::dev_primitives::ResolvedArtifactCheckItem>,
        allow_pin_annotations: bool,
        empty_message: Option<String>,
    },
    NodeGraph {
        title: Option<String>,
        layout: String,
        direction: String,
        nodes: Vec<crate::dev_primitives::ResolvedNodeGraphNode>,
        edges: Vec<crate::dev_primitives::ResolvedNodeGraphEdge>,
        layer_count: u32,
        selectable: bool,
        empty_message: Option<String>,
    },
    IntervalTrack {
        title: Option<String>,
        mode: String,
        total_ms: u64,
        unit_label: Option<String>,
        intervals: Vec<crate::dev_primitives::ResolvedIntervalEntry>,
        empty_message: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_style: Option<holm_ir::NodeStyle>,
}

/// Flat arena representation of a resolved view tree ready for UniFFI and SwiftUI/Compose rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedArena {
    pub snapshot_seq: u64,
    pub refresh_policy: RefreshPolicy,
    pub root_index: u32,
    pub nodes: Vec<FlatResolvedNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<holm_ir::ThemeSpec>,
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

    let island_has_cjk = island_uses_cjk_labels(ir);
    let mut builder = ArenaBuilder {
        ir,
        storage,
        island_id,
        evaluated,
        effective_state: &effective_state,
        ir_diff,
        nodes: Vec::new(),
        refresh_policy: evaluated.refresh_policy,
        island_has_cjk,
        current_row_entity: None,
        current_row_cjk_fallback: island_has_cjk,
    };

    let root_index = builder.build_node(root_view, &base_ctx, None, None);

    Ok(ResolvedArena {
        snapshot_seq,
        refresh_policy: builder.refresh_policy,
        root_index,
        nodes: builder.nodes,
        theme: ir.theme.clone(),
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
    island_has_cjk: bool,
    current_row_entity: Option<EntitySpec>,
    current_row_cjk_fallback: bool,
}

fn contains_cjk(s: &str) -> bool {
    s.chars()
        .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c))
}

fn view_node_has_cjk_field_label(node: &ViewNode) -> bool {
    if let ViewNodeKind::FieldInput { label, .. } = &node.kind {
        if contains_cjk(label) {
            return true;
        }
    }
    node.all_child_nodes()
        .into_iter()
        .any(|(_, child)| view_node_has_cjk_field_label(child))
}

fn island_uses_cjk_labels(ir: &IslandIr) -> bool {
    if contains_cjk(&ir.meta.name) {
        return true;
    }
    if ir
        .schema
        .entities
        .values()
        .any(|e| e.label.as_deref().is_some_and(contains_cjk))
    {
        return true;
    }
    ir.views.values().any(view_node_has_cjk_field_label)
}

fn common_en_to_zh_enum_label(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "expense" => Some("支出"),
        "income" => Some("收入"),
        "any" => Some("不限"),
        "all" => Some("全部"),
        "spring" => Some("春季"),
        "summer" => Some("夏季"),
        "autumn" | "fall" => Some("秋季"),
        "winter" => Some("冬季"),
        "high" => Some("高"),
        "medium" => Some("中"),
        "low" => Some("低"),
        "pending" => Some("待处理"),
        "reviewed" => Some("已复盘"),
        "in_progress" => Some("进行中"),
        "done" | "completed" => Some("已完成"),
        "cancelled" | "canceled" => Some("已取消"),
        "active" => Some("进行中"),
        "archived" => Some("已归档"),
        "paused" => Some("已暂停"),
        "todo" => Some("待办"),
        "doing" => Some("进行中"),
        "urgent" => Some("紧急"),
        "normal" => Some("普通"),
        "daily" => Some("每日"),
        "weekly" => Some("每周"),
        "monthly" => Some("每月"),
        "yearly" => Some("每年"),
        "yes" => Some("是"),
        "no" => Some("否"),
        _ => None,
    }
}

fn extract_direct_field_name(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Path(PathRef::Field(fname)) => Some(fname.as_str()),
        Expr::Call { name, args } if name == "coalesce" => {
            args.first().and_then(extract_direct_field_name)
        }
        _ => None,
    }
}

/// Evaluates a display template string against `ctx` with read-only backward compatibility
/// for legacy islands where an AI model wrote a bare exact field name (e.g. `"title"`,
/// `"notes"`, `"status"`) without `{{...}}`.
///
/// Also safely trims dangling middle-dot separators (e.g. `"餐饮 · "` -> `"餐饮"`) left
/// behind when an interpolated placeholder resolves to empty.
pub fn eval_row_display_tmpl(tmpl: &str, ctx: &RowEvalContext) -> Result<String, ExprError> {
    let trimmed = tmpl.trim();
    if !trimmed.is_empty() && !trimmed.contains("{{") && !trimmed.starts_with("expr(") {
        if let Some(val) = ctx.fields.get(trimmed) {
            return Ok(val.to_display_string_in_tz(ctx.clock.tz_offset_secs));
        }
    }
    let parts = parse_template(tmpl)?;
    let mut rendered = String::new();
    for part in parts {
        match part {
            TemplatePart::Literal(s) => rendered.push_str(&s),
            TemplatePart::Expr(expr) => {
                let val = eval_row(&expr, ctx)?;
                rendered.push_str(&val.to_display_string_in_tz(ctx.clock.tz_offset_secs));
            }
        }
    }
    if tmpl.contains("{{") {
        Ok(trim_dangling_separators(&rendered))
    } else {
        Ok(rendered)
    }
}

/// Removes dangling ` · ` separators left when an interpolated placeholder evaluates to empty.
pub(crate) fn trim_dangling_separators(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    while s.contains("· ·") || s.contains("·  ·") {
        s = s.replace("·  ·", "·").replace("· ·", "·");
    }
    let mut slice = s.as_str().trim();
    loop {
        if let Some(stripped) = slice.strip_prefix('·') {
            slice = stripped.trim();
        } else if let Some(stripped) = slice.strip_suffix('·') {
            slice = stripped.trim();
        } else {
            break;
        }
    }
    slice.to_string()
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
            node_style: None,
        });
        idx
    }

    fn resolve_query_row_entity(&self, query_id: &str) -> (Option<EntitySpec>, bool) {
        let Some(qspec) = self.ir.queries.get(query_id) else {
            return (None, self.island_has_cjk);
        };
        if let Some(ref source_id) = qspec.source_island_id {
            if let Ok(head) = self.storage.get_head_revision(source_id) {
                if let Ok(target_ir) = serde_json::from_str::<IslandIr>(&head.ir_json) {
                    let target_cjk = self.island_has_cjk || island_uses_cjk_labels(&target_ir);
                    let entity = target_ir.schema.entities.get(&qspec.entity).cloned();
                    return (entity, target_cjk);
                }
            }
            return (None, self.island_has_cjk);
        }
        (
            self.ir.schema.entities.get(&qspec.entity).cloned(),
            self.island_has_cjk,
        )
    }

    fn format_value_for_display(
        &self,
        field_name: Option<&str>,
        val: &ExprValue,
        tz_offset_secs: i32,
    ) -> String {
        if let ExprValue::Text(s) = val {
            if let Some(fname) = field_name {
                if let Some(fspec) = self
                    .current_row_entity
                    .as_ref()
                    .and_then(|e| e.fields.get(fname))
                {
                    if fspec.field_type == FieldType::Enum {
                        if let Some(labels) = &fspec.enum_labels {
                            if let Some(lbl) = labels.get(s) {
                                if !lbl.trim().is_empty() {
                                    return lbl.clone();
                                }
                            }
                            let lower = s.trim().to_ascii_lowercase();
                            if let Some(lbl) = labels.get(&lower) {
                                if !lbl.trim().is_empty() {
                                    return lbl.clone();
                                }
                            }
                        }
                        if self.current_row_cjk_fallback {
                            if let Some(zh) = common_en_to_zh_enum_label(s) {
                                return zh.to_string();
                            }
                        }
                    }
                }
            }
            return s.clone();
        }
        val.to_display_string_in_tz(tz_offset_secs)
    }

    fn eval_display_template(
        &mut self,
        tmpl: &str,
        ctx: &RowEvalContext,
    ) -> Result<String, ExprError> {
        let analysis = analyze_template(tmpl, EvalLevel::Row)?;
        self.refresh_policy = self.refresh_policy.merge(analysis.refresh_policy);
        let parts = parse_template(tmpl)?;
        let mut out = String::new();
        for part in parts {
            match part {
                TemplatePart::Literal(s) => out.push_str(&s),
                TemplatePart::Expr(expr) => {
                    let val = eval_row(&expr, ctx)?;
                    let field_hint = extract_direct_field_name(&expr);
                    out.push_str(&self.format_value_for_display(
                        field_hint,
                        &val,
                        ctx.clock.tz_offset_secs,
                    ));
                }
            }
        }
        Ok(out)
    }

    /// Evaluates a template for non-display runtime slots (action binding `params`, `Form.record_id`,
    /// numeric specs, diorama state tokens) using strict canonical value formatting so neither
    /// enum display labels nor localized timestamp strings ever leak into runtime logic or storage.
    fn eval_canonical_tmpl(
        &mut self,
        tmpl: &str,
        ctx: &RowEvalContext,
    ) -> Result<String, ExprError> {
        let analysis = analyze_template(tmpl, EvalLevel::Row)?;
        self.refresh_policy = self.refresh_policy.merge(analysis.refresh_policy);
        eval_template(tmpl, ctx)
    }

    /// Evaluates a human-facing UI display text slot, formatting `TimestampMs` in local timezone
    /// and mapping `FieldType::Enum` values via `enum_labels` / CJK fallback when inside a row.
    fn eval_tmpl(&mut self, tmpl: &str, ctx: &RowEvalContext) -> Result<String, ExprError> {
        self.eval_display_template(tmpl, ctx)
    }

    /// Evaluates a display slot with read-only backward compatibility for legacy islands where
    /// an AI model wrote a bare exact field name (e.g. `"title"`, `"notes"`, `"status"`) without
    /// `{{...}}`, and cleanly trims dangling ` · ` separators left by empty placeholders.
    ///
    /// Formats `TimestampMs` in the local timezone (`YYYY-MM-DD` / `YYYY-MM-DD HH:MM`) and
    /// resolves `FieldType::Enum` display labels (`FieldSpec.enum_labels` or CJK fallback)
    /// without mutating canonical expression/storage values.
    fn eval_record_row_tmpl(
        &mut self,
        tmpl: &str,
        ctx: &RowEvalContext,
    ) -> Result<String, ExprError> {
        let trimmed = tmpl.trim();
        if !trimmed.is_empty() && !trimmed.contains("{{") && !trimmed.starts_with("expr(") {
            if let Some(val) = ctx.fields.get(trimmed) {
                return Ok(self.format_value_for_display(
                    Some(trimmed),
                    val,
                    ctx.clock.tz_offset_secs,
                ));
            }
        }
        let rendered = self.eval_display_template(tmpl, ctx)?;
        if tmpl.contains("{{") {
            Ok(trim_dangling_separators(&rendered))
        } else {
            Ok(rendered)
        }
    }

    fn eval_opt_record_row_tmpl(
        &mut self,
        tmpl: Option<&str>,
        ctx: &RowEvalContext,
    ) -> Result<Option<String>, ExprError> {
        tmpl.map(|t| self.eval_record_row_tmpl(t, ctx)).transpose()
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
                let s = self
                    .eval_canonical_tmpl(raw, ctx)
                    .map_err(|e| RuntimeError::Expr {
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
                placed.node_style = node.node_style.clone();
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
                archetype,
                layout_explicit,
                ..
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
                        archetype: *archetype,
                        layout_explicit: *layout_explicit,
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
                ..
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
                ..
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
                sortable,
                sort_field,
                sortable_filter_state_key,
                ..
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

                let qspec = self.ir.queries.get(query_id);
                let unfiltered_total_count = match qspec {
                    Some(qs) if qs.source_island_id.is_none() && qs.aggregate.is_empty() => self
                        .storage
                        .list_records(self.island_id, &qs.entity, None)
                        .map(|recs| u32::try_from(recs.len()).unwrap_or(u32::MAX))
                        .unwrap_or_else(|_| u32::try_from(rows.len()).unwrap_or(u32::MAX)),
                    _ => u32::try_from(rows.len()).unwrap_or(u32::MAX),
                };
                let sort_entity = if *sortable {
                    qspec.map(|qs| qs.entity.clone())
                } else {
                    None
                };
                let resolved_sort_field = if *sortable { sort_field.clone() } else { None };
                let reorder_disabled_reason = if *sortable {
                    sortable_filter_state_key.as_deref().and_then(|key| {
                        let is_filtered = match self.effective_state.get(key) {
                            Some(HolmValue::Text(s)) => {
                                let t = s.trim();
                                !t.is_empty() && t != "all"
                            }
                            Some(HolmValue::Null) | None => false,
                            Some(HolmValue::Bool(b)) => *b,
                            Some(_) => true,
                        };
                        if is_filtered {
                            Some("filtered".to_string())
                        } else {
                            None
                        }
                    })
                } else {
                    None
                };

                if rows.is_empty() {
                    let empty_idx = self.build_node(empty_state, ctx, None, None);
                    self.push_node(
                        ir_node_id,
                        row_key,
                        FlatNodeKind::List {
                            is_empty: true,
                            on_delete_actions: Vec::new(),
                            sortable: *sortable,
                            sort_entity,
                            sort_field: resolved_sort_field,
                            row_record_ids: Vec::new(),
                            reorder_disabled_reason,
                            unfiltered_total_count,
                        },
                        vec![empty_idx],
                    )
                } else {
                    let mut children_indices = Vec::with_capacity(rows.len());
                    let mut on_delete_actions = Vec::with_capacity(rows.len());
                    let mut row_record_ids = Vec::with_capacity(rows.len());

                    let (row_entity, row_cjk) = self.resolve_query_row_entity(query_id);
                    let prev_entity = std::mem::replace(&mut self.current_row_entity, row_entity);
                    let prev_cjk = std::mem::replace(&mut self.current_row_cjk_fallback, row_cjk);

                    for (idx, row) in rows.iter().enumerate() {
                        let key = derive_row_key(row, idx);
                        let rec_id = match row.get("_id") {
                            Some(HolmValue::Text(s)) => s.clone(),
                            _ => String::new(),
                        };
                        row_record_ids.push(rec_id);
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

                    self.current_row_entity = prev_entity;
                    self.current_row_cjk_fallback = prev_cjk;

                    self.push_node(
                        ir_node_id,
                        row_key,
                        FlatNodeKind::List {
                            is_empty: false,
                            on_delete_actions,
                            sortable: *sortable,
                            sort_entity,
                            sort_field: resolved_sort_field,
                            row_record_ids,
                            reorder_disabled_reason,
                            unfiltered_total_count,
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
                ..
            } => {
                let (Ok(res_title), Ok(res_sub), Ok(res_trail), Ok(res_badge)) = (
                    self.eval_record_row_tmpl(title, ctx),
                    self.eval_opt_record_row_tmpl(subtitle.as_deref(), ctx),
                    self.eval_opt_record_row_tmpl(trailing.as_deref(), ctx),
                    self.eval_opt_record_row_tmpl(badge.as_deref(), ctx),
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
                    Some(raw) => {
                        let trimmed = raw.trim();
                        let fallback_val = if !trimmed.is_empty()
                            && !trimmed.contains("{{")
                            && !trimmed.starts_with("expr(")
                        {
                            ctx.fields
                                .get(trimmed)
                                .and_then(holm_expr::ExprValue::as_f64)
                                .filter(|v| v.is_finite())
                                .map(|v| v.clamp(0.0, 1.0))
                        } else {
                            None
                        };
                        if let Some(p) = fallback_val {
                            Some(p)
                        } else {
                            match self.eval_opt_progress(raw, ctx) {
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
                            }
                        }
                    }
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
                starter_prompts,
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

                let resolved_starters: Vec<ResolvedPromptStarterItem> = starter_prompts
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .map(|item| {
                        let prefill_map: BTreeMap<&str, serde_json::Value> = item
                            .prefill
                            .iter()
                            .filter_map(|(k, v)| {
                                crate::value::holm_to_storage_json(v)
                                    .ok()
                                    .map(|jv| (k.as_str(), jv))
                            })
                            .collect();
                        let prefill_json = serde_json::to_string(&prefill_map)
                            .unwrap_or_else(|_| "{}".to_string());
                        ResolvedPromptStarterItem {
                            id: item.id.clone(),
                            badge: item
                                .badge
                                .as_deref()
                                .and_then(|b| self.eval_tmpl(b, ctx).ok()),
                            title: self
                                .eval_tmpl(&item.title, ctx)
                                .unwrap_or_else(|_| item.title.clone()),
                            hint: item
                                .hint
                                .as_deref()
                                .and_then(|h| self.eval_tmpl(h, ctx).ok()),
                            prefill_json,
                            target_form_id: item.target_form_id.clone(),
                        }
                    })
                    .collect();

                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::EmptyState {
                        icon: icon.clone(),
                        title: res_title,
                        subtitle: res_sub,
                        action: res_action,
                        action_label: res_label,
                        starter_prompts: resolved_starters,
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
            ViewNodeKind::ActionChips {
                children,
                custom_label,
                custom_form,
            } => {
                let res_custom_label = match self.eval_opt_tmpl(custom_label.as_deref(), ctx) {
                    Ok(v) => v,
                    Err(_) => custom_label.clone(),
                };
                let children_indices = children
                    .iter()
                    .map(|c| self.build_node(c, ctx, row_key, form_entity_ctx))
                    .collect();
                let custom_form_node_index = custom_form
                    .as_deref()
                    .map(|cf| self.build_node(cf, ctx, row_key, form_entity_ctx));
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::ActionChips {
                        custom_label: res_custom_label,
                        custom_form_node_index,
                    },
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
                presentation,
                collapsible,
                trigger_label,
                ai_assist_label,
                sample_prompts,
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
                    Some(tmpl) => match self.eval_canonical_tmpl(tmpl, ctx) {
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
                let res_trigger_label = self
                    .eval_opt_tmpl(trigger_label.as_deref(), ctx)
                    .ok()
                    .flatten();
                let res_ai_assist_label = self
                    .eval_opt_tmpl(ai_assist_label.as_deref(), ctx)
                    .ok()
                    .flatten();
                let res_sample_prompts: Vec<String> = sample_prompts
                    .as_deref()
                    .unwrap_or(&[])
                    .iter()
                    .map(|s| self.eval_tmpl(s, ctx).unwrap_or_else(|_| s.clone()))
                    .collect();
                let system_fields: Vec<String> = entity_spec
                    .fields
                    .iter()
                    .filter(|(_, fs)| fs.system)
                    .map(|(fname, _)| fname.clone())
                    .collect();

                // Defense-in-depth: never emit FieldInput children targeting `system: true` fields.
                let children_indices = children
                    .iter()
                    .filter(|c| match &c.kind {
                        ViewNodeKind::FieldInput { field, .. } => {
                            !entity_spec.fields.get(field).is_some_and(|fs| fs.system)
                        }
                        _ => true,
                    })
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
                        presentation: *presentation,
                        collapsible: *collapsible,
                        trigger_label: res_trigger_label,
                        ai_assist_label: res_ai_assist_label,
                        sample_prompts: res_sample_prompts,
                        system_fields,
                    },
                    children_indices,
                )
            }
            ViewNodeKind::FieldInput {
                field,
                label,
                placeholder,
                input_style,
                role,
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
                        enum_labels: field_spec
                            .and_then(|f| f.enum_labels.clone())
                            .unwrap_or_default(),
                        input_style: *input_style,
                        role: *role,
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
                let kind = crate::primitives_time::resolve_heatmap_grid(
                    &rows,
                    date_field,
                    value_field.as_deref(),
                    *scale_max,
                    *days,
                    res_title,
                    *tone,
                    resolved_tap,
                    ctx.clock,
                );
                self.push_node(ir_node_id, row_key, kind, Vec::new())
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
                let kind = crate::primitives_time::resolve_live_timer(
                    res_title,
                    *mode,
                    *default_seconds,
                    preset_seconds.as_deref(),
                    *tone,
                    resolved_complete,
                );
                self.push_node(ir_node_id, row_key, kind, Vec::new())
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
                ..
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let mut keyed_entries = Vec::with_capacity(rows.len());
                for (idx, row) in rows.iter().enumerate() {
                    let mut item_ctx = ctx.clone();
                    if let Ok(fields) = holm_map_to_expr(row) {
                        item_ctx.fields = fields;
                    }
                    let record_id = derive_row_key(row, idx);
                    let sort_ms = row.get(date_field).and_then(|v| {
                        crate::primitives_time::value_to_sort_ms(v, ctx.clock.tz_offset_secs)
                    });
                    let date_label = row
                        .get(date_field)
                        .map(|v| {
                            crate::primitives_time::value_to_local_date_iso(
                                v,
                                ctx.clock.tz_offset_secs,
                            )
                        })
                        .unwrap_or_default();
                    let title_is_template_or_field =
                        title.contains("{{") || row.contains_key(title.trim());
                    let res_title = if title_is_template_or_field {
                        self.eval_record_row_tmpl(title, &item_ctx)
                            .ok()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| {
                                crate::primitives_space::resolve_primary_row_title(row, title)
                            })
                    } else {
                        crate::primitives_space::resolve_primary_row_title(row, title)
                    };
                    let res_sub = self
                        .eval_opt_record_row_tmpl(
                            subtitle.as_deref().filter(|t| {
                                !crate::primitives_space::is_missing_bare_field_key(t, row)
                            }),
                            &item_ctx,
                        )
                        .ok()
                        .flatten()
                        .filter(|s| !s.trim().is_empty());
                    let res_badge = self
                        .eval_opt_record_row_tmpl(
                            badge.as_deref().filter(|t| {
                                !crate::primitives_space::is_missing_bare_field_key(t, row)
                            }),
                            &item_ctx,
                        )
                        .ok()
                        .flatten()
                        .filter(|s| !s.trim().is_empty());
                    let attachment_id = media_field
                        .as_deref()
                        .and_then(|f| row.get(f))
                        .and_then(crate::primitives_time::valid_attachment_id);
                    let resolved_tap = on_tap
                        .as_ref()
                        .and_then(|b| self.resolve_binding(b, &item_ctx).ok());
                    keyed_entries.push((
                        sort_ms,
                        TimelineEntry {
                            record_id,
                            date_label,
                            title: res_title,
                            subtitle: res_sub,
                            badge: res_badge,
                            attachment_id,
                            on_tap: resolved_tap,
                        },
                    ));
                }
                crate::primitives_time::sort_timeline_entries_desc(&mut keyed_entries);
                let entries: Vec<TimelineEntry> =
                    keyed_entries.into_iter().map(|(_, entry)| entry).collect();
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
                        title: title.clone(),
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
                ..
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let accent = self
                    .ir
                    .theme
                    .as_ref()
                    .and_then(|t| t.accent.as_deref())
                    .or(Some(self.ir.meta.accent.as_str()));
                let resolved = crate::primitives_space::evaluate_cover_shelf(
                    &crate::primitives_space::CoverShelfEvalInput {
                        rows: &rows,
                        title,
                        subtitle: subtitle.as_deref(),
                        cover_field: cover_field.as_deref(),
                        badge: badge.as_deref(),
                        progress: progress.as_deref(),
                        columns: *columns,
                        tone: *tone,
                    },
                    ctx,
                    accent,
                    |item_ctx, _row| {
                        on_tap
                            .as_ref()
                            .and_then(|b| self.resolve_binding(b, item_ctx).ok())
                    },
                );
                let is_empty = resolved.is_empty;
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
                        title: title.clone(),
                        columns: resolved.columns,
                        tone: resolved.tone,
                        is_empty,
                        items: resolved.items,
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
                ..
            } => {
                let qid = parse_query_data_ref(data);
                let rows = qid
                    .and_then(|id| self.evaluated.rows(id))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let resolved_move =
                    self.resolve_binding(on_move, ctx)
                        .unwrap_or_else(|_| ResolvedActionBinding {
                            action: on_move.action.clone(),
                            params: BTreeMap::new(),
                            confirm: None,
                        });
                let resolved = crate::primitives_space::evaluate_kanban_board(
                    &crate::primitives_space::KanbanBoardEvalInput {
                        ir: self.ir,
                        query_id: qid,
                        rows: &rows,
                        group_field,
                        title,
                        subtitle: subtitle.as_deref(),
                        trailing: trailing.as_deref(),
                        tone: *tone,
                        on_move: resolved_move,
                    },
                    ctx,
                    |item_ctx, _row| {
                        on_tap
                            .as_ref()
                            .and_then(|b| self.resolve_binding(b, item_ctx).ok())
                    },
                );
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::KanbanBoard {
                        group_field: resolved.group_field,
                        tone: resolved.tone,
                        columns: resolved.columns,
                        items: resolved.items,
                        on_move: resolved.on_move,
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
                let resolved = crate::primitives_space::evaluate_quadrant_board(
                    &crate::primitives_space::QuadrantBoardEvalInput {
                        rows: &rows,
                        x_field,
                        y_field,
                        label,
                        x_min: *x_min,
                        x_max: *x_max,
                        y_min: *y_min,
                        y_max: *y_max,
                        quadrant_labels: quadrant_labels.as_deref(),
                        tone: *tone,
                    },
                    ctx,
                    |item_ctx, _row| {
                        on_tap
                            .as_ref()
                            .and_then(|b| self.resolve_binding(b, item_ctx).ok())
                    },
                );
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::QuadrantBoard {
                        label: resolved.label,
                        quadrant_labels: resolved.quadrant_labels,
                        tone: resolved.tone,
                        points: resolved.points,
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
                let grid = crate::primitives_gamify::compute_stamp_grid(
                    &rows,
                    date_field,
                    *target_count,
                    ctx.clock,
                );
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::StampGrid {
                        title: res_title,
                        target_count: grid.target_count,
                        current_streak: grid.current_streak,
                        longest_streak: grid.longest_streak,
                        stamp_icon: stamp_icon
                            .clone()
                            .unwrap_or_else(|| "seal.fill".to_string()),
                        tone: *tone,
                        cells: grid.cells,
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
                let rows = data
                    .as_deref()
                    .and_then(parse_query_data_ref)
                    .and_then(|qid| self.evaluated.rows(qid));
                let candidates = crate::primitives_gamify::resolve_picker_candidates(
                    options.as_deref(),
                    rows,
                    label_field.as_deref(),
                );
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
                let empty_thumbs = std::collections::BTreeSet::new();
                let mut items = crate::primitives_gamify::build_media_gallery_items(
                    &rows,
                    media_field,
                    caption.as_deref(),
                    date_field.as_deref(),
                    ctx.clock.tz_offset_secs,
                    &empty_thumbs,
                    |idx, row| {
                        let mut item_ctx = ctx.clone();
                        if let Ok(fields) = holm_map_to_expr(row) {
                            item_ctx.fields = fields;
                        }
                        let _ = idx;
                        on_tap
                            .as_ref()
                            .and_then(|b| self.resolve_binding(b, &item_ctx).ok())
                    },
                );
                // Resolve template or whitespace-padded bare-field `caption` against row context.
                if let Some(cap_tmpl) = caption.as_deref() {
                    for (row, item) in rows.iter().zip(items.iter_mut()) {
                        let mut item_ctx = ctx.clone();
                        if let Ok(fields) = holm_map_to_expr(row) {
                            item_ctx.fields = fields;
                        }
                        if cap_tmpl.contains("{{") || cap_tmpl.contains("expr(") {
                            item.caption = self
                                .eval_opt_record_row_tmpl(Some(cap_tmpl), &item_ctx)
                                .ok()
                                .flatten()
                                .filter(|s| !s.trim().is_empty());
                        } else if item.caption.is_none() {
                            item.caption = self
                                .eval_opt_record_row_tmpl(Some(cap_tmpl), &item_ctx)
                                .ok()
                                .flatten()
                                .filter(|s| !s.trim().is_empty());
                        }
                    }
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
            ViewNodeKind::ImagePinboard {
                data,
                base_media_field,
                base_attachment_id,
                x_field,
                y_field,
                label,
                note_field,
                tone_field,
                title,
                on_pin_tap,
                on_pin_add,
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let resolved_add = on_pin_add
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                let eval_input = crate::primitives_media_v5::ImagePinboardEvalInput {
                    rows: &rows,
                    base_media_field: base_media_field.as_deref(),
                    base_attachment_id: base_attachment_id.as_deref(),
                    x_field,
                    y_field,
                    label,
                    note_field: note_field.as_deref(),
                    tone_field: tone_field.as_deref(),
                    title: title.as_deref(),
                    on_pin_add: resolved_add,
                    clock: ctx.clock,
                };
                let resolved = crate::primitives_media_v5::evaluate_image_pinboard(
                    &eval_input,
                    |_idx, row, record_id| {
                        let mut item_ctx = ctx.clone();
                        if let Ok(mut fields) = holm_map_to_expr(row) {
                            fields
                                .entry("_id".to_string())
                                .or_insert_with(|| ExprValue::Text(record_id.to_string()));
                            item_ctx.fields = fields;
                        }
                        on_pin_tap
                            .as_ref()
                            .and_then(|b| self.resolve_binding(b, &item_ctx).ok())
                    },
                );
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::ImagePinboard {
                        title: resolved.title,
                        base_attachment_id: resolved.base_attachment_id,
                        pins: resolved.pins,
                        on_pin_add: resolved.on_pin_add,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::Filmstrip {
                data,
                media_field,
                date_field,
                caption,
                title,
                tone,
                on_tap,
            } => {
                let rows = parse_query_data_ref(data)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let empty_thumbs = std::collections::BTreeSet::new();
                let eval_input = crate::primitives_media_v5::FilmstripEvalInput {
                    rows: &rows,
                    media_field,
                    date_field,
                    caption: caption.as_deref(),
                    title: title.as_deref(),
                    tone: *tone,
                    available_thumb_ids: &empty_thumbs,
                    clock: ctx.clock,
                };
                let resolved = crate::primitives_media_v5::evaluate_filmstrip(
                    &eval_input,
                    |_idx, row, record_id| {
                        let mut item_ctx = ctx.clone();
                        if let Ok(mut fields) = holm_map_to_expr(row) {
                            fields
                                .entry("_id".to_string())
                                .or_insert_with(|| ExprValue::Text(record_id.to_string()));
                            item_ctx.fields = fields;
                        }
                        on_tap
                            .as_ref()
                            .and_then(|b| self.resolve_binding(b, &item_ctx).ok())
                    },
                );
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::Filmstrip {
                        title: resolved.title,
                        tone: resolved.tone,
                        items: resolved.items,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::CompareSlider {
                data,
                media_field,
                before_media_field,
                after_media_field,
                before_text_field,
                after_text_field,
                before_label,
                after_label,
                date_field,
                title,
                allow_export_card,
            } => {
                let rows = data
                    .as_deref()
                    .and_then(parse_query_data_ref)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .map(<[_]>::to_vec)
                    .unwrap_or_default();
                let eval_input = crate::primitives_media_v5::CompareSliderEvalInput {
                    rows: &rows,
                    media_field: media_field.as_deref(),
                    before_media_field: before_media_field.as_deref(),
                    after_media_field: after_media_field.as_deref(),
                    before_text_field: before_text_field.as_deref(),
                    after_text_field: after_text_field.as_deref(),
                    before_label: before_label.as_deref(),
                    after_label: after_label.as_deref(),
                    date_field: date_field.as_deref(),
                    title: title.as_deref(),
                    allow_export_card: *allow_export_card,
                    clock: ctx.clock,
                };
                let resolved = crate::primitives_media_v5::evaluate_compare_slider(&eval_input);
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::CompareSlider {
                        title: resolved.title,
                        before_label: resolved.before_label,
                        after_label: resolved.after_label,
                        allow_export_card: resolved.allow_export_card,
                        dual_record_mode: resolved.dual_record_mode,
                        pairs: resolved.pairs,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::TactileDial {
                field,
                state_key,
                label,
                min,
                max,
                step,
                unit,
                tone,
                on_change,
            } => {
                let resolved_change = on_change
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                let resolved = crate::primitives_tactile::resolve_tactile_dial(
                    crate::primitives_tactile::TactileDialEvalInput {
                        field: field.as_deref(),
                        state_key: state_key.as_deref(),
                        label,
                        min: *min,
                        max: *max,
                        step: *step,
                        unit: unit.as_deref(),
                        tone: *tone,
                        on_change: resolved_change,
                        form_values: None,
                        page_state: self.effective_state,
                        is_en: false,
                    },
                );
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::TactileDial {
                        field: resolved.field,
                        state_key: resolved.state_key,
                        label: resolved.label,
                        value: resolved.value,
                        min: resolved.min,
                        max: resolved.max,
                        step: resolved.step,
                        unit: resolved.unit,
                        tone: resolved.tone,
                        on_change: resolved.on_change,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::LayoutFrame {
                frame_kind,
                columns,
                state_key,
                data,
                tabs,
                lenses,
                snap,
                children,
                ..
            } => {
                let mut child_ids = Vec::with_capacity(children.len());
                for child in children {
                    child_ids.push(self.build_node(child, ctx, row_key, form_entity_ctx));
                }
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::LayoutFrame {
                        frame_kind: *frame_kind,
                        columns: *columns,
                        state_key: state_key.clone(),
                        data: data.clone(),
                        tabs: tabs.clone(),
                        lenses: lenses.clone(),
                        snap: *snap,
                    },
                    child_ids,
                )
            }
            ViewNodeKind::VisualPlot {
                mark,
                data,
                x,
                y,
                band_low,
                band_high,
                reference_lines,
                annotations,
                title,
                y_label,
                tone,
                cross_filter_key,
                on_select,
            } => {
                let Some(query_id) = parse_query_data_ref(data) else {
                    return self.push_placeholder(
                        ir_node_id,
                        row_key,
                        "visual_plot_invalid_data_ref",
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
                        "visual_plot_missing_query",
                        format!("图表「{ir_node_id}」引用的查询 `{query_id}` 不存在"),
                        format!("请确认查询 `{query_id}` 已定义在 queries 中"),
                    );
                };

                let has_band_fields = band_low.is_some() || band_high.is_some();
                let mut points = Vec::with_capacity(rows.len());
                let mut ys = Vec::with_capacity(rows.len());
                let mut band_ranges = if has_band_fields {
                    Vec::with_capacity(rows.len())
                } else {
                    Vec::new()
                };
                for row in rows {
                    let Some(x_val) = row.get(x) else {
                        continue;
                    };
                    let Some(y_val) = row.get(y).and_then(HolmValue::as_number_f64) else {
                        continue;
                    };
                    if !y_val.is_finite() {
                        continue;
                    }
                    let x_label = match x_val {
                        HolmValue::Text(s) => s.clone(),
                        HolmValue::Int(i) => i.to_string(),
                        HolmValue::Float(f) if f.fract() == 0.0 && f.is_finite() => {
                            format!("{:.0}", f)
                        }
                        other => other.to_string(),
                    };
                    points.push(ChartPoint {
                        x: x_val.clone(),
                        x_label,
                        y: y_val,
                    });
                    ys.push(y_val);
                    if has_band_fields {
                        let raw_lo = band_low
                            .as_deref()
                            .and_then(|f| row.get(f))
                            .and_then(HolmValue::as_number_f64)
                            .filter(|v| v.is_finite())
                            .unwrap_or(y_val);
                        let raw_hi = band_high
                            .as_deref()
                            .and_then(|f| row.get(f))
                            .and_then(HolmValue::as_number_f64)
                            .filter(|v| v.is_finite())
                            .unwrap_or(y_val);
                        let (lo, hi) = if raw_lo <= raw_hi {
                            (raw_lo, raw_hi)
                        } else {
                            (raw_hi, raw_lo)
                        };
                        band_ranges.push(PlotBandRange { low: lo, high: hi });
                    }
                }

                let resolved_select = on_select
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                let resolved_anns =
                    crate::primitives_v10::compute_plot_annotations(&ys, annotations);
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::VisualPlot {
                        mark: *mark,
                        title: title.clone(),
                        y_label: y_label.clone(),
                        tone: *tone,
                        cross_filter_key: cross_filter_key.clone(),
                        points,
                        band_ranges,
                        reference_lines: reference_lines.clone(),
                        annotations: resolved_anns,
                        on_select: resolved_select,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::PebbleJar {
                data,
                label_field,
                value_field,
                date_field: _,
                tone_field,
                capacity,
                jar_shape,
                title,
                shake_enabled,
                on_pebble_tap,
            } => {
                let mut seed_items = Vec::new();
                if let Some(query_id) = parse_query_data_ref(data) {
                    if let Some(rows) = self.evaluated.rows(query_id) {
                        for (idx, row) in rows.iter().enumerate() {
                            let record_id = derive_row_key(row, idx);
                            let label = row
                                .get(label_field)
                                .map(|v| match v {
                                    HolmValue::Text(s) => s.clone(),
                                    other => other.to_string(),
                                })
                                .unwrap_or_default();
                            let value = value_field
                                .as_deref()
                                .and_then(|f| row.get(f))
                                .and_then(HolmValue::as_number_f64)
                                .filter(|v| v.is_finite() && *v > 0.0)
                                .unwrap_or(1.0);
                            let tone = tone_field
                                .as_deref()
                                .and_then(|f| row.get(f))
                                .and_then(|v| match v {
                                    HolmValue::Text(s) => Tone::from_expr_str(s),
                                    _ => None,
                                })
                                .unwrap_or_else(|| {
                                    crate::primitives_v10::deterministic_pebble_tone(&label)
                                });
                            seed_items.push(crate::primitives_v10::PebbleSeedItem {
                                record_id,
                                label,
                                value,
                                tone,
                            });
                        }
                    }
                }
                let settled =
                    crate::primitives_v10::settle_pebble_jar_static(&seed_items, *capacity);
                let resolved_title = title
                    .as_deref()
                    .map(|t| self.eval_tmpl(t, ctx).unwrap_or_else(|_| t.to_string()));
                let resolved_tap = on_pebble_tap
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::PebbleJar {
                        title: resolved_title,
                        jar_shape: jar_shape.unwrap_or_default(),
                        shake_enabled: shake_enabled.unwrap_or(true),
                        pebbles: settled.pebbles,
                        overflow_count: settled.overflow_count,
                        on_pebble_tap: resolved_tap,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::LivingScene {
                scene_kind,
                vector_preset,
                value_expr,
                max_expr,
                diorama_rules,
                title,
                caption,
                tone,
                ..
            } => {
                let vector_frame = match (scene_kind, vector_preset) {
                    (holm_ir::LivingSceneKind::LiveVector, Some(preset)) => {
                        let default_max = match preset {
                            holm_ir::LiveVectorPreset::SproutPot => 21.0,
                            holm_ir::LiveVectorPreset::LiquidCup
                            | holm_ir::LiveVectorPreset::BudgetOrb => 100.0,
                        };
                        let value = value_expr
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .and_then(|raw| {
                                self.eval_numeric_spec(raw, ctx, "living_scene.value_expr")
                                    .ok()
                            })
                            .unwrap_or(0.0);
                        let max_value = max_expr
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .and_then(|raw| {
                                self.eval_numeric_spec(raw, ctx, "living_scene.max_expr")
                                    .ok()
                            })
                            .filter(|v| v.is_finite() && *v > 0.0)
                            .unwrap_or(default_max);
                        Some(crate::primitives_v10::resolve_live_vector_frame(
                            *preset, value, max_value, *tone,
                        ))
                    }
                    _ => None,
                };
                let diorama_state = match scene_kind {
                    holm_ir::LivingSceneKind::LivingDiorama => {
                        let local_hour = ((ctx.clock.now_ms.div_euclid(1000)
                            + i64::from(ctx.clock.tz_offset_secs))
                        .div_euclid(3600)
                        .rem_euclid(24)) as u32;
                        let mut weather = "sunny".to_string();
                        let mut flourish_level: u8 = 1;
                        let mut beacon_lit = false;
                        for rule in diorama_rules {
                            let raw_expr = rule.expr.trim();
                            if raw_expr.is_empty() {
                                continue;
                            }
                            match rule.aspect {
                                holm_ir::DioramaAspect::Flourish => {
                                    if let Ok(num) = self.eval_numeric_spec(
                                        raw_expr,
                                        ctx,
                                        "living_scene.diorama_rules.flourish",
                                    ) {
                                        flourish_level = num.round().clamp(0.0, 4.0) as u8;
                                    } else if let Ok(hit) = self.eval_bool_expr(raw_expr, ctx) {
                                        flourish_level = if hit { 3 } else { 1 };
                                    }
                                }
                                holm_ir::DioramaAspect::Weather => {
                                    if let Some(target) = rule
                                        .target_state
                                        .as_deref()
                                        .map(|s| s.trim().to_ascii_lowercase())
                                        .filter(|s| {
                                            matches!(
                                                s.as_str(),
                                                "sunny" | "cloudy" | "rainy" | "breezy"
                                            )
                                        })
                                    {
                                        if self.eval_bool_expr(raw_expr, ctx).unwrap_or(false) {
                                            weather = target;
                                        }
                                    } else if let Ok(text) = self.eval_canonical_tmpl(raw_expr, ctx)
                                    {
                                        let norm = text.trim().to_ascii_lowercase();
                                        if matches!(
                                            norm.as_str(),
                                            "sunny" | "cloudy" | "rainy" | "breezy"
                                        ) {
                                            weather = norm;
                                        }
                                    }
                                }
                                holm_ir::DioramaAspect::Warmth
                                | holm_ir::DioramaAspect::Activity => {
                                    if self.eval_bool_expr(raw_expr, ctx).unwrap_or(false)
                                        || self
                                            .eval_numeric_spec(
                                                raw_expr,
                                                ctx,
                                                "living_scene.diorama_rules.activity",
                                            )
                                            .is_ok_and(|v| v > 0.0)
                                    {
                                        beacon_lit = true;
                                    }
                                }
                            }
                        }
                        Some(crate::primitives_v10::ResolvedDioramaState {
                            day_phase: crate::primitives_v10::resolve_day_phase(local_hour)
                                .to_string(),
                            weather,
                            flourish_level,
                            beacon_lit,
                        })
                    }
                    _ => None,
                };
                let resolved_title = title
                    .as_deref()
                    .map(|t| self.eval_tmpl(t, ctx).unwrap_or_else(|_| t.to_string()));
                let resolved_caption = caption
                    .as_deref()
                    .map(|c| self.eval_tmpl(c, ctx).unwrap_or_else(|_| c.to_string()));
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::LivingScene {
                        scene_kind: *scene_kind,
                        vector_frame,
                        diorama_state,
                        title: resolved_title,
                        caption: resolved_caption,
                        tone: *tone,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::CreativeCanvas {
                canvas_kind,
                title,
                base_attachment_id,
                on_save_sketch,
                on_move_item,
                ..
            } => {
                let resolved_save = on_save_sketch
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                let resolved_move = on_move_item
                    .as_ref()
                    .and_then(|b| self.resolve_binding(b, ctx).ok());
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::CreativeCanvas {
                        canvas_kind: *canvas_kind,
                        title: title.clone(),
                        base_attachment_id: base_attachment_id.clone(),
                        on_save_sketch: resolved_save,
                        on_move_item: resolved_move,
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::CodeDiff {
                title,
                file_path,
                language,
                view_mode,
                source_query,
                diff_text,
                before_text,
                after_text,
                diff_field,
                before_field,
                after_field,
                file_path_field,
                language_field,
                max_lines,
                empty_message,
            } => {
                let resolved_title = title
                    .as_deref()
                    .map(|t| self.eval_tmpl(t, ctx).unwrap_or_else(|_| t.to_string()));
                let first_row = source_query
                    .as_deref()
                    .and_then(parse_query_data_ref)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .and_then(|rows| rows.first());
                let field_str = |fname: Option<&str>| -> Option<String> {
                    let f = fname?;
                    first_row.and_then(|r| r.get(f)).and_then(|v| match v {
                        HolmValue::Null => None,
                        HolmValue::Text(s) => Some(s.clone()),
                        other => Some(other.to_string()),
                    })
                };
                let resolved_file_path = field_str(file_path_field.as_deref())
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        file_path
                            .as_deref()
                            .map(|p| self.eval_tmpl(p, ctx).unwrap_or_else(|_| p.to_string()))
                    });
                let mut eval_dev_text = |raw: Option<&str>| -> Option<String> {
                    let s = raw?;
                    let trimmed = s.trim();
                    if trimmed.starts_with("{{") && trimmed.ends_with("}}") {
                        self.eval_tmpl(trimmed, ctx)
                            .ok()
                            .or_else(|| Some(s.to_string()))
                    } else {
                        Some(s.to_string())
                    }
                };
                let resolved_lang = field_str(language_field.as_deref())
                    .or_else(|| language.clone())
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "plain".to_string());
                let resolved_mode = view_mode
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| s == "unified" || s == "split")
                    .unwrap_or_else(|| "unified".to_string());
                let limit = max_lines.unwrap_or(crate::dev_primitives::DEFAULT_CODE_DIFF_MAX_LINES);

                let resolved_diff_str = field_str(diff_field.as_deref())
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        eval_dev_text(diff_text.as_deref()).filter(|s| !s.trim().is_empty())
                    });
                let resolved_before = field_str(before_field.as_deref())
                    .or_else(|| eval_dev_text(before_text.as_deref()));
                let resolved_after = field_str(after_field.as_deref())
                    .or_else(|| eval_dev_text(after_text.as_deref()));

                let computed = if let Some(raw) = resolved_diff_str {
                    crate::dev_primitives::parse_unified_diff(&raw, limit)
                } else if resolved_before.is_some() || resolved_after.is_some() {
                    crate::dev_primitives::compute_text_diff(
                        resolved_before.as_deref().unwrap_or(""),
                        resolved_after.as_deref().unwrap_or(""),
                        limit,
                    )
                } else {
                    crate::dev_primitives::ResolvedCodeDiff {
                        lines: Vec::new(),
                        additions: 0,
                        deletions: 0,
                        total_lines: 0,
                        truncated: false,
                        raw_diff: String::new(),
                    }
                };
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::CodeDiff {
                        title: resolved_title,
                        file_path: resolved_file_path,
                        language: resolved_lang,
                        view_mode: resolved_mode,
                        lines: computed.lines,
                        additions: computed.additions,
                        deletions: computed.deletions,
                        total_lines: computed.total_lines,
                        truncated: computed.truncated,
                        raw_diff: computed.raw_diff,
                        empty_message: empty_message.clone(),
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::LogStream {
                title,
                source_query,
                entries,
                raw_log,
                log_field,
                timestamp_field,
                level_field,
                group_field,
                message_field,
                detail_field,
                default_collapsed,
                show_level_filter,
                max_lines,
                empty_message,
            } => {
                let resolved_title = title
                    .as_deref()
                    .map(|t| self.eval_tmpl(t, ctx).unwrap_or_else(|_| t.to_string()));
                let limit =
                    max_lines.unwrap_or(crate::dev_primitives::DEFAULT_LOG_STREAM_MAX_LINES);
                let rows_opt = source_query
                    .as_deref()
                    .and_then(parse_query_data_ref)
                    .and_then(|qid| self.evaluated.rows(qid));

                let computed = if let (Some(rows), Some(msg_f)) =
                    (rows_opt.filter(|r| !r.is_empty()), message_field.as_deref())
                {
                    let val_str = |row: &BTreeMap<String, HolmValue>, f: &str| -> Option<String> {
                        row.get(f).and_then(|v| match v {
                            HolmValue::Null => None,
                            HolmValue::Text(s) => Some(s.clone()),
                            other => Some(other.to_string()),
                        })
                    };
                    let static_entries: Vec<holm_ir::LogStreamStaticEntry> = rows
                        .iter()
                        .filter_map(|row| {
                            let message = val_str(row, msg_f)?;
                            Some(holm_ir::LogStreamStaticEntry {
                                timestamp: timestamp_field.as_deref().and_then(|f| val_str(row, f)),
                                level: level_field.as_deref().and_then(|f| val_str(row, f)),
                                group: group_field.as_deref().and_then(|f| val_str(row, f)),
                                message,
                                detail: detail_field.as_deref().and_then(|f| val_str(row, f)),
                            })
                        })
                        .collect();
                    crate::dev_primitives::resolve_static_log_entries(&static_entries, limit)
                } else if let (Some(rows), Some(log_f)) =
                    (rows_opt.filter(|r| !r.is_empty()), log_field.as_deref())
                {
                    let raw_text = rows
                        .first()
                        .and_then(|row| row.get(log_f))
                        .and_then(|v| match v {
                            HolmValue::Null => None,
                            HolmValue::Text(s) => Some(s.clone()),
                            other => Some(other.to_string()),
                        })
                        .unwrap_or_default();
                    if raw_text.trim().is_empty() && !entries.is_empty() {
                        crate::dev_primitives::resolve_static_log_entries(entries, limit)
                    } else if raw_text.trim().is_empty() {
                        if let Some(fallback_raw) = raw_log.as_deref() {
                            crate::dev_primitives::parse_raw_log_stream(fallback_raw, limit)
                        } else {
                            crate::dev_primitives::parse_raw_log_stream("", limit)
                        }
                    } else {
                        crate::dev_primitives::parse_raw_log_stream(&raw_text, limit)
                    }
                } else if !entries.is_empty() {
                    crate::dev_primitives::resolve_static_log_entries(entries, limit)
                } else if let Some(raw) = raw_log.as_deref() {
                    let trimmed = raw.trim();
                    let effective = if trimmed.starts_with("{{") && trimmed.ends_with("}}") {
                        self.eval_tmpl(trimmed, ctx)
                            .unwrap_or_else(|_| raw.to_string())
                    } else {
                        raw.to_string()
                    };
                    crate::dev_primitives::parse_raw_log_stream(&effective, limit)
                } else {
                    crate::dev_primitives::parse_raw_log_stream("", limit)
                };

                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::LogStream {
                        title: resolved_title,
                        entries: computed.entries,
                        default_collapsed: default_collapsed.unwrap_or(false),
                        show_level_filter: show_level_filter.unwrap_or(true),
                        info_count: computed.info_count,
                        warn_count: computed.warn_count,
                        error_count: computed.error_count,
                        success_count: computed.success_count,
                        truncated: computed.truncated,
                        raw_log: computed.raw_log,
                        empty_message: empty_message.clone(),
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::JsonTree {
                title,
                source_query,
                json_field,
                json_text,
                initial_expand_depth,
                searchable,
                max_nodes,
                empty_message,
            } => {
                let resolved_title = title
                    .as_deref()
                    .map(|t| self.eval_tmpl(t, ctx).unwrap_or_else(|_| t.to_string()));
                let limit = max_nodes.unwrap_or(crate::dev_primitives::DEFAULT_JSON_TREE_MAX_NODES);
                let first_row = source_query
                    .as_deref()
                    .and_then(parse_query_data_ref)
                    .and_then(|qid| self.evaluated.rows(qid))
                    .and_then(|rows| rows.first());

                let computed = if let (Some(row), Some(field)) = (first_row, json_field.as_deref())
                {
                    let raw_opt = row.get(field).and_then(|v| match v {
                        HolmValue::Null => None,
                        HolmValue::Text(s) => Some(s.clone()),
                        other => Some(other.to_string()),
                    });
                    if let Some(raw) = raw_opt.filter(|s| !s.trim().is_empty()) {
                        crate::dev_primitives::parse_json_tree(&raw, limit)
                    } else if let Some(fallback) = json_text.as_deref() {
                        crate::dev_primitives::parse_json_tree(fallback, limit)
                    } else {
                        crate::dev_primitives::parse_json_tree("", limit)
                    }
                } else if let Some(row) = first_row {
                    let mut map = serde_json::Map::new();
                    for (k, v) in row {
                        if !k.starts_with('_') {
                            map.insert(
                                k.clone(),
                                serde_json::to_value(v).unwrap_or(serde_json::Value::Null),
                            );
                        }
                    }
                    crate::dev_primitives::flatten_json_value(
                        &serde_json::Value::Object(map),
                        limit,
                    )
                } else if let Some(raw) = json_text.as_deref() {
                    let trimmed = raw.trim();
                    let effective = if trimmed.starts_with("{{") && trimmed.ends_with("}}") {
                        self.eval_tmpl(trimmed, ctx)
                            .unwrap_or_else(|_| raw.to_string())
                    } else {
                        raw.to_string()
                    };
                    crate::dev_primitives::parse_json_tree(&effective, limit)
                } else {
                    crate::dev_primitives::parse_json_tree("", limit)
                };

                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::JsonTree {
                        title: resolved_title,
                        nodes: computed.nodes,
                        initial_expand_depth: initial_expand_depth
                            .unwrap_or(crate::dev_primitives::DEFAULT_JSON_TREE_EXPAND_DEPTH),
                        searchable: searchable.unwrap_or(true),
                        root_summary: computed.root_summary,
                        raw_json: computed.raw_json,
                        parse_error: computed.parse_error,
                        truncated: computed.truncated,
                        empty_message: empty_message.clone(),
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::ArtifactCanvas {
                title,
                mode,
                items,
                checks,
                allow_pin_annotations,
                empty_message,
            } => {
                let resolved_title = title
                    .as_deref()
                    .map(|t| self.eval_tmpl(t, ctx).unwrap_or_else(|_| t.to_string()));
                let normalized_mode = mode
                    .as_deref()
                    .map(|m| m.trim().to_ascii_lowercase())
                    .filter(|m| matches!(m.as_str(), "single" | "compare" | "gallery"))
                    .unwrap_or_else(|| "single".to_string());
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::ArtifactCanvas {
                        title: resolved_title,
                        mode: normalized_mode,
                        items: items
                            .iter()
                            .map(crate::dev_primitives::ResolvedArtifactCanvasItem::from)
                            .collect(),
                        checks: checks
                            .iter()
                            .map(crate::dev_primitives::ResolvedArtifactCheckItem::from)
                            .collect(),
                        allow_pin_annotations: allow_pin_annotations.unwrap_or(true),
                        empty_message: empty_message.clone(),
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::NodeGraph {
                title,
                layout,
                direction,
                nodes,
                edges,
                selectable,
                empty_message,
            } => {
                let resolved_title = title
                    .as_deref()
                    .map(|t| self.eval_tmpl(t, ctx).unwrap_or_else(|_| t.to_string()));
                let normalized_layout = layout
                    .as_deref()
                    .map(|l| l.trim().to_ascii_lowercase())
                    .filter(|l| matches!(l.as_str(), "dag" | "state" | "layers"))
                    .unwrap_or_else(|| "dag".to_string());
                let normalized_direction = direction
                    .as_deref()
                    .map(|d| d.trim().to_ascii_lowercase())
                    .filter(|d| matches!(d.as_str(), "lr" | "tb"))
                    .unwrap_or_else(|| "lr".to_string());
                let (resolved_nodes, resolved_edges, layer_count) =
                    crate::dev_primitives::resolve_node_graph(nodes, edges);
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::NodeGraph {
                        title: resolved_title,
                        layout: normalized_layout,
                        direction: normalized_direction,
                        nodes: resolved_nodes,
                        edges: resolved_edges,
                        layer_count,
                        selectable: selectable.unwrap_or(false),
                        empty_message: empty_message.clone(),
                    },
                    Vec::new(),
                )
            }
            ViewNodeKind::IntervalTrack {
                title,
                mode,
                total_ms,
                unit_label,
                intervals,
                empty_message,
            } => {
                let resolved_title = title
                    .as_deref()
                    .map(|t| self.eval_tmpl(t, ctx).unwrap_or_else(|_| t.to_string()));
                let normalized_mode = mode
                    .as_deref()
                    .map(|m| m.trim().to_ascii_lowercase())
                    .filter(|m| matches!(m.as_str(), "waterfall" | "swimlane" | "gantt"))
                    .unwrap_or_else(|| "waterfall".to_string());
                let (resolved_intervals, computed_total) =
                    crate::dev_primitives::resolve_interval_track(intervals, *total_ms);
                self.push_node(
                    ir_node_id,
                    row_key,
                    FlatNodeKind::IntervalTrack {
                        title: resolved_title,
                        mode: normalized_mode,
                        total_ms: computed_total,
                        unit_label: unit_label.clone(),
                        intervals: resolved_intervals,
                        empty_message: empty_message.clone(),
                    },
                    Vec::new(),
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
                .eval_canonical_tmpl(trimmed, ctx)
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
            node_style: None,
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
                                spark_data: None,
                                target: None,
                                variant: None,
                            },
                            cross_filter: None,
                            node_style: None,
                            tone_expr: None,
                        },
                        ViewNode {
                            id: "ext_metric".to_string(),
                            column: None,
                            kind: ViewNodeKind::MetricCard {
                                label: "本月支出".to_string(),
                                value: "{{queries.ext_ledger.total}}".to_string(),
                                subtitle: None,
                                tone: None,
                                spark_data: None,
                                target: None,
                                variant: None,
                            },
                            cross_filter: None,
                            node_style: None,
                            tone_expr: None,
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
                            cross_filter: None,
                            node_style: None,
                            tone_expr: None,
                        },
                    ],
                    archetype: None,
                    layout_explicit: false,
                },
                cross_filter: None,
                node_style: None,
                tone_expr: None,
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
                cover_attachment_id: None,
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

    #[test]
    fn record_row_bare_field_name_fallback_renders_legacy_islands() {
        let storage = HolmStorage::open_in_memory().unwrap();
        let ir: IslandIr = serde_json::from_value(serde_json::json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "creative_studio",
                "name": "全能创意工作室",
                "icon": "sparkles",
                "accent": "indigo"
            },
            "schema": {
                "entities": {
                    "projects": {
                        "fields": {
                            "title": { "field_type": "text", "required": true },
                            "status": { "field_type": "text", "required": true }
                        }
                    }
                }
            },
            "queries": {
                "all_projects": { "entity": "projects" }
            },
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "工作室",
                    "children": [
                        {
                            "id": "proj_list",
                            "type": "list",
                            "data": "queries.all_projects",
                            "item_template": {
                                "id": "proj_row",
                                "type": "record_row",
                                "title": "title",
                                "badge": "status",
                                "trailing": "非字段字面量"
                            },
                            "empty_state": {
                                "id": "proj_empty",
                                "type": "empty_state",
                                "title": "暂无项目"
                            }
                        }
                    ]
                }
            },
            "actions": {}
        }))
        .unwrap();

        storage
            .create_island(
                "creative_studio",
                "全能创意工作室",
                &serde_json::to_string(&ir).unwrap(),
                "init",
                NOW_MS,
            )
            .unwrap();
        let mut payload = BTreeMap::new();
        payload.insert("title".to_string(), serde_json::json!("海报设计"));
        payload.insert("status".to_string(), serde_json::json!("进行中"));
        storage
            .insert_record(
                "creative_studio",
                "projects",
                1,
                payload,
                &holm_storage::IndexSlotBinding::default(),
                NOW_MS,
            )
            .unwrap();

        let arena = build_resolved_arena(
            &ir,
            &storage,
            "creative_studio",
            "home",
            &BTreeMap::new(),
            &BTreeMap::new(),
            EvalClock::new(NOW_MS, TZ_OFFSET),
            1,
            None,
        )
        .unwrap();

        assert!(arena.nodes.iter().any(|n| {
            matches!(
                &n.kind,
                FlatNodeKind::RecordRow { title, badge, trailing, .. }
                if title == "海报设计"
                    && badge.as_deref() == Some("进行中")
                    && trailing.as_deref() == Some("非字段字面量")
            )
        }));
    }

    #[test]
    fn creative_primitives_resolve_bare_fields_and_trim_dangling_separators() {
        let storage = holm_storage::HolmStorage::open_in_memory().unwrap();
        let ir: IslandIr = serde_json::from_value(serde_json::json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "creative_studio_all",
                "name": "全能创意工作室",
                "icon": "sparkles",
                "accent": "amber"
            },
            "schema": {
                "entities": {
                    "projects": {
                        "fields": {
                            "title": { "field_type": "text", "required": true },
                            "notes": { "field_type": "text" },
                            "status": { "field_type": "enum", "enum_values": ["构思中", "进行中", "已完成"], "required": true },
                            "priority": { "field_type": "number" },
                            "effort": { "field_type": "number" },
                            "logged_at": { "field_type": "text" },
                            "photo": { "field_type": "text" }
                        }
                    }
                }
            },
            "queries": {
                "all_projects": {
                    "entity": "projects"
                }
            },
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "创意工作室",
                    "children": [
                        {
                            "id": "cs1",
                            "type": "cover_shelf",
                            "data": "queries.all_projects",
                            "title": "title",
                            "subtitle": "notes",
                            "badge": "status",
                            "cover_field": "photo"
                        },
                        {
                            "id": "tl1",
                            "type": "timeline",
                            "data": "queries.all_projects",
                            "date_field": "logged_at",
                            "title": "title",
                            "subtitle": "notes",
                            "badge": "status",
                            "media_field": "photo"
                        },
                        {
                            "id": "kb1",
                            "type": "kanban_board",
                            "data": "queries.all_projects",
                            "group_field": "status",
                            "title": "title",
                            "subtitle": "notes",
                            "trailing": "status",
                            "on_move": { "action": "noop" }
                        },
                        {
                            "id": "qb1",
                            "type": "quadrant_board",
                            "data": "queries.all_projects",
                            "x_field": "effort",
                            "y_field": "priority",
                            "label": "title"
                        },
                        {
                            "id": "mg1",
                            "type": "media_gallery",
                            "data": "queries.all_projects",
                            "media_field": "photo",
                            "caption": "title"
                        },
                        {
                            "id": "list1",
                            "type": "list",
                            "data": "queries.all_projects",
                            "item_template": {
                                "id": "row1",
                                "type": "record_row",
                                "title": "title",
                                "subtitle": "{{status}} · {{notes}}",
                                "badge": "status"
                            },
                            "empty_state": {
                                "id": "empty1",
                                "type": "empty_state",
                                "title": "暂无项目"
                            }
                        }
                    ]
                }
            },
            "actions": {
                "noop": { "steps": [] }
            }
        }))
        .unwrap();

        storage
            .create_island(
                "creative_studio_all",
                "全能创意工作室",
                &serde_json::to_string(&ir).unwrap(),
                "init",
                NOW_MS,
            )
            .unwrap();
        let mut p1 = BTreeMap::new();
        p1.insert("title".to_string(), serde_json::json!("胶片海报设计"));
        p1.insert("notes".to_string(), serde_json::json!("周末排版完成"));
        p1.insert("status".to_string(), serde_json::json!("进行中"));
        p1.insert("priority".to_string(), serde_json::json!(8));
        p1.insert("effort".to_string(), serde_json::json!(3));
        p1.insert("logged_at".to_string(), serde_json::json!("2026-12-20"));
        p1.insert("photo".to_string(), serde_json::json!("a".repeat(64)));
        storage
            .insert_record(
                "creative_studio_all",
                "projects",
                1,
                p1,
                &holm_storage::IndexSlotBinding::default(),
                NOW_MS,
            )
            .unwrap();

        let mut p2 = BTreeMap::new();
        p2.insert("title".to_string(), serde_json::json!("复古黑胶封面"));
        p2.insert("notes".to_string(), serde_json::json!(""));
        p2.insert("status".to_string(), serde_json::json!("构思中"));
        p2.insert("priority".to_string(), serde_json::json!(6));
        p2.insert("effort".to_string(), serde_json::json!(2));
        p2.insert("logged_at".to_string(), serde_json::json!("2026-12-21"));
        p2.insert("photo".to_string(), serde_json::json!("b".repeat(64)));
        storage
            .insert_record(
                "creative_studio_all",
                "projects",
                2,
                p2,
                &holm_storage::IndexSlotBinding::default(),
                NOW_MS + 10,
            )
            .unwrap();

        let arena = build_resolved_arena(
            &ir,
            &storage,
            "creative_studio_all",
            "home",
            &BTreeMap::new(),
            &BTreeMap::new(),
            EvalClock::new(NOW_MS, TZ_OFFSET),
            1,
            None,
        )
        .unwrap();

        let forbidden = |s: &str| matches!(s, "title" | "notes" | "status");

        let cover = arena
            .nodes
            .iter()
            .find_map(|n| match &n.kind {
                FlatNodeKind::CoverShelf { items, .. } => Some(items),
                _ => None,
            })
            .expect("CoverShelf");
        assert_eq!(cover.len(), 2);
        assert!(cover.iter().any(|i| i.title == "胶片海报设计"
            && i.subtitle.as_deref() == Some("周末排版完成")
            && i.badge.as_deref() == Some("进行中")));
        assert!(cover.iter().all(|i| !forbidden(&i.title)
            && i.subtitle.as_deref().is_none_or(|s| !forbidden(s))
            && i.badge.as_deref().is_none_or(|s| !forbidden(s))));

        let timeline = arena
            .nodes
            .iter()
            .find_map(|n| match &n.kind {
                FlatNodeKind::Timeline { entries, .. } => Some(entries),
                _ => None,
            })
            .expect("Timeline");
        assert_eq!(timeline.len(), 2);
        assert!(timeline.iter().any(|e| e.title == "胶片海报设计"
            && e.subtitle.as_deref() == Some("周末排版完成")
            && e.badge.as_deref() == Some("进行中")));
        assert!(timeline.iter().all(|e| !forbidden(&e.title)));

        let kanban = arena
            .nodes
            .iter()
            .find_map(|n| match &n.kind {
                FlatNodeKind::KanbanBoard { items, .. } => Some(items),
                _ => None,
            })
            .expect("KanbanBoard");
        assert_eq!(kanban.len(), 2);
        assert!(kanban.iter().any(|i| i.title == "胶片海报设计"
            && i.subtitle.as_deref() == Some("周末排版完成")
            && i.trailing.as_deref() == Some("进行中")));
        assert!(kanban.iter().all(|i| !forbidden(&i.title)));

        let quad = arena
            .nodes
            .iter()
            .find_map(|n| match &n.kind {
                FlatNodeKind::QuadrantBoard { points, .. } => Some(points),
                _ => None,
            })
            .expect("QuadrantBoard");
        assert_eq!(quad.len(), 2);
        assert!(quad.iter().any(|p| p.label == "胶片海报设计"));
        assert!(quad.iter().all(|p| !forbidden(&p.label)));

        let gallery = arena
            .nodes
            .iter()
            .find_map(|n| match &n.kind {
                FlatNodeKind::MediaGallery { items, .. } => Some(items),
                _ => None,
            })
            .expect("MediaGallery");
        assert_eq!(gallery.len(), 2);
        assert!(gallery
            .iter()
            .any(|g| g.caption.as_deref() == Some("胶片海报设计")));
        assert!(gallery
            .iter()
            .all(|g| g.caption.as_deref().is_none_or(|c| !forbidden(c))));

        let rows: Vec<_> = arena
            .nodes
            .iter()
            .filter_map(|n| match &n.kind {
                FlatNodeKind::RecordRow {
                    title,
                    subtitle,
                    badge,
                    ..
                } => Some((title.as_str(), subtitle.as_deref(), badge.as_deref())),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 2);
        assert!(rows.contains(&(
            "胶片海报设计",
            Some("进行中 · 周末排版完成"),
            Some("进行中")
        )));
        assert!(rows.contains(&("复古黑胶封面", Some("构思中"), Some("构思中"))));

        // Direct separator trimming checks.
        assert_eq!(trim_dangling_separators("餐饮 · "), "餐饮");
        assert_eq!(trim_dangling_separators(" · 备注"), "备注");
        assert_eq!(trim_dangling_separators("A ·  · C"), "A · C");
        assert_eq!(trim_dangling_separators(" · "), "");

        // CoverShelf / Timeline static title & missing optional bare field checks.
        let mut minimal_row = BTreeMap::new();
        minimal_row.insert("_id".to_string(), HolmValue::Text("ulid_01".to_string()));
        minimal_row.insert("title".to_string(), HolmValue::Text("水彩速写".to_string()));
        let cs = crate::primitives_space::evaluate_cover_shelf(
            &crate::primitives_space::CoverShelfEvalInput {
                rows: std::slice::from_ref(&minimal_row),
                title: "作品画册",
                subtitle: Some("notes"),
                cover_field: None,
                badge: Some("status"),
                progress: None,
                columns: Some(3),
                tone: None,
            },
            &RowEvalContext::new(EvalClock::new(NOW_MS, TZ_OFFSET)),
            None,
            |_, _| None,
        );
        assert_eq!(cs.items[0].record_id, "ulid_01");
        assert_eq!(cs.items[0].title, "水彩速写");
        assert_eq!(cs.items[0].subtitle, None);
        assert_eq!(cs.items[0].badge, None);

        let qb = crate::primitives_space::evaluate_quadrant_board(
            &crate::primitives_space::QuadrantBoardEvalInput {
                rows: &[minimal_row],
                x_field: "effort",
                y_field: "impact",
                label: "{{item.title}}",
                x_min: None,
                x_max: None,
                y_min: None,
                y_max: None,
                quadrant_labels: None,
                tone: None,
            },
            &RowEvalContext::new(EvalClock::new(NOW_MS, TZ_OFFSET)),
            |_, _| None,
        );
        assert!(qb.label.is_empty());
    }

    #[test]
    fn creative_studio_heading_fallbacks_kanban_move_and_heatmap_365() {
        let storage = holm_storage::HolmStorage::open_in_memory().unwrap();
        let ir: IslandIr = serde_json::from_value(serde_json::json!({
            "ir_version": "0.5",
            "meta": {
                "island_id": "creative_e2e",
                "name": "全能创意工作室",
                "icon": "sparkles",
                "accent": "amber"
            },
            "schema": {
                "entities": {
                    "project": {
                        "fields": {
                            "title": { "field_type": "text", "required": true },
                            "notes": { "field_type": "text" },
                            "status": { "field_type": "enum", "enum_values": ["构思中", "进行中", "已完成"], "required": true },
                            "impact": { "field_type": "number" },
                            "effort": { "field_type": "number" },
                            "logged_at": { "field_type": "text" }
                        }
                    }
                }
            },
            "queries": {
                "all_projects": {
                    "entity": "project"
                }
            },
            "views": {
                "home": {
                    "id": "home_page",
                    "type": "page",
                    "title": "创意工作室",
                    "children": [
                        {
                            "id": "kb1",
                            "type": "kanban_board",
                            "data": "queries.all_projects",
                            "group_field": "status",
                            "title": "项目泳道",
                            "on_move": {
                                "action": "advance_project",
                                "params": {
                                    "record_id": "{{_id}}",
                                    "status": "{{status}}"
                                }
                            }
                        },
                        {
                            "id": "qb1",
                            "type": "quadrant_board",
                            "data": "queries.all_projects",
                            "x_field": "effort",
                            "y_field": "impact",
                            "label": "影响力 × 投入成本"
                        },
                        {
                            "id": "hm1",
                            "type": "heatmap_grid",
                            "data": "queries.all_projects",
                            "date_field": "logged_at",
                            "days": 90
                        }
                    ]
                }
            },
            "actions": {
                "advance_project": {
                    "steps": [
                        {
                            "op": "update_record",
                            "entity": "project",
                            "record_id": "expr(args.record_id)",
                            "data": {
                                "status": "expr(args.status)"
                            }
                        }
                    ]
                }
            }
        }))
        .unwrap();

        storage
            .create_island(
                "creative_e2e",
                "全能创意工作室",
                &serde_json::to_string(&ir).unwrap(),
                "init",
                NOW_MS,
            )
            .unwrap();
        let mut p1 = BTreeMap::new();
        p1.insert("title".to_string(), serde_json::json!("摄影集画册"));
        p1.insert("notes".to_string(), serde_json::json!("精选 24 张胶片"));
        p1.insert("status".to_string(), serde_json::json!("进行中"));
        p1.insert("impact".to_string(), serde_json::json!(9));
        p1.insert("effort".to_string(), serde_json::json!(4));
        p1.insert("logged_at".to_string(), serde_json::json!("2026-12-20"));
        let rec = storage
            .insert_record(
                "creative_e2e",
                "project",
                1,
                p1,
                &holm_storage::IndexSlotBinding::default(),
                NOW_MS,
            )
            .unwrap();

        let arena = build_resolved_arena(
            &ir,
            &storage,
            "creative_e2e",
            "home",
            &BTreeMap::new(),
            &BTreeMap::new(),
            EvalClock::new(NOW_MS, TZ_OFFSET),
            1,
            None,
        )
        .unwrap();

        // 1. Kanban card resolves real title & subtitle instead of static heading "项目泳道".
        let (kanban_group, kanban_items, kanban_move) = arena
            .nodes
            .iter()
            .find_map(|n| match &n.kind {
                FlatNodeKind::KanbanBoard {
                    group_field,
                    items,
                    on_move,
                    ..
                } => Some((group_field.clone(), items.clone(), on_move.clone())),
                _ => None,
            })
            .expect("KanbanBoard");
        assert_eq!(kanban_group, "status");
        assert_eq!(kanban_items[0].record_id, rec.record_id);
        assert!(!kanban_items[0].record_id.starts_with("row_"));
        assert_eq!(kanban_items[0].title, "摄影集画册");
        assert_eq!(kanban_items[0].subtitle.as_deref(), Some("精选 24 张胶片"));

        // 2. Quadrant board keeps chart title and resolves point label to real project name.
        let (quad_label, quad_points) = arena
            .nodes
            .iter()
            .find_map(|n| match &n.kind {
                FlatNodeKind::QuadrantBoard { label, points, .. } => {
                    Some((label.clone(), points.clone()))
                }
                _ => None,
            })
            .expect("QuadrantBoard");
        assert_eq!(quad_label, "影响力 × 投入成本");
        assert_eq!(quad_points[0].label, "摄影集画册");
        assert_eq!(quad_points[0].record_id, rec.record_id);

        // 3. Heatmap with IR days=90 always yields 365 cells for working Year switcher.
        let (hm_days, hm_len) = arena
            .nodes
            .iter()
            .find_map(|n| match &n.kind {
                FlatNodeKind::HeatmapGrid { days, cells, .. } => Some((*days, cells.len())),
                _ => None,
            })
            .expect("HeatmapGrid");
        assert_eq!(hm_days, 90);
        assert_eq!(hm_len, 365);

        // 4. End-to-end Kanban move uses the rendered card's record_id (from query `_id`)
        //    and updates SQLite status cleanly with zero errors.
        let move_args = crate::primitives_space::build_kanban_move_params_for_field(
            &kanban_move.params,
            &kanban_items[0].record_id,
            Some(&kanban_group),
            "已完成",
        );
        let outcome = crate::action::execute_action(
            &ir,
            &storage,
            crate::action::ActionRequest {
                island_id: "creative_e2e",
                action_id: &kanban_move.action,
                active_view_id: "home",
                args: move_args,
                form_draft: BTreeMap::new(),
                view_state: BTreeMap::new(),
                route_params: BTreeMap::new(),
                clock: EvalClock::new(NOW_MS + 100, TZ_OFFSET),
                snapshot_seq: 2,
                dry_run: false,
                cross_island_depth: 0,
            },
        )
        .expect("advance_project succeeded");
        assert!(outcome.succeeded);
        let updated = storage
            .get_record("creative_e2e", "project", &rec.record_id)
            .unwrap()
            .expect("updated record");
        assert_eq!(
            updated.payload.get("status").and_then(|v| v.as_str()),
            Some("已完成")
        );
    }
}
