use std::collections::{BTreeMap, HashMap};

use holm_agent_bridge::{ShapeMode, ShapeRequest, ShapeStep};
use holm_expr::RefreshPolicy;
use holm_ir::{
    ButtonStyle, ChangeScope, ChangeSummaryItem, ChartType, ConfirmSpec, DesktopColumn,
    DesktopLayout, FieldInputRole, FieldInputStyle, FieldType, FormMode, FormPresentation,
    FrameTabSpec, HapticStyle, HolmValue, LiveVectorPreset, NodeDiffKind, NodeEmphasis, NodeMotion,
    NodePattern, NodeShape, NodeSpan, NodeStyle, NodeSurface, PageArchetype, PickerStyle,
    PresentationMode, StackAlignment, TextStyle, ThresholdLine, TimerMode, Tone, ViewLensMode,
    ViewLensSpec,
};
use holm_runtime::arena::ResolvedSegmentedOption;
use holm_runtime::{
    ActionOutcome, ChartPoint, ComparePairItem, CoverItem, FilmstripItem, FlatNodeKind,
    FlatResolvedNode, HeatmapCell, InsertedRecordRef, KanbanColumnMeta, KanbanItem,
    MediaGalleryItem, MenuBarSnapshot, NavigationInstruction, PickerCandidate, PinboardPin,
    QuadrantPoint, ResolvedActionBinding, ResolvedArena, ResolvedPromptStarterItem, StampCell,
    TimelineEntry, ToastEffect,
};
use holm_storage::{McpAuditLogEntry, McpIslandPermission, RevisionRow, StoredThemePack};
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
    Theme,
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
            ChangeScope::Theme => Self::Theme,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTimerMode {
    Countdown,
    Stopwatch,
}

