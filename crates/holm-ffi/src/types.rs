use std::collections::{BTreeMap, HashMap};

use holm_agent_bridge::{ShapeMode, ShapeRequest, ShapeStep};
use holm_expr::RefreshPolicy;
use holm_ir::{
    ButtonStyle, ChangeScope, ChangeSummaryItem, ChartType, ConfirmSpec, DesktopColumn,
    DesktopLayout, FieldType, FormMode, HapticStyle, HolmValue, NodeDiffKind, PresentationMode,
    StackAlignment, TextStyle, ThresholdLine, Tone,
};
use holm_runtime::arena::ResolvedSegmentedOption;
use holm_runtime::{
    ActionOutcome, ChartPoint, FlatNodeKind, FlatResolvedNode, InsertedRecordRef, MenuBarSnapshot,
    NavigationInstruction, ResolvedActionBinding, ResolvedArena, ToastEffect,
};
use holm_storage::RevisionRow;
use holm_validator::DiagnosticError;

/// Closed scalar value type exported across UniFFI (zero `serde_json::Value`).
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum FfiHolmValue {
    Null,
    Bool { value: bool },
    Int { value: i64 },
    Float { value: f64 },
    Text { value: String },
    TimestampMs { value: i64 },
}

impl From<HolmValue> for FfiHolmValue {
    fn from(val: HolmValue) -> Self {
        match val {
            HolmValue::Null => Self::Null,
            HolmValue::Bool(value) => Self::Bool { value },
            HolmValue::Int(value) => Self::Int { value },
            HolmValue::Float(value) => Self::Float { value },
            HolmValue::Text(value) => Self::Text { value },
            HolmValue::TimestampMs(value) => Self::TimestampMs { value },
        }
    }
}

impl From<FfiHolmValue> for HolmValue {
    fn from(val: FfiHolmValue) -> Self {
        match val {
            FfiHolmValue::Null => Self::Null,
            FfiHolmValue::Bool { value } => Self::Bool(value),
            FfiHolmValue::Int { value } => Self::Int(value),
            FfiHolmValue::Float { value } => Self::Float(value),
            FfiHolmValue::Text { value } => Self::Text(value),
            FfiHolmValue::TimestampMs { value } => Self::TimestampMs(value),
        }
    }
}

pub(crate) fn holm_btree_to_ffi_map(
    map: BTreeMap<String, HolmValue>,
) -> HashMap<String, FfiHolmValue> {
    map.into_iter().map(|(k, v)| (k, v.into())).collect()
}