impl From<TimerMode> for FfiTimerMode {
    fn from(v: TimerMode) -> Self {
        match v {
            TimerMode::Countdown => Self::Countdown,
            TimerMode::Stopwatch => Self::Stopwatch,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPickerStyle {
    Wheel,
    BlindBox,
}

impl From<PickerStyle> for FfiPickerStyle {
    fn from(v: PickerStyle) -> Self {
        match v {
            PickerStyle::Wheel => Self::Wheel,
            PickerStyle::BlindBox => Self::BlindBox,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiHeatmapCell {
    pub date_iso: String,
    pub count: u32,
    pub value: f64,
    pub level: u8,
}

impl From<HeatmapCell> for FfiHeatmapCell {
    fn from(v: HeatmapCell) -> Self {
        Self {
            date_iso: v.date_iso,
            count: v.count,
            value: v.value,
            level: v.level,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiTimelineEntry {
    pub record_id: String,
    pub date_label: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub badge: Option<String>,
    pub attachment_id: Option<String>,
    pub on_tap: Option<FfiActionBinding>,
}

impl From<TimelineEntry> for FfiTimelineEntry {
    fn from(v: TimelineEntry) -> Self {
        Self {
            record_id: v.record_id,
            date_label: v.date_label,
            title: v.title,
            subtitle: v.subtitle,
            badge: v.badge,
            attachment_id: v.attachment_id,
            on_tap: v.on_tap.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiCoverItem {
    pub record_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub cover_attachment_id: Option<String>,
    pub cover_seed: String,
    pub badge: Option<String>,
    pub progress: Option<f64>,
    pub on_tap: Option<FfiActionBinding>,
}

impl From<CoverItem> for FfiCoverItem {
    fn from(v: CoverItem) -> Self {
        Self {
            record_id: v.record_id,
            title: v.title,
            subtitle: v.subtitle,
            cover_attachment_id: v.cover_attachment_id,
            cover_seed: v.cover_seed,
            badge: v.badge,
            progress: v.progress,
            on_tap: v.on_tap.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiKanbanColumnMeta {
    pub key: String,
    pub label: String,
    pub count: u32,
}

impl From<KanbanColumnMeta> for FfiKanbanColumnMeta {
    fn from(v: KanbanColumnMeta) -> Self {
        Self {
            key: v.key,
            label: v.label,
            count: v.count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiKanbanItem {
    pub column_key: String,
    pub record_id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub trailing: Option<String>,
    pub on_tap: Option<FfiActionBinding>,
}

impl From<KanbanItem> for FfiKanbanItem {
    fn from(v: KanbanItem) -> Self {
        Self {
            column_key: v.column_key,
            record_id: v.record_id,
            title: v.title,
            subtitle: v.subtitle,
            trailing: v.trailing,
            on_tap: v.on_tap.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiQuadrantPoint {
    pub record_id: String,
    pub label: String,
    pub x_norm: f64,
    pub y_norm: f64,
    pub raw_x: f64,
    pub raw_y: f64,
    pub on_tap: Option<FfiActionBinding>,
}

impl From<QuadrantPoint> for FfiQuadrantPoint {
    fn from(v: QuadrantPoint) -> Self {
        Self {
            record_id: v.record_id,
            label: v.label,
            x_norm: v.x_norm,
            y_norm: v.y_norm,
            raw_x: v.raw_x,
            raw_y: v.raw_y,
            on_tap: v.on_tap.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiStampCell {
    pub date_iso: String,
    pub stamped: bool,
    pub label: String,
}

impl From<StampCell> for FfiStampCell {
    fn from(v: StampCell) -> Self {
        Self {
            date_iso: v.date_iso,
            stamped: v.stamped,
            label: v.label,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPickerCandidate {
    pub id: String,
    pub label: String,
    pub value: String,
}

impl From<PickerCandidate> for FfiPickerCandidate {
    fn from(v: PickerCandidate) -> Self {
        Self {
            id: v.id,
            label: v.label,
            value: v.value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiMediaGalleryItem {
    pub record_id: String,
    pub attachment_id: Option<String>,
    pub caption: Option<String>,
    pub date_label: Option<String>,
    pub has_thumb: bool,
    pub on_tap: Option<FfiActionBinding>,
}

impl From<MediaGalleryItem> for FfiMediaGalleryItem {
    fn from(v: MediaGalleryItem) -> Self {
        Self {
            record_id: v.record_id,
            attachment_id: v.attachment_id,
            caption: v.caption,
            date_label: v.date_label,
            has_thumb: v.has_thumb,
            on_tap: v.on_tap.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiPinboardPin {
    pub record_id: String,
    pub label: String,
    pub note: Option<String>,
    pub x_norm: f64,
    pub y_norm: f64,
    pub tone: Option<FfiTone>,
    pub on_tap: Option<FfiActionBinding>,
}

impl From<PinboardPin> for FfiPinboardPin {
    fn from(v: PinboardPin) -> Self {
        Self {
            record_id: v.record_id,
            label: v.label,
            note: v.note,
            x_norm: v.x_norm,
            y_norm: v.y_norm,
            tone: v.tone.map(Into::into),
            on_tap: v.on_tap.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiFilmstripItem {
    pub record_id: String,
    pub attachment_id: Option<String>,
    pub date_label: String,
    pub caption: Option<String>,
    pub has_thumb: bool,
    pub on_tap: Option<FfiActionBinding>,
}

impl From<FilmstripItem> for FfiFilmstripItem {
    fn from(v: FilmstripItem) -> Self {
        Self {
            record_id: v.record_id,
            attachment_id: v.attachment_id,
            date_label: v.date_label,
            caption: v.caption,
            has_thumb: v.has_thumb,
            on_tap: v.on_tap.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFormPresentation {
    Compact,
    InlineComposer,
    NaturalDraft,
}

impl From<FormPresentation> for FfiFormPresentation {
    fn from(v: FormPresentation) -> Self {
        match v {
            FormPresentation::Compact => Self::Compact,
            FormPresentation::InlineComposer => Self::InlineComposer,
            FormPresentation::NaturalDraft => Self::NaturalDraft,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFieldInputStyle {
    Auto,
    Text,
    Multiline,
    Segmented,
    Pills,
    Dropdown,
}

impl From<FieldInputStyle> for FfiFieldInputStyle {
    fn from(v: FieldInputStyle) -> Self {
        match v {
            FieldInputStyle::Auto => Self::Auto,
            FieldInputStyle::Text => Self::Text,
            FieldInputStyle::Multiline => Self::Multiline,
            FieldInputStyle::Segmented => Self::Segmented,
            FieldInputStyle::Pills => Self::Pills,
            FieldInputStyle::Dropdown => Self::Dropdown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiFieldInputRole {
    Default,
    Title,
    Body,
    Meta,
}

impl From<FieldInputRole> for FfiFieldInputRole {
    fn from(v: FieldInputRole) -> Self {
        match v {
            FieldInputRole::Default => Self::Default,
            FieldInputRole::Title => Self::Title,
            FieldInputRole::Body => Self::Body,
            FieldInputRole::Meta => Self::Meta,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiPromptStarterItem {
    pub id: String,
    pub badge: Option<String>,
    pub title: String,
    pub hint: Option<String>,
    pub prefill_json: String,
    pub target_form_id: Option<String>,
}

impl From<ResolvedPromptStarterItem> for FfiPromptStarterItem {
    fn from(v: ResolvedPromptStarterItem) -> Self {
        Self {
            id: v.id,
            badge: v.badge,
            title: v.title,
            hint: v.hint,
            prefill_json: v.prefill_json,
            target_form_id: v.target_form_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiComparePairItem {
    pub record_id: String,
    pub before_attachment_id: Option<String>,
    pub after_attachment_id: Option<String>,
    pub before_text: Option<String>,
    pub after_text: Option<String>,
    pub date_label: Option<String>,
    pub title: Option<String>,
}

impl From<ComparePairItem> for FfiComparePairItem {
    fn from(v: ComparePairItem) -> Self {
        Self {
            record_id: v.record_id,
            before_attachment_id: v.before_attachment_id,
            after_attachment_id: v.after_attachment_id,
            before_text: v.before_text,
            after_text: v.after_text,
            date_label: v.date_label,
            title: v.title,
        }
    }
}

/// Flat macro layout archetype for `Page` exported across UniFFI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiPageArchetype {
    HeroCockpit,
    EditorialMagazine,
    ArtifactCard,
    JourneyPath,
    WorkbenchSplit,
}

impl From<PageArchetype> for FfiPageArchetype {
    fn from(v: PageArchetype) -> Self {
        match v {
            PageArchetype::HeroCockpit => Self::HeroCockpit,
            PageArchetype::EditorialMagazine => Self::EditorialMagazine,
            PageArchetype::ArtifactCard => Self::ArtifactCard,
            PageArchetype::JourneyPath => Self::JourneyPath,
            PageArchetype::WorkbenchSplit => Self::WorkbenchSplit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNodeSurface {
    Inherit,
    Card,
    Tinted,
    Translucent,
    Outlined,
    Inverted,
}

impl From<NodeSurface> for FfiNodeSurface {
    fn from(v: NodeSurface) -> Self {
        match v {
            NodeSurface::Inherit => Self::Inherit,
            NodeSurface::Card => Self::Card,
            NodeSurface::Tinted => Self::Tinted,
            NodeSurface::Translucent => Self::Translucent,
            NodeSurface::Outlined => Self::Outlined,
            NodeSurface::Inverted => Self::Inverted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNodeEmphasis {
    Subtle,
    Default,
    Elevated,
    Hero,
}

impl From<NodeEmphasis> for FfiNodeEmphasis {
    fn from(v: NodeEmphasis) -> Self {
        match v {
            NodeEmphasis::Subtle => Self::Subtle,
            NodeEmphasis::Default => Self::Default,
            NodeEmphasis::Elevated => Self::Elevated,
            NodeEmphasis::Hero => Self::Hero,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNodeShape {
    ThemeDefault,
    Sharp,
    Rounded,
    Pill,
    Chamfer,
}

impl From<NodeShape> for FfiNodeShape {
    fn from(v: NodeShape) -> Self {
        match v {
            NodeShape::ThemeDefault => Self::ThemeDefault,
            NodeShape::Sharp => Self::Sharp,
            NodeShape::Rounded => Self::Rounded,
            NodeShape::Pill => Self::Pill,
            NodeShape::Chamfer => Self::Chamfer,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNodeSpan {
    One,
    Two,
    Full,
}

impl From<NodeSpan> for FfiNodeSpan {
    fn from(v: NodeSpan) -> Self {
        match v {
            NodeSpan::One => Self::One,
            NodeSpan::Two => Self::Two,
            NodeSpan::Full => Self::Full,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNodePattern {
    None,
    Dots,
    Grid,
    Diagonal,
    PaperGrain,
    LinenWeave,
    HalftoneSoft,
    TerrazzoSubtle,
}

impl From<NodePattern> for FfiNodePattern {
    fn from(v: NodePattern) -> Self {
        match v {
            NodePattern::None => Self::None,
            NodePattern::Dots => Self::Dots,
            NodePattern::Grid => Self::Grid,
            NodePattern::Diagonal => Self::Diagonal,
            NodePattern::PaperGrain => Self::PaperGrain,
            NodePattern::LinenWeave => Self::LinenWeave,
            NodePattern::HalftoneSoft => Self::HalftoneSoft,
            NodePattern::TerrazzoSubtle => Self::TerrazzoSubtle,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiNodeMotion {
    None,
    Spring,
    Float,
    Pulse,
}

impl From<NodeMotion> for FfiNodeMotion {
    fn from(v: NodeMotion) -> Self {
        match v {
            NodeMotion::None => Self::None,
            NodeMotion::Spring => Self::Spring,
            NodeMotion::Float => Self::Float,
            NodeMotion::Pulse => Self::Pulse,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiNodeStyle {
    pub surface: FfiNodeSurface,
    pub emphasis: FfiNodeEmphasis,
    pub shape: FfiNodeShape,
    pub span: FfiNodeSpan,
    pub row_span: Option<u8>,
    pub pattern: FfiNodePattern,
    pub motion: FfiNodeMotion,
}

impl From<NodeStyle> for FfiNodeStyle {
    fn from(v: NodeStyle) -> Self {
        Self {
            surface: v.surface.into(),
            emphasis: v.emphasis.into(),
            shape: v.shape.into(),
            span: v.span.into(),
            row_span: v.row_span,
            pattern: v.pattern.into(),
            motion: v.motion.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiFrameTabSpec {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
}

impl From<FrameTabSpec> for FfiFrameTabSpec {
    fn from(v: FrameTabSpec) -> Self {
        Self {
            id: v.id,
            label: v.label,
            icon: v.icon,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiViewLensMode {
    Kanban,
    Quadrant,
    Shelf,
    Timeline,
    List,
}

impl From<ViewLensMode> for FfiViewLensMode {
    fn from(v: ViewLensMode) -> Self {
        match v {
            ViewLensMode::Kanban => Self::Kanban,
            ViewLensMode::Quadrant => Self::Quadrant,
            ViewLensMode::Shelf => Self::Shelf,
            ViewLensMode::Timeline => Self::Timeline,
            ViewLensMode::List => Self::List,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiViewLensSpec {
    pub id: String,
    pub label: String,
    pub icon: Option<String>,
    pub mode: FfiViewLensMode,
    pub group_field: Option<String>,
    pub x_field: Option<String>,
    pub y_field: Option<String>,
    pub cover_field: Option<String>,
    pub date_field: Option<String>,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub badge: Option<String>,
}

impl From<ViewLensSpec> for FfiViewLensSpec {
    fn from(v: ViewLensSpec) -> Self {
        Self {
            id: v.id,
            label: v.label,
            icon: v.icon,
            mode: v.mode.into(),
            group_field: v.group_field,
            x_field: v.x_field,
            y_field: v.y_field,
            cover_field: v.cover_field,
            date_field: v.date_field,
            title: v.title,
            subtitle: v.subtitle,
            badge: v.badge,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiPlotBandRange {
    pub low: f64,
    pub high: f64,
}

impl From<holm_runtime::PlotBandRange> for FfiPlotBandRange {
    fn from(v: holm_runtime::PlotBandRange) -> Self {
        Self {
            low: v.low,
            high: v.high,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiPlotReferenceLine {
    pub value: f64,
    pub label: Option<String>,
    pub tone: Option<FfiTone>,
    pub dashed: bool,
}

impl From<holm_ir::PlotReferenceLine> for FfiPlotReferenceLine {
    fn from(v: holm_ir::PlotReferenceLine) -> Self {
        Self {
            value: v.value,
            label: v.label,
            tone: v.tone.map(Into::into),
            dashed: v.dashed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiResolvedPlotAnnotation {
    pub index: u32,
    pub label: String,
    pub tone: FfiTone,
}

impl From<holm_runtime::primitives_v10::ResolvedPlotAnnotation> for FfiResolvedPlotAnnotation {
    fn from(v: holm_runtime::primitives_v10::ResolvedPlotAnnotation) -> Self {
        Self {
            index: v.index as u32,
            label: v.label,
            tone: v.tone.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiSettledPebble {
    pub record_id: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    pub rotation: f64,
    pub tone: FfiTone,
}

impl From<holm_runtime::primitives_v10::SettledPebble> for FfiSettledPebble {
    fn from(v: holm_runtime::primitives_v10::SettledPebble) -> Self {
        Self {
            record_id: v.record_id,
            label: v.label,
            x: v.x,
            y: v.y,
            radius: v.radius,
            rotation: v.rotation,
            tone: v.tone.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiLiveVectorPreset {
    LiquidCup,
    SproutPot,
    BudgetOrb,
}

impl From<LiveVectorPreset> for FfiLiveVectorPreset {
    fn from(v: LiveVectorPreset) -> Self {
        match v {
            LiveVectorPreset::LiquidCup => Self::LiquidCup,
            LiveVectorPreset::SproutPot => Self::SproutPot,
            LiveVectorPreset::BudgetOrb => Self::BudgetOrb,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiResolvedLiveVectorFrame {
    pub preset: FfiLiveVectorPreset,
    pub value: f64,
    pub max_value: f64,
    pub ratio: f64,
    pub stage: u8,
    pub tone: FfiTone,
}

impl From<holm_runtime::primitives_v10::ResolvedLiveVectorFrame> for FfiResolvedLiveVectorFrame {
    fn from(v: holm_runtime::primitives_v10::ResolvedLiveVectorFrame) -> Self {
        Self {
            preset: v.preset.into(),
            value: v.value,
            max_value: v.max_value,
            ratio: v.ratio,
            stage: v.stage,
            tone: v.tone.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiResolvedDioramaState {
    pub day_phase: String,
    pub weather: String,
    pub flourish_level: u8,
    pub beacon_lit: bool,
}

impl From<holm_runtime::primitives_v10::ResolvedDioramaState> for FfiResolvedDioramaState {
    fn from(v: holm_runtime::primitives_v10::ResolvedDioramaState) -> Self {
        Self {
            day_phase: v.day_phase,
            weather: v.weather,
            flourish_level: v.flourish_level,
            beacon_lit: v.beacon_lit,
        }
    }
}

/// Flat resolved node kind exported across UniFFI (zero recursion).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiDiffLineKind {
    Context,
    Added,
    Removed,
    HunkHeader,
    FileHeader,
}

impl From<holm_runtime::DiffLineKind> for FfiDiffLineKind {
    fn from(v: holm_runtime::DiffLineKind) -> Self {
        match v {
            holm_runtime::DiffLineKind::Context => Self::Context,
            holm_runtime::DiffLineKind::Added => Self::Added,
            holm_runtime::DiffLineKind::Removed => Self::Removed,
            holm_runtime::DiffLineKind::HunkHeader => Self::HunkHeader,
            holm_runtime::DiffLineKind::FileHeader => Self::FileHeader,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDiffLine {
    pub kind: FfiDiffLineKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
}

impl From<holm_runtime::ResolvedDiffLine> for FfiDiffLine {
    fn from(v: holm_runtime::ResolvedDiffLine) -> Self {
        Self {
            kind: v.kind.into(),
            old_line: v.old_line,
            new_line: v.new_line,
            text: v.text,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiLogLevel {
    Debug,
    Info,
    Warn,
    Error,
    Success,
}

impl From<holm_runtime::LogLevel> for FfiLogLevel {
    fn from(v: holm_runtime::LogLevel) -> Self {
        match v {
            holm_runtime::LogLevel::Debug => Self::Debug,
            holm_runtime::LogLevel::Info => Self::Info,
            holm_runtime::LogLevel::Warn => Self::Warn,
            holm_runtime::LogLevel::Error => Self::Error,
            holm_runtime::LogLevel::Success => Self::Success,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiLogStreamEntry {
    pub id: String,
    pub timestamp: Option<String>,
    pub level: FfiLogLevel,
    pub group: Option<String>,
    pub message: String,
    pub detail: Option<String>,
}

impl From<holm_runtime::ResolvedLogStreamEntry> for FfiLogStreamEntry {
    fn from(v: holm_runtime::ResolvedLogStreamEntry) -> Self {
        Self {
            id: v.id,
            timestamp: v.timestamp,
            level: v.level.into(),
            group: v.group,
            message: v.message,
            detail: v.detail,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiJsonValueKind {
    Object,
    Array,
    String,
    Number,
    Bool,
    Null,
}

impl From<holm_runtime::JsonValueKind> for FfiJsonValueKind {
    fn from(v: holm_runtime::JsonValueKind) -> Self {
        match v {
            holm_runtime::JsonValueKind::Object => Self::Object,
            holm_runtime::JsonValueKind::Array => Self::Array,
            holm_runtime::JsonValueKind::String => Self::String,
            holm_runtime::JsonValueKind::Number => Self::Number,
            holm_runtime::JsonValueKind::Bool => Self::Bool,
            holm_runtime::JsonValueKind::Null => Self::Null,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiJsonTreeNode {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub depth: u32,
    pub path: String,
    pub key: Option<String>,
    pub value_kind: FfiJsonValueKind,
    pub value_text: String,
    pub child_count: u32,
}

impl From<holm_runtime::ResolvedJsonTreeNode> for FfiJsonTreeNode {
    fn from(v: holm_runtime::ResolvedJsonTreeNode) -> Self {
        Self {
            id: v.id,
            parent_id: v.parent_id,
            depth: v.depth,
            path: v.path,
            key: v.key,
            value_kind: v.value_kind.into(),
            value_text: v.value_text,
            child_count: v.child_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiArtifactCanvasItem {
    pub id: String,
    pub label: String,
    pub attachment_id: Option<String>,
    pub local_image_path: Option<String>,
    pub before_attachment_id: Option<String>,
    pub before_local_image_path: Option<String>,
    pub before_label: Option<String>,
    pub after_label: Option<String>,
    pub caption: Option<String>,
}

impl From<holm_runtime::ResolvedArtifactCanvasItem> for FfiArtifactCanvasItem {
    fn from(v: holm_runtime::ResolvedArtifactCanvasItem) -> Self {
        Self {
            id: v.id,
            label: v.label,
            attachment_id: v.attachment_id,
            local_image_path: v.local_image_path,
            before_attachment_id: v.before_attachment_id,
            before_local_image_path: v.before_local_image_path,
            before_label: v.before_label,
            after_label: v.after_label,
            caption: v.caption,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiArtifactCheckItem {
    pub id: String,
    pub label: String,
    pub status: String,
    pub detail: Option<String>,
}

impl From<holm_runtime::ResolvedArtifactCheckItem> for FfiArtifactCheckItem {
    fn from(v: holm_runtime::ResolvedArtifactCheckItem) -> Self {
        Self {
            id: v.id,
            label: v.label,
            status: v.status,
            detail: v.detail,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiNodeGraphNode {
    pub id: String,
    pub label: String,
    pub subtitle: Option<String>,
    pub group: Option<String>,
    pub status: String,
    pub detail: Option<String>,
    pub badges: Vec<String>,
    pub layer: u32,
    pub order_in_layer: u32,
}

impl From<holm_runtime::ResolvedNodeGraphNode> for FfiNodeGraphNode {
    fn from(v: holm_runtime::ResolvedNodeGraphNode) -> Self {
        Self {
            id: v.id,
            label: v.label,
            subtitle: v.subtitle,
            group: v.group,
            status: v.status,
            detail: v.detail,
            badges: v.badges,
            layer: v.layer,
            order_in_layer: v.order_in_layer,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiNodeGraphEdge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub style: String,
}

impl From<holm_runtime::ResolvedNodeGraphEdge> for FfiNodeGraphEdge {
    fn from(v: holm_runtime::ResolvedNodeGraphEdge) -> Self {
        Self {
            from: v.from,
            to: v.to,
            label: v.label,
            style: v.style,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiIntervalEntry {
    pub id: String,
    pub parent_id: Option<String>,
    pub lane: Option<String>,
    pub label: String,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub status: String,
    pub metric_badge: Option<String>,
    pub detail: Option<String>,
    pub depth: u32,
    pub has_children: bool,
}

impl From<holm_runtime::ResolvedIntervalEntry> for FfiIntervalEntry {
    fn from(v: holm_runtime::ResolvedIntervalEntry) -> Self {
        Self {
            id: v.id,
            parent_id: v.parent_id,
            lane: v.lane,
            label: v.label,
            start_ms: v.start_ms,
            duration_ms: v.duration_ms,
            status: v.status,
            metric_badge: v.metric_badge,
            detail: v.detail,
            depth: v.depth,
            has_children: v.has_children,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum FfiFlatNodeKind {
    Page {
        title: String,
        subtitle: Option<String>,
        desktop_layout: Option<FfiDesktopLayout>,
        toolbar_indices: Vec<u32>,
        archetype: Option<FfiPageArchetype>,
        layout_explicit: bool,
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
        sortable: bool,
        sort_entity: Option<String>,
        sort_field: Option<String>,
        row_record_ids: Vec<String>,
        reorder_disabled_reason: Option<String>,
        unfiltered_total_count: u32,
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
        starter_prompts: Vec<FfiPromptStarterItem>,
    },
    Text {
        content: String,
        style: Option<FfiTextStyle>,
        tone: Option<FfiTone>,
    },
    ActionChips {
        custom_label: Option<String>,
        custom_form_node_index: Option<u32>,
    },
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
        presentation: FfiFormPresentation,
        collapsible: bool,
        trigger_label: Option<String>,
        ai_assist_label: Option<String>,
        sample_prompts: Vec<String>,
        system_fields: Vec<String>,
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
        enum_labels: HashMap<String, String>,
        input_style: FfiFieldInputStyle,
        role: FfiFieldInputRole,
    },
    HeatmapGrid {
        title: Option<String>,
        days: u32,
        scale_max: f64,
        tone: Option<FfiTone>,
        cells: Vec<FfiHeatmapCell>,
        on_day_tap: Option<FfiActionBinding>,
    },
    LiveTimer {
        title: Option<String>,
        mode: FfiTimerMode,
        default_seconds: u32,
        preset_seconds: Vec<u32>,
        tone: Option<FfiTone>,
        on_complete: Option<FfiActionBinding>,
    },
    Timeline {
        date_field: String,
        tone: Option<FfiTone>,
        is_empty: bool,
        entries: Vec<FfiTimelineEntry>,
        title: String,
    },
    CoverShelf {
        columns: u8,
        tone: Option<FfiTone>,
        is_empty: bool,
        items: Vec<FfiCoverItem>,
        title: String,
    },
    KanbanBoard {
        group_field: String,
        tone: Option<FfiTone>,
        columns: Vec<FfiKanbanColumnMeta>,
        items: Vec<FfiKanbanItem>,
        on_move: FfiActionBinding,
    },
    QuadrantBoard {
        label: String,
        quadrant_labels: Vec<String>,
        tone: Option<FfiTone>,
        points: Vec<FfiQuadrantPoint>,
    },
    StampGrid {
        title: Option<String>,
        target_count: u32,
        current_streak: u32,
        longest_streak: u32,
        stamp_icon: String,
        tone: Option<FfiTone>,
        cells: Vec<FfiStampCell>,
        on_stamp: Option<FfiActionBinding>,
    },
    RandomPicker {
        title: Option<String>,
        button_label: String,
        style: FfiPickerStyle,
        tone: Option<FfiTone>,
        candidates: Vec<FfiPickerCandidate>,
        on_pick: Option<FfiActionBinding>,
    },
    MediaGallery {
        columns: u8,
        is_empty: bool,
        items: Vec<FfiMediaGalleryItem>,
        on_add: Option<FfiActionBinding>,
    },
    ImagePinboard {
        title: Option<String>,
        base_attachment_id: Option<String>,
        pins: Vec<FfiPinboardPin>,
        on_pin_add: Option<FfiActionBinding>,
    },
    Filmstrip {
        title: Option<String>,
        tone: Option<FfiTone>,
        items: Vec<FfiFilmstripItem>,
    },
    CompareSlider {
        title: Option<String>,
        before_label: Option<String>,
        after_label: Option<String>,
        allow_export_card: bool,
        dual_record_mode: bool,
        pairs: Vec<FfiComparePairItem>,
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
        tone: Option<FfiTone>,
        on_change: Option<FfiActionBinding>,
    },
    LayoutFrame {
        frame_kind: String,
        columns: Option<u8>,
        state_key: Option<String>,
        data: Option<String>,
        tabs: Vec<FfiFrameTabSpec>,
        lenses: Vec<FfiViewLensSpec>,
        snap: Option<bool>,
    },
    VisualPlot {
        mark: String,
        title: Option<String>,
        y_label: Option<String>,
        tone: Option<FfiTone>,
        cross_filter_key: Option<String>,
        points: Vec<FfiChartPoint>,
        band_ranges: Vec<FfiPlotBandRange>,
        reference_lines: Vec<FfiPlotReferenceLine>,
        annotations: Vec<FfiResolvedPlotAnnotation>,
        on_select: Option<FfiActionBinding>,
    },
    PebbleJar {
        title: Option<String>,
        jar_shape: String,
        shake_enabled: bool,
        pebbles: Vec<FfiSettledPebble>,
        overflow_count: u32,
        on_pebble_tap: Option<FfiActionBinding>,
    },
    LivingScene {
        scene_kind: String,
        vector_frame: Option<FfiResolvedLiveVectorFrame>,
        diorama_state: Option<FfiResolvedDioramaState>,
        title: Option<String>,
        caption: Option<String>,
        tone: Option<FfiTone>,
    },
    CreativeCanvas {
        canvas_kind: String,
        title: Option<String>,
        base_attachment_id: Option<String>,
        on_save_sketch: Option<FfiActionBinding>,
        on_move_item: Option<FfiActionBinding>,
    },
    CodeDiff {
        title: Option<String>,
        file_path: Option<String>,
        language: String,
        view_mode: String,
        lines: Vec<FfiDiffLine>,
        additions: u32,
        deletions: u32,
        total_lines: u32,
        truncated: bool,
        raw_diff: String,
        empty_message: Option<String>,
    },
    LogStream {
        title: Option<String>,
        entries: Vec<FfiLogStreamEntry>,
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
        nodes: Vec<FfiJsonTreeNode>,
        initial_expand_depth: u32,
        searchable: bool,
        root_summary: String,
        raw_json: String,
        parse_error: Option<String>,
        truncated: bool,
        empty_message: Option<String>,
    },
    ArtifactCanvas {
        title: Option<String>,
        mode: String,
        items: Vec<FfiArtifactCanvasItem>,
        checks: Vec<FfiArtifactCheckItem>,
        allow_pin_annotations: bool,
        empty_message: Option<String>,
    },
    NodeGraph {
        title: Option<String>,
        layout: String,
        direction: String,
        nodes: Vec<FfiNodeGraphNode>,
        edges: Vec<FfiNodeGraphEdge>,
        layer_count: u32,
        selectable: bool,
        empty_message: Option<String>,
    },
    IntervalTrack {
        title: Option<String>,
        mode: String,
        total_ms: u64,
        unit_label: Option<String>,
        intervals: Vec<FfiIntervalEntry>,
        empty_message: Option<String>,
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
                archetype,
                layout_explicit,
            } => Self::Page {
                title,
                subtitle,
                desktop_layout: desktop_layout.map(Into::into),
                toolbar_indices,
                archetype: archetype.map(Into::into),
                layout_explicit,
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
                sortable,
                sort_entity,
                sort_field,
                row_record_ids,
                reorder_disabled_reason,
                unfiltered_total_count,
            } => Self::List {
                is_empty,
                on_delete_actions: on_delete_actions
                    .into_iter()
                    .map(|opt| opt.map(Into::into))
                    .collect(),
                sortable,
                sort_entity,
                sort_field,
                row_record_ids,
                reorder_disabled_reason,
                unfiltered_total_count,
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
                starter_prompts,
            } => Self::EmptyState {
                icon,
                title,
                subtitle,
                action: action.map(Into::into),
                action_label,
                starter_prompts: starter_prompts.into_iter().map(Into::into).collect(),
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
            FlatNodeKind::ActionChips {
                custom_label,
                custom_form_node_index,
            } => Self::ActionChips {
                custom_label,
                custom_form_node_index,
            },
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
                presentation,
                collapsible,
                trigger_label,
                ai_assist_label,
                sample_prompts,
                system_fields,
            } => Self::Form {
                entity,
                mode: mode.into(),
                record_id,
                submit_action,
                submit_label,
                initial_values: holm_btree_to_ffi_map(initial_values),
                field_defaults: holm_btree_to_ffi_map(field_defaults),
                presentation: presentation.into(),
                collapsible,
                trigger_label,
                ai_assist_label,
                sample_prompts,
                system_fields,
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
                enum_labels,
                input_style,
                role,
            } => Self::FieldInput {
                field,
                field_type: field_type.map(Into::into),
                label,
                placeholder,
                required,
                min,
                max,
                enum_values,
                enum_labels: enum_labels.into_iter().collect(),
                input_style: input_style.into(),
                role: role.into(),
            },
            FlatNodeKind::HeatmapGrid {
                title,
                days,
                scale_max,
                tone,
                cells,
                on_day_tap,
            } => Self::HeatmapGrid {
                title,
                days,
                scale_max,
                tone: tone.map(Into::into),
                cells: cells.into_iter().map(Into::into).collect(),
                on_day_tap: on_day_tap.map(Into::into),
            },
            FlatNodeKind::LiveTimer {
                title,
                mode,
                default_seconds,
                preset_seconds,
                tone,
                on_complete,
            } => Self::LiveTimer {
                title,
                mode: mode.into(),
                default_seconds,
                preset_seconds,
                tone: tone.map(Into::into),
                on_complete: on_complete.map(Into::into),
            },
            FlatNodeKind::Timeline {
                title,
                date_field,
                tone,
                is_empty,
                entries,
            } => Self::Timeline {
                date_field,
                tone: tone.map(Into::into),
                is_empty,
                entries: entries.into_iter().map(Into::into).collect(),
                title,
            },
            FlatNodeKind::CoverShelf {
                title,
                columns,
                tone,
                is_empty,
                items,
            } => Self::CoverShelf {
                columns,
                tone: tone.map(Into::into),
                is_empty,
                items: items.into_iter().map(Into::into).collect(),
                title,
            },
            FlatNodeKind::KanbanBoard {
                group_field,
                tone,
                columns,
                items,
                on_move,
            } => Self::KanbanBoard {
                group_field,
                tone: tone.map(Into::into),
                columns: columns.into_iter().map(Into::into).collect(),
                items: items.into_iter().map(Into::into).collect(),
                on_move: on_move.into(),
            },
            FlatNodeKind::QuadrantBoard {
                label,
                quadrant_labels,
                tone,
                points,
            } => Self::QuadrantBoard {
                label,
                quadrant_labels,
                tone: tone.map(Into::into),
                points: points.into_iter().map(Into::into).collect(),
            },
            FlatNodeKind::StampGrid {
                title,
                target_count,
                current_streak,
                longest_streak,
                stamp_icon,
                tone,
                cells,
                on_stamp,
            } => Self::StampGrid {
                title,
                target_count,
                current_streak,
                longest_streak,
                stamp_icon,
                tone: tone.map(Into::into),
                cells: cells.into_iter().map(Into::into).collect(),
                on_stamp: on_stamp.map(Into::into),
            },
            FlatNodeKind::RandomPicker {
                title,
                button_label,
                style,
                tone,
                candidates,
                on_pick,
            } => Self::RandomPicker {
                title,
                button_label,
                style: style.into(),
                tone: tone.map(Into::into),
                candidates: candidates.into_iter().map(Into::into).collect(),
                on_pick: on_pick.map(Into::into),
            },
            FlatNodeKind::MediaGallery {
                columns,
                is_empty,
                items,
                on_add,
            } => Self::MediaGallery {
                columns,
                is_empty,
                items: items.into_iter().map(Into::into).collect(),
                on_add: on_add.map(Into::into),
            },
            FlatNodeKind::ImagePinboard {
                title,
                base_attachment_id,
                pins,
                on_pin_add,
            } => Self::ImagePinboard {
                title,
                base_attachment_id,
                pins: pins.into_iter().map(Into::into).collect(),
                on_pin_add: on_pin_add.map(Into::into),
            },
            FlatNodeKind::Filmstrip { title, tone, items } => Self::Filmstrip {
                title,
                tone: tone.map(Into::into),
                items: items.into_iter().map(Into::into).collect(),
            },
            FlatNodeKind::CompareSlider {
                title,
                before_label,
                after_label,
                allow_export_card,
                dual_record_mode,
                pairs,
            } => Self::CompareSlider {
                title,
                before_label,
                after_label,
                allow_export_card,
                dual_record_mode,
                pairs: pairs.into_iter().map(Into::into).collect(),
            },
            FlatNodeKind::TactileDial {
                field,
                state_key,
                label,
                value,
                min,
                max,
                step,
                unit,
                tone,
                on_change,
            } => Self::TactileDial {
                field,
                state_key,
                label,
                value,
                min,
                max,
                step,
                unit,
                tone: tone.map(Into::into),
                on_change: on_change.map(Into::into),
            },
            FlatNodeKind::LayoutFrame {
                frame_kind,
                columns,
                state_key,
                data,
                tabs,
                lenses,
                snap,
            } => Self::LayoutFrame {
                frame_kind: match frame_kind {
                    holm_ir::LayoutFrameKind::BentoGrid => "bento_grid",
                    holm_ir::LayoutFrameKind::Tabs => "tabs",
                    holm_ir::LayoutFrameKind::Carousel => "carousel",
                    holm_ir::LayoutFrameKind::ViewLens => "view_lens",
                }
                .to_string(),
                columns,
                state_key,
                data,
                tabs: tabs.into_iter().map(Into::into).collect(),
                lenses: lenses.into_iter().map(Into::into).collect(),
                snap,
            },
            FlatNodeKind::VisualPlot {
                mark,
                title,
                y_label,
                tone,
                cross_filter_key,
                points,
                band_ranges,
                reference_lines,
                annotations,
                on_select,
            } => Self::VisualPlot {
                mark: match mark {
                    holm_ir::PlotMark::Bar => "bar",
                    holm_ir::PlotMark::Line => "line",
                    holm_ir::PlotMark::Area => "area",
                    holm_ir::PlotMark::Point => "point",
                    holm_ir::PlotMark::Arc => "arc",
                    holm_ir::PlotMark::Lollipop => "lollipop",
                    holm_ir::PlotMark::Band => "band",
                }
                .to_string(),
                title,
                y_label,
                tone: tone.map(Into::into),
                cross_filter_key,
                points: points.into_iter().map(Into::into).collect(),
                band_ranges: band_ranges.into_iter().map(Into::into).collect(),
                reference_lines: reference_lines.into_iter().map(Into::into).collect(),
                annotations: annotations.into_iter().map(Into::into).collect(),
                on_select: on_select.map(Into::into),
            },
            FlatNodeKind::PebbleJar {
                title,
                jar_shape,
                shake_enabled,
                pebbles,
                overflow_count,
                on_pebble_tap,
            } => Self::PebbleJar {
                title,
                jar_shape: match jar_shape {
                    holm_ir::JarShape::Mason => "mason",
                    holm_ir::JarShape::Flask => "flask",
                    holm_ir::JarShape::Pill => "pill",
                }
                .to_string(),
                shake_enabled,
                pebbles: pebbles.into_iter().map(Into::into).collect(),
                overflow_count: overflow_count as u32,
                on_pebble_tap: on_pebble_tap.map(Into::into),
            },
            FlatNodeKind::LivingScene {
                scene_kind,
                vector_frame,
                diorama_state,
                title,
                caption,
                tone,
            } => Self::LivingScene {
                scene_kind: match scene_kind {
                    holm_ir::LivingSceneKind::LiveVector => "live_vector",
                    holm_ir::LivingSceneKind::LivingDiorama => "living_diorama",
                }
                .to_string(),
                vector_frame: vector_frame.map(Into::into),
                diorama_state: diorama_state.map(Into::into),
                title,
                caption,
                tone: tone.map(Into::into),
            },
            FlatNodeKind::CreativeCanvas {
                canvas_kind,
                title,
                base_attachment_id,
                on_save_sketch,
                on_move_item,
                ..
            } => Self::CreativeCanvas {
                canvas_kind: match canvas_kind {
                    holm_ir::CreativeCanvasKind::Moodboard => "moodboard",
                    holm_ir::CreativeCanvasKind::NativeSketch => "native_sketch",
                }
                .to_string(),
                title,
                base_attachment_id,
                on_save_sketch: on_save_sketch.map(Into::into),
                on_move_item: on_move_item.map(Into::into),
            },
            FlatNodeKind::CodeDiff {
                title,
                file_path,
                language,
                view_mode,
                lines,
                additions,
                deletions,
                total_lines,
                truncated,
                raw_diff,
                empty_message,
            } => Self::CodeDiff {
                title,
                file_path,
                language,
                view_mode,
                lines: lines.into_iter().map(Into::into).collect(),
                additions,
                deletions,
                total_lines,
                truncated,
                raw_diff,
                empty_message,
            },
            FlatNodeKind::LogStream {
                title,
                entries,
                default_collapsed,
                show_level_filter,
                info_count,
                warn_count,
                error_count,
                success_count,
                truncated,
                raw_log,
                empty_message,
            } => Self::LogStream {
                title,
                entries: entries.into_iter().map(Into::into).collect(),
                default_collapsed,
                show_level_filter,
                info_count,
                warn_count,
                error_count,
                success_count,
                truncated,
                raw_log,
                empty_message,
            },
            FlatNodeKind::JsonTree {
                title,
                nodes,
                initial_expand_depth,
                searchable,
                root_summary,
                raw_json,
                parse_error,
                truncated,
                empty_message,
            } => Self::JsonTree {
                title,
                nodes: nodes.into_iter().map(Into::into).collect(),
                initial_expand_depth,
                searchable,
                root_summary,
                raw_json,
                parse_error,
                truncated,
                empty_message,
            },
            FlatNodeKind::ArtifactCanvas {
                title,
                mode,
                items,
                checks,
                allow_pin_annotations,
                empty_message,
            } => Self::ArtifactCanvas {
                title,
                mode,
                items: items.into_iter().map(Into::into).collect(),
                checks: checks.into_iter().map(Into::into).collect(),
                allow_pin_annotations,
                empty_message,
            },
            FlatNodeKind::NodeGraph {
                title,
                layout,
                direction,
                nodes,
                edges,
                layer_count,
                selectable,
                empty_message,
            } => Self::NodeGraph {
                title,
                layout,
                direction,
                nodes: nodes.into_iter().map(Into::into).collect(),
                edges: edges.into_iter().map(Into::into).collect(),
                layer_count,
                selectable,
                empty_message,
            },
            FlatNodeKind::IntervalTrack {
                title,
                mode,
                total_ms,
                unit_label,
                intervals,
                empty_message,
            } => Self::IntervalTrack {
                title,
                mode,
                total_ms,
                unit_label,
                intervals: intervals.into_iter().map(Into::into).collect(),
                empty_message,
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
    pub node_style: Option<FfiNodeStyle>,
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
            node_style: n.node_style.map(Into::into),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiResolvedArena {
    pub snapshot_seq: u64,
    pub refresh_policy: FfiRefreshPolicy,
    pub root_index: u32,
    pub nodes: Vec<FfiFlatResolvedNode>,
    pub theme: Option<crate::FfiThemeSpec>,
}

impl From<ResolvedArena> for FfiResolvedArena {
    fn from(a: ResolvedArena) -> Self {
        Self {
            snapshot_seq: a.snapshot_seq,
            refresh_policy: a.refresh_policy.into(),
            root_index: a.root_index,
            nodes: a.nodes.into_iter().map(Into::into).collect(),
            theme: a.theme.map(Into::into),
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

#[allow(clippy::large_enum_variant)] // FfiResolvedArena embeds v1.0.0 FfiThemeSpec records by value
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

// --- v0.5.0 Phase-0 Frozen Flat Cross-Platform Contracts (WS-A..WS-F) ---

/// Unified Talk input intent mode (WS-A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiTalkMode {
    Log,
    Ask,
    Shape,
}

/// Confidence bucket emitted by offline talk intent classification (WS-A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiIntentConfidence {
    High,
    Ambiguous,
}

/// Offline intent classification result for the unified Talk entry bar (WS-A).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiTalkIntentResult {
    pub mode: FfiTalkMode,
    pub confidence: FfiIntentConfidence,
    pub score: f64,
    pub reason_zh: String,
    pub reason_en: String,
    pub locked: bool,
}

/// One breakdown row in a local QA aggregation answer (WS-A).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiQaBreakdownItem {
    pub label: String,
    pub value: f64,
    pub count: u32,
}

/// Human-readable local QA answer with zero raw field names (WS-A).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct FfiLocalQaAnswer {
    pub headline_zh: String,
    pub headline_en: String,
    pub primary_value: Option<f64>,
    pub unit: Option<String>,
    pub matched_count: u32,
    pub time_window_label: String,
    pub breakdown: Vec<FfiQaBreakdownItem>,
    pub source_query_summary: String,
}

/// Conflict resolution strategy for bidirectional Markdown/Obsidian sync (WS-B).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiMarkdownConflictPolicy {
    PreferFile,
    PreferHolm,
    Skip,
}

/// Summary report emitted by bidirectional Markdown/Obsidian sync (WS-B).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMarkdownSyncReport {
    pub exported_count: u32,
    pub imported_count: u32,
    pub updated_count: u32,
    pub skipped_count: u32,
    pub conflict_paths: Vec<String>,
    pub warnings: Vec<String>,
}

/// Summary of one inferred field for "drop data -> 10s island" preview (WS-B).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiInferredFieldSummary {
    pub field_name: String,
    pub display_label: String,
    pub field_type: FfiFieldType,
    pub sample_values: Vec<String>,
}

/// Deterministic offline preview for creating an island from dropped data (WS-B).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiDataToIslandPreview {
    pub suggested_name: String,
    pub suggested_theme: String,
    pub suggested_primitive: String,
    pub row_count: u32,
    pub fields: Vec<FfiInferredFieldSummary>,
    pub draft_ir_json: String,
    pub warnings: Vec<String>,
}

/// Local-only MCP permission row exposed to Apple/Android settings UI (WS-C).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpIslandPermission {
    pub island_id: String,
    pub can_read: bool,
    pub can_write_data: bool,
    pub can_shape_island: bool,
    pub updated_at: i64,
    pub note: Option<String>,
}

impl From<McpIslandPermission> for FfiMcpIslandPermission {
    fn from(v: McpIslandPermission) -> Self {
        Self {
            island_id: v.island_id,
            can_read: v.can_read,
            can_write_data: v.can_write_data,
            can_shape_island: v.can_shape_island,
            updated_at: v.updated_at,
            note: v.note,
        }
    }
}

/// Local-only MCP audit log entry exposed to settings UI (WS-C).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiMcpAuditLogEntry {
    pub audit_id: String,
    pub ts_ms: i64,
    pub client_name: String,
    pub tool_name: String,
    pub island_id: Option<String>,
    pub target_id: Option<String>,
    pub action_kind: String,
    pub before_rev_id: Option<String>,
    pub after_rev_id: Option<String>,
    pub status: String,
    pub summary: String,
    pub error_code: Option<String>,
}

impl From<McpAuditLogEntry> for FfiMcpAuditLogEntry {
    fn from(v: McpAuditLogEntry) -> Self {
        Self {
            audit_id: v.audit_id,
            ts_ms: v.ts_ms,
            client_name: v.client_name,
            tool_name: v.tool_name,
            island_id: v.island_id,
            target_id: v.target_id,
            action_kind: v.action_kind,
            before_rev_id: v.before_rev_id,
            after_rev_id: v.after_rev_id,
            status: v.status,
            summary: v.summary,
            error_code: v.error_code,
        }
    }
}

/// One frame on the island evolution filmstrip timeline (WS-D).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiEvolutionFrame {
    pub rev_id: String,
    pub parent_rev_id: Option<String>,
    pub schema_rev: i64,
    pub created_at: i64,
    pub summary: String,
    pub change_lines: Vec<String>,
    pub is_head: bool,
}

/// Locally saved community theme pack record (WS-D).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiStoredThemePack {
    pub pack_id: String,
    pub name: String,
    pub name_en: String,
    pub author: String,
    pub pack_json: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<StoredThemePack> for FfiStoredThemePack {
    fn from(v: StoredThemePack) -> Self {
        Self {
            pack_id: v.pack_id,
            name: v.name,
            name_en: v.name_en,
            author: v.author,
            pack_json: v.pack_json,
            created_at: v.created_at,
            updated_at: v.updated_at,
        }
    }
}

/// Validation result returned when checking a theme pack JSON payload (WS-D).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThemePackValidationResult {
    pub valid: bool,
    pub pack_id: Option<String>,
    pub error_details: Vec<String>,
}

/// Deterministic local dominant color extraction output (WS-E).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiExtractedPalette {
    pub accent_hex: String,
    pub foreground_hex: String,
    pub surface_tint_hex: String,
    pub fell_back_to_default: bool,
    pub grayscale_degraded: bool,
}