pub(crate) fn ffi_map_to_holm_btree(
    map: HashMap<String, FfiHolmValue>,
) -> BTreeMap<String, HolmValue> {
    map.into_iter().map(|(k, v)| (k, v.into())).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFieldType {
    Text,
    Number,
    Timestamp,
    Enum,
    Bool,
}

impl From<FieldType> for FfiFieldType {
    fn from(v: FieldType) -> Self {
        match v {
            FieldType::Text => Self::Text,
            FieldType::Number => Self::Number,
            FieldType::Timestamp => Self::Timestamp,
            FieldType::Enum => Self::Enum,
            FieldType::Bool => Self::Bool,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFormMode {
    Create,
    Edit,
}

impl From<FormMode> for FfiFormMode {
    fn from(v: FormMode) -> Self {
        match v {
            FormMode::Create => Self::Create,
            FormMode::Edit => Self::Edit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiChartType {
    Bar,
    Line,
    Area,
    Pie,
    HorizontalBar,
}

impl From<ChartType> for FfiChartType {
    fn from(v: ChartType) -> Self {
        match v {
            ChartType::Bar => Self::Bar,
            ChartType::Line => Self::Line,
            ChartType::Area => Self::Area,
            ChartType::Pie => Self::Pie,
            ChartType::HorizontalBar => Self::HorizontalBar,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDesktopLayout {
    SingleColumn,
    TwoColumn,
    Split,
}

impl From<DesktopLayout> for FfiDesktopLayout {
    fn from(v: DesktopLayout) -> Self {
        match v {
            DesktopLayout::SingleColumn => Self::SingleColumn,
            DesktopLayout::TwoColumn => Self::TwoColumn,
            DesktopLayout::Split => Self::Split,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDesktopColumn {
    Left,
    Right,
    Full,
}

impl From<DesktopColumn> for FfiDesktopColumn {
    fn from(v: DesktopColumn) -> Self {
        match v {
            DesktopColumn::Left => Self::Left,
            DesktopColumn::Right => Self::Right,
            DesktopColumn::Full => Self::Full,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiStackAlignment {
    Leading,
    Center,
    Trailing,
    Top,
    Bottom,
}

impl From<StackAlignment> for FfiStackAlignment {
    fn from(v: StackAlignment) -> Self {
        match v {
            StackAlignment::Leading => Self::Leading,
            StackAlignment::Center => Self::Center,
            StackAlignment::Trailing => Self::Trailing,
            StackAlignment::Top => Self::Top,
            StackAlignment::Bottom => Self::Bottom,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTextStyle {
    Headline,
    Subheadline,
    Body,
    Caption,
    Monospace,
}

impl From<TextStyle> for FfiTextStyle {
    fn from(v: TextStyle) -> Self {
        match v {
            TextStyle::Headline => Self::Headline,
            TextStyle::Subheadline => Self::Subheadline,
            TextStyle::Body => Self::Body,
            TextStyle::Caption => Self::Caption,
            TextStyle::Monospace => Self::Monospace,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiButtonStyle {
    Primary,
    Secondary,
    Destructive,
    Plain,
}

impl From<ButtonStyle> for FfiButtonStyle {
    fn from(v: ButtonStyle) -> Self {
        match v {
            ButtonStyle::Primary => Self::Primary,
            ButtonStyle::Secondary => Self::Secondary,
            ButtonStyle::Destructive => Self::Destructive,
            ButtonStyle::Plain => Self::Plain,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTone {
    Neutral,
    Accent,
    Positive,
    Warning,
    Danger,
}

impl From<Tone> for FfiTone {
    fn from(v: Tone) -> Self {
        match v {
            Tone::Neutral => Self::Neutral,
            Tone::Accent => Self::Accent,
            Tone::Positive => Self::Positive,
            Tone::Warning => Self::Warning,
            Tone::Danger => Self::Danger,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPresentationMode {
    Push,
    Sheet,
}

impl From<PresentationMode> for FfiPresentationMode {
    fn from(v: PresentationMode) -> Self {
        match v {
            PresentationMode::Push => Self::Push,
            PresentationMode::Sheet => Self::Sheet,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHapticStyle {
    Light,
    Medium,
    Heavy,
    Success,
    Warning,
    Error,
}

impl From<HapticStyle> for FfiHapticStyle {
    fn from(v: HapticStyle) -> Self {
        match v {
            HapticStyle::Light => Self::Light,
            HapticStyle::Medium => Self::Medium,
            HapticStyle::Heavy => Self::Heavy,
            HapticStyle::Success => Self::Success,
            HapticStyle::Warning => Self::Warning,
            HapticStyle::Error => Self::Error,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiRefreshPolicy {
    OnMinuteTick,
    OnDayBoundary,
    OnMutationOnly,
}

impl From<RefreshPolicy> for FfiRefreshPolicy {
    fn from(v: RefreshPolicy) -> Self {
        match v {
            RefreshPolicy::OnMinuteTick => Self::OnMinuteTick,
            RefreshPolicy::OnDayBoundary => Self::OnDayBoundary,
            RefreshPolicy::OnMutationOnly => Self::OnMutationOnly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDiffStatus {
    Added,
    Modified,
    Moved,
    Removed,
}

impl From<NodeDiffKind> for FfiDiffStatus {
    fn from(v: NodeDiffKind) -> Self {
        match v {
            NodeDiffKind::Added => Self::Added,
            NodeDiffKind::Modified => Self::Modified,
            NodeDiffKind::Moved => Self::Moved,
            NodeDiffKind::Removed => Self::Removed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiChangeScope {
    Meta,
    Schema,
    State,
    Query,
    Action,
    View,
}

impl From<ChangeScope> for FfiChangeScope {
    fn from(v: ChangeScope) -> Self {
        match v {
            ChangeScope::Meta => Self::Meta,
            ChangeScope::Schema => Self::Schema,
            ChangeScope::State => Self::State,
            ChangeScope::Query => Self::Query,
            ChangeScope::Action => Self::Action,
            ChangeScope::View => Self::View,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiConfirmSpec {
    pub title: String,
    pub message: Option<String>,
    pub confirm_label: Option<String>,
    pub cancel_label: Option<String>,
    pub destructive: bool,
}

impl From<ConfirmSpec> for FfiConfirmSpec {
    fn from(v: ConfirmSpec) -> Self {
        Self {
            title: v.title,
            message: v.message,
            confirm_label: v.confirm_label,
            cancel_label: v.cancel_label,
            destructive: v.destructive,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiThresholdLine {
    pub value: f64,
    pub label: Option<String>,
    pub tone: Option<FfiTone>,
}

impl From<ThresholdLine> for FfiThresholdLine {
    fn from(v: ThresholdLine) -> Self {
        Self {
            value: v.value,
            label: v.label,
            tone: v.tone.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiChartPoint {
    pub x: FfiHolmValue,
    pub x_label: String,
    pub y: f64,
}

impl From<ChartPoint> for FfiChartPoint {
    fn from(v: ChartPoint) -> Self {
        Self {
            x: v.x.into(),
            x_label: v.x_label,
            y: v.y,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiActionBinding {
    pub action: String,
    pub params: HashMap<String, FfiHolmValue>,
    pub confirm: Option<FfiConfirmSpec>,
}

impl From<ResolvedActionBinding> for FfiActionBinding {
    fn from(v: ResolvedActionBinding) -> Self {
        Self {
            action: v.action,
            params: holm_btree_to_ffi_map(v.params),
            confirm: v.confirm.map(Into::into),
        }
    }
}

/// One option of a segmented control exported across UniFFI.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiSegmentedOption {
    pub value: String,
    pub label: String,
    pub icon: Option<String>,
}

impl From<ResolvedSegmentedOption> for FfiSegmentedOption {
    fn from(v: ResolvedSegmentedOption) -> Self {
        Self {
            value: v.value,
            label: v.label,
            icon: v.icon,
        }
    }
}

/// Flat resolved node kind exported across UniFFI (zero recursion).
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum FfiFlatNodeKind {
    Page {
        title: String,
        subtitle: Option<String>,
        desktop_layout: Option<FfiDesktopLayout>,
        toolbar_indices: Vec<u32>,
    },
    Section {
        title: Option<String>,
        subtitle: Option<String>,
    },
    VStack {
        spacing: Option<u32>,
        alignment: Option<FfiStackAlignment>,
    },
    HStack {
        spacing: Option<u32>,
        alignment: Option<FfiStackAlignment>,
    },
    MetricGrid {
        columns: Option<u8>,
    },
    MetricCard {
        label: String,
        value: String,
        subtitle: Option<String>,
        tone: Option<FfiTone>,
    },
    Chart {
        chart_type: FfiChartType,
        title: Option<String>,
        y_label: Option<String>,
        threshold_line: Option<FfiThresholdLine>,
        tone: Option<FfiTone>,
        points: Vec<FfiChartPoint>,
    },
    List {
        is_empty: bool,
        on_delete_actions: Vec<Option<FfiActionBinding>>,
    },
    RecordRow {
        title: String,
        subtitle: Option<String>,
        trailing: Option<String>,
        badge: Option<String>,
        tone: Option<FfiTone>,
        progress: Option<f64>,
        on_tap: Option<FfiActionBinding>,
    },
    EmptyState {
        icon: Option<String>,
        title: String,
        subtitle: Option<String>,
        action: Option<FfiActionBinding>,
        action_label: Option<String>,
    },
    Text {
        content: String,
        style: Option<FfiTextStyle>,
        tone: Option<FfiTone>,
    },
    ActionChips,
    ChipItem {
        label: String,
        icon: Option<String>,
        active: bool,
        tone: Option<FfiTone>,
        action: FfiActionBinding,
    },
    Button {
        label: String,
        icon: Option<String>,
        style: Option<FfiButtonStyle>,
        shortcut: Option<String>,
        disabled: bool,
        action: FfiActionBinding,
    },
    IconButton {
        icon: String,
        label: String,
        shortcut: Option<String>,
        disabled: bool,
        action: FfiActionBinding,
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
        ratio: f64,
        subtitle: Option<String>,
        show_percentage: bool,
        tone: Option<FfiTone>,
    },
    SegmentedControl {
        state_key: String,
        label: Option<String>,
        current_value: String,
        options: Vec<FfiSegmentedOption>,
    },
    Form {
        entity: String,
        mode: FfiFormMode,
        record_id: Option<String>,
        submit_action: String,
        submit_label: Option<String>,
        initial_values: HashMap<String, FfiHolmValue>,
        field_defaults: HashMap<String, FfiHolmValue>,
    },
    FieldInput {
        field: String,
        field_type: Option<FfiFieldType>,
        label: String,
        placeholder: Option<String>,
        required: bool,
        min: Option<f64>,
        max: Option<f64>,
        enum_values: Option<Vec<String>>,
    },
    ErrorPlaceholder {
        code: String,
        message: String,
        suggested_fix_prompt: String,
    },
}

impl From<FlatNodeKind> for FfiFlatNodeKind {
    fn from(kind: FlatNodeKind) -> Self {
        match kind {
            FlatNodeKind::Page {
                title,
                subtitle,
                desktop_layout,
                toolbar_indices,
            } => Self::Page {
                title,
                subtitle,
                desktop_layout: desktop_layout.map(Into::into),
                toolbar_indices,
            },
            FlatNodeKind::Section { title, subtitle } => Self::Section { title, subtitle },
            FlatNodeKind::VStack { spacing, alignment } => Self::VStack {
                spacing,
                alignment: alignment.map(Into::into),
            },
            FlatNodeKind::HStack { spacing, alignment } => Self::HStack {
                spacing,
                alignment: alignment.map(Into::into),
            },
            FlatNodeKind::MetricGrid { columns } => Self::MetricGrid { columns },
            FlatNodeKind::MetricCard {
                label,
                value,
                subtitle,
                tone,
            } => Self::MetricCard {
                label,
                value,
                subtitle,
                tone: tone.map(Into::into),
            },
            FlatNodeKind::Chart {
                chart_type,
                title,
                y_label,
                threshold_line,
                tone,
                points,
            } => Self::Chart {
                chart_type: chart_type.into(),
                title,
                y_label,
                threshold_line: threshold_line.map(Into::into),
                tone: tone.map(Into::into),
                points: points.into_iter().map(Into::into).collect(),
            },
            FlatNodeKind::List {
                is_empty,
                on_delete_actions,
            } => Self::List {
                is_empty,
                on_delete_actions: on_delete_actions
                    .into_iter()
                    .map(|opt| opt.map(Into::into))
                    .collect(),
            },
            FlatNodeKind::RecordRow {
                title,
                subtitle,
                trailing,
                badge,
                tone,
                progress,
                on_tap,
            } => Self::RecordRow {
                title,
                subtitle,
                trailing,
                badge,
                tone: tone.map(Into::into),
                progress,
                on_tap: on_tap.map(Into::into),
            },
            FlatNodeKind::EmptyState {
                icon,
                title,
                subtitle,
                action,
                action_label,
            } => Self::EmptyState {
                icon,
                title,
                subtitle,
                action: action.map(Into::into),
                action_label,
            },
            FlatNodeKind::Text {
                content,
                style,
                tone,
            } => Self::Text {
                content,
                style: style.map(Into::into),
                tone: tone.map(Into::into),
            },
            FlatNodeKind::ActionChips => Self::ActionChips,
            FlatNodeKind::ChipItem {
                label,
                icon,
                active,
                tone,
                action,
            } => Self::ChipItem {
                label,
                icon,
                active,
                tone: tone.map(Into::into),
                action: action.into(),
            },
            FlatNodeKind::Button {
                label,
                icon,
                style,
                shortcut,
                disabled,
                action,
            } => Self::Button {
                label,
                icon,
                style: style.map(Into::into),
                shortcut,
                disabled,
                action: action.into(),
            },
            FlatNodeKind::IconButton {
                icon,
                label,
                shortcut,
                disabled,
                action,
            } => Self::IconButton {
                icon,
                label,
                shortcut,
                disabled,
                action: action.into(),
            },
            FlatNodeKind::SearchBar {
                state_key,
                placeholder,
                current_value,
            } => Self::SearchBar {
                state_key,
                placeholder,
                current_value,
            },
            FlatNodeKind::ProgressBar {
                label,
                current,
                target,
                ratio,
                subtitle,
                show_percentage,
                tone,
            } => Self::ProgressBar {
                label,
                current,
                target,
                ratio,
                subtitle,
                show_percentage,
                tone: tone.map(Into::into),
            },
            FlatNodeKind::SegmentedControl {
                state_key,
                label,
                current_value,
                options,
            } => Self::SegmentedControl {
                state_key,
                label,
                current_value,
                options: options.into_iter().map(Into::into).collect(),
            },
            FlatNodeKind::Form {
                entity,
                mode,
                record_id,
                submit_action,
                submit_label,
                initial_values,
                field_defaults,
            } => Self::Form {
                entity,
                mode: mode.into(),
                record_id,
                submit_action,
                submit_label,
                initial_values: holm_btree_to_ffi_map(initial_values),
                field_defaults: holm_btree_to_ffi_map(field_defaults),
            },
            FlatNodeKind::FieldInput {
                field,
                field_type,
                label,
                placeholder,
                required,
                min,
                max,
                enum_values,
            } => Self::FieldInput {
                field,
                field_type: field_type.map(Into::into),
                label,
                placeholder,
                required,
                min,
                max,
                enum_values,
            },
            FlatNodeKind::ErrorPlaceholder {
                code,
                message,
                suggested_fix_prompt,
            } => Self::ErrorPlaceholder {
                code,
                message,
                suggested_fix_prompt,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiFlatResolvedNode {
    pub ir_node_id: String,
    pub render_id: String,
    pub desktop_column: Option<FfiDesktopColumn>,
    pub kind: FfiFlatNodeKind,
    pub children_indices: Vec<u32>,
    pub diff_status: Option<FfiDiffStatus>,
}

impl From<FlatResolvedNode> for FfiFlatResolvedNode {
    fn from(n: FlatResolvedNode) -> Self {
        Self {
            ir_node_id: n.ir_node_id,
            render_id: n.render_id,
            desktop_column: n.desktop_column.map(Into::into),
            kind: n.kind.into(),
            children_indices: n.children_indices,
            diff_status: n.diff_status.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiResolvedArena {
    pub snapshot_seq: u64,
    pub refresh_policy: FfiRefreshPolicy,
    pub root_index: u32,
    pub nodes: Vec<FfiFlatResolvedNode>,
}

impl From<ResolvedArena> for FfiResolvedArena {
    fn from(a: ResolvedArena) -> Self {
        Self {
            snapshot_seq: a.snapshot_seq,
            refresh_policy: a.refresh_policy.into(),
            root_index: a.root_index,
            nodes: a.nodes.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiIslandSummary {
    pub island_id: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: String,
    pub accent: String,
    pub head_rev_id: String,
    pub schema_rev: i64,
    pub record_count: u64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiIslandSnapshot {
    pub island_id: String,
    pub head_rev_id: String,
    pub schema_rev: i64,
    pub view_id: String,
    pub resolved_state: HashMap<String, FfiHolmValue>,
    pub arena: FfiResolvedArena,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiMenuBarSnapshot {
    pub island_id: String,
    pub island_name: String,
    pub accent: String,
    pub sf_symbol: String,
    pub pill_icon: Option<String>,
    pub pill_text: String,
    pub arena: FfiResolvedArena,
}

impl From<MenuBarSnapshot> for FfiMenuBarSnapshot {
    fn from(v: MenuBarSnapshot) -> Self {
        Self {
            island_id: v.island_id,
            island_name: v.island_name,
            accent: v.accent,
            sf_symbol: v.sf_symbol,
            pill_icon: v.pill_icon,
            pill_text: v.pill_text,
            arena: v.arena.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiActionRequest {
    pub island_id: String,
    pub action_id: String,
    pub active_view_id: String,
    pub args: HashMap<String, FfiHolmValue>,
    pub form_draft: HashMap<String, FfiHolmValue>,
    pub view_state: HashMap<String, FfiHolmValue>,
    pub route_params: HashMap<String, FfiHolmValue>,
    pub snapshot_seq: u64,
    pub now_ms: i64,
    pub tz_offset_secs: i32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum FfiNavigationInstruction {
    Navigate {
        view_id: String,
        presentation: FfiPresentationMode,
        params: HashMap<String, FfiHolmValue>,
    },
    Dismiss,
}

impl From<NavigationInstruction> for FfiNavigationInstruction {
    fn from(v: NavigationInstruction) -> Self {
        match v {
            NavigationInstruction::Navigate {
                view_id,
                presentation,
                params,
            } => Self::Navigate {
                view_id,
                presentation: presentation.into(),
                params: holm_btree_to_ffi_map(params),
            },
            NavigationInstruction::Dismiss => Self::Dismiss,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiToastEffect {
    pub message: String,
    pub tone: Option<FfiTone>,
}

impl From<ToastEffect> for FfiToastEffect {
    fn from(v: ToastEffect) -> Self {
        Self {
            message: v.message,
            tone: v.tone.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiInsertedRecordRef {
    pub entity_id: String,
    pub record_id: String,
}

impl From<InsertedRecordRef> for FfiInsertedRecordRef {
    fn from(v: InsertedRecordRef) -> Self {
        Self {
            entity_id: v.entity_id,
            record_id: v.record_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiActionOutcome {
    pub succeeded: bool,
    pub new_state: HashMap<String, FfiHolmValue>,
    pub field_errors: HashMap<String, String>,
    pub navigation: Vec<FfiNavigationInstruction>,
    pub toasts: Vec<FfiToastEffect>,
    pub haptics: Vec<FfiHapticStyle>,
    pub mutated: bool,
    pub inserted_records: Vec<FfiInsertedRecordRef>,
    pub had_delete: bool,
    pub cross_island_nav: Option<crate::archipelago::FfiCrossIslandNavigation>,
    pub cross_island_outcomes: Vec<crate::archipelago::FfiCrossIslandStepOutcome>,
    pub resolved_arena: Option<FfiResolvedArena>,
}

impl From<ActionOutcome> for FfiActionOutcome {
    fn from(v: ActionOutcome) -> Self {
        Self {
            succeeded: v.succeeded,
            new_state: holm_btree_to_ffi_map(v.new_state),
            field_errors: v.field_errors.into_iter().collect(),
            navigation: v.navigation.into_iter().map(Into::into).collect(),
            toasts: v.toasts.into_iter().map(Into::into).collect(),
            haptics: v.haptics.into_iter().map(Into::into).collect(),
            mutated: v.mutated,
            inserted_records: v.inserted_records.into_iter().map(Into::into).collect(),
            had_delete: v.had_delete,
            cross_island_nav: v.cross_island_nav.map(Into::into),
            cross_island_outcomes: v
                .cross_island_outcomes
                .into_iter()
                .map(Into::into)
                .collect(),
            resolved_arena: v.resolved_arena.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiShapeMode {
    PatchIsland {
        island_id: String,
        selected_ir_node_id: Option<String>,
    },
    CreateIsland,
}

impl From<FfiShapeMode> for ShapeMode {
    fn from(v: FfiShapeMode) -> Self {
        match v {
            FfiShapeMode::PatchIsland {
                island_id,
                selected_ir_node_id,
            } => Self::PatchIsland {
                island_id,
                selected_ir_node_id,
            },
            FfiShapeMode::CreateIsland => Self::CreateIsland,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiShapeRequest {
    pub mode: FfiShapeMode,
    pub instruction: String,
    #[uniffi(default = true)]
    pub inject_memories: bool,
}

impl From<FfiShapeRequest> for ShapeRequest {
    fn from(v: FfiShapeRequest) -> Self {
        Self {
            mode: v.mode.into(),
            instruction: v.instruction,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiffSummaryCounts {
    pub added: u32,
    pub modified: u32,
    pub moved: u32,
    pub removed: u32,
    pub schema_changed: u32,
}

impl From<holm_ir::DiffSummaryCounts> for FfiDiffSummaryCounts {
    fn from(v: holm_ir::DiffSummaryCounts) -> Self {
        Self {
            added: v.added,
            modified: v.modified,
            moved: v.moved,
            removed: v.removed,
            schema_changed: v.schema_changed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiShapeStage {
    UnderstandingIntent,
    GeneratingStructure,
    ValidatingGates,
    RenderingPreview,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiChangeSummaryItem {
    pub scope: FfiChangeScope,
    pub target_id: String,
    pub kind: FfiDiffStatus,
    pub description: String,
}

impl From<ChangeSummaryItem> for FfiChangeSummaryItem {
    fn from(v: ChangeSummaryItem) -> Self {
        Self {
            scope: v.scope.into(),
            target_id: v.target_id,
            kind: v.kind.into(),
            description: v.description,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiagnosticError {
    pub gate: u8,
    pub path: String,
    pub code: String,
    pub expected: String,
    pub actual: String,
    pub hint: String,
}

impl From<DiagnosticError> for FfiDiagnosticError {
    fn from(v: DiagnosticError) -> Self {
        Self {
            gate: v.gate,
            path: v.path,
            code: v.code,
            expected: v.expected,
            actual: v.actual,
            hint: v.hint,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiUnsupportedAlternative {
    pub label: String,
    pub prompt: String,
}

impl From<holm_ir::UnsupportedAlternative> for FfiUnsupportedAlternative {
    fn from(v: holm_ir::UnsupportedAlternative) -> Self {
        Self {
            label: v.label,
            prompt: v.prompt,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum FfiShapeStep {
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
        change_items: Vec<FfiChangeSummaryItem>,
        diff_counts: FfiDiffSummaryCounts,
        preview_arena: FfiResolvedArena,
        degradation_note: Option<String>,
    },
    UnsupportedCapability {
        reason: String,
        alternatives: Vec<FfiUnsupportedAlternative>,
    },
    Failed {
        message: String,
        diagnostics: Vec<FfiDiagnosticError>,
    },
}

impl From<ShapeStep> for FfiShapeStep {
    fn from(v: ShapeStep) -> Self {
        match v {
            ShapeStep::NeedLlm {
                session_id,
                attempt,
                stage_label,
                system_prompt,
                user_prompt,
            } => Self::NeedLlm {
                session_id,
                attempt,
                stage_label,
                system_prompt,
                user_prompt,
            },
            ShapeStep::ReadyForPreview {
                session_id,
                summary,
                change_items,
                preview_arena,
                degradation_note,
            } => {
                let diff_counts = holm_ir::count_diff_summary(&change_items).into();
                Self::ReadyForPreview {
                    session_id,
                    summary,
                    change_items: change_items.into_iter().map(Into::into).collect(),
                    diff_counts,
                    preview_arena: preview_arena.into(),
                    degradation_note,
                }
            }
            ShapeStep::UnsupportedCapability {
                reason,
                alternatives,
            } => Self::UnsupportedCapability {
                reason,
                alternatives: alternatives.into_iter().map(Into::into).collect(),
            },
            ShapeStep::Failed {
                message,
                diagnostics,
            } => Self::Failed {
                message,
                diagnostics: diagnostics.into_iter().map(Into::into).collect(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiRevisionInfo {
    pub rev_id: String,
    pub island_id: String,
    pub parent_rev_id: Option<String>,
    pub schema_rev: i64,
    pub summary: String,
    pub created_at: i64,
}

impl From<RevisionRow> for FfiRevisionInfo {
    fn from(v: RevisionRow) -> Self {
        Self {
            rev_id: v.rev_id,
            island_id: v.island_id,
            parent_rev_id: v.parent_rev_id,
            schema_rev: v.schema_rev,
            summary: v.summary,
            created_at: v.created_at,
        }
    }
}
