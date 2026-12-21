use crate::theme_pack::ThemePackPalette;
use crate::value::HolmValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Current primary IR version.
pub const IR_VERSION_V0_5: &str = "0.5";

/// Top-level declarative specification for a Holm Island.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IslandIr {
    pub ir_version: String,
    pub meta: IslandMeta,
    pub schema: SchemaSpec,
    #[serde(default)]
    pub state: BTreeMap<String, StateFieldSpec>,
    #[serde(default)]
    pub queries: BTreeMap<String, QuerySpec>,
    pub views: BTreeMap<String, ViewNode>,
    #[serde(default)]
    pub actions: BTreeMap<String, ActionDef>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_json_string"
    )]
    pub integrations: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reminders: Vec<ReminderSpec>,
}

fn deserialize_optional_json_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<serde_json::Value>::deserialize(deserializer)?;
    match opt {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => Ok(Some(s)),
        Some(obj @ serde_json::Value::Object(_)) => serde_json::to_string(&obj)
            .map(Some)
            .map_err(serde::de::Error::custom),
        Some(other) => Err(serde::de::Error::custom(format!(
            "expected null, string, or JSON object for integrations, got {other}"
        ))),
    }
}

/// Metadata identifying an Island and its visual identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IslandMeta {
    pub island_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub icon: String,
    pub accent: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

/// Entity schemas owned by an Island.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaSpec {
    pub entities: BTreeMap<String, EntitySpec>,
}

/// Schema definition for a single stored entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntitySpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub fields: BTreeMap<String, FieldSpec>,
}

/// Supported primitive field types in Schema and State specs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Text,
    Number,
    Timestamp,
    Enum,
    Bool,
}

/// Explicit SQLite index column slot binding to prevent silent slot hijacking on schema evolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum IndexSlot {
    #[serde(rename = "ts_1")]
    Ts1,
    #[serde(rename = "num_1")]
    Num1,
    #[serde(rename = "text_1")]
    Text1,
}

/// Field specification inside an [`EntitySpec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldSpec {
    pub field_type: FieldType,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<HolmValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enum_values: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_slot: Option<IndexSlot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated_at: Option<i64>,
}

/// Transient UI view-state field declaration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateFieldSpec {
    pub field_type: FieldType,
    pub default: HolmValue,
}

/// Curated visual theme preset for an Island (no arbitrary CSS or hex strings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeStyle {
    #[default]
    Native,
    EditorialPaper,
    SwissBrutal,
    CyberTelemetry,
    BentoGlass,
    EinkMono,
    WashiJournal,
    RetroArcade,
    FilmStudio,
    BotanicalZen,
    BlueprintArch,
    WarmClay,
}

impl ThemeStyle {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::EditorialPaper => "editorial_paper",
            Self::SwissBrutal => "swiss_brutal",
            Self::CyberTelemetry => "cyber_telemetry",
            Self::BentoGlass => "bento_glass",
            Self::EinkMono => "eink_mono",
            Self::WashiJournal => "washi_journal",
            Self::RetroArcade => "retro_arcade",
            Self::FilmStudio => "film_studio",
            Self::BotanicalZen => "botanical_zen",
            Self::BlueprintArch => "blueprint_arch",
            Self::WarmClay => "warm_clay",
        }
    }
}

/// Optional surface treatment paired with a [`ThemeStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeSurface {
    #[default]
    Auto,
    Clean,
    Textured,
    Glass,
    Flat,
}

/// Optional typography pairing for an Island theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeTypography {
    #[default]
    Auto,
    Sans,
    Serif,
    Mono,
    Rounded,
}

/// Layout spacing density for an Island theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeDensity {
    #[default]
    Comfortable,
    Compact,
}

/// Optional declarative ambient header banner style for an Island.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeBanner {
    #[default]
    None,
    Horizon,
    Grid,
    Dots,
    Wash,
}

const fn is_default_theme_style(v: &ThemeStyle) -> bool {
    matches!(v, ThemeStyle::Native)
}

const fn is_default_theme_surface(v: &ThemeSurface) -> bool {
    matches!(v, ThemeSurface::Auto)
}

const fn is_default_theme_typography(v: &ThemeTypography) -> bool {
    matches!(v, ThemeTypography::Auto)
}

const fn is_default_theme_density(v: &ThemeDensity) -> bool {
    matches!(v, ThemeDensity::Comfortable)
}

const fn is_default_theme_banner(v: &ThemeBanner) -> bool {
    matches!(v, ThemeBanner::None)
}

/// Declarative visual theme specification attached to [`IslandIr::theme`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSpec {
    #[serde(default, skip_serializing_if = "is_default_theme_style")]
    pub style: ThemeStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "is_default_theme_surface")]
    pub surface: ThemeSurface,
    #[serde(default, skip_serializing_if = "is_default_theme_typography")]
    pub typography: ThemeTypography,
    #[serde(default, skip_serializing_if = "is_default_theme_density")]
    pub density: ThemeDensity,
    #[serde(default, skip_serializing_if = "is_default_theme_banner")]
    pub banner: ThemeBanner,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_palette: Option<ThemePackPalette>,
}

const fn default_true() -> bool {
    true
}

/// Comparison operator for [`ReminderRule::LocalThreshold`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdOperator {
    Gt,
    Gte,
    Lt,
    Lte,
}

/// Local-only declarative trigger rule for [`ReminderSpec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReminderRule {
    RecurringSchedule {
        hour: u8,
        minute: u8,
        /// ISO weekdays (`1..=7`); empty means every day.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weekdays: Vec<u8>,
    },
    RecordDateLeadTime {
        entity: String,
        date_field: String,
        /// Lead days before the timestamp field (`0..=90`).
        lead_days: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter_expr: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hour: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minute: Option<u8>,
    },
    LocalThreshold {
        query_id: String,
        metric_field: String,
        operator: ThresholdOperator,
        threshold: f64,
        cooldown_bucket: String,
    },
}

/// Declarative local reminder rule attached to [`IslandIr::reminders`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReminderSpec {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_view_id: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub rule: ReminderRule,
}

/// Parameterized query specification evaluated by `holm-runtime`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuerySpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_island_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_empty_label: Option<String>,
    pub entity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_alias: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_empty_buckets: Option<BucketFillSpec>,
    #[serde(default)]
    pub aggregate: BTreeMap<String, String>,
    #[serde(default)]
    pub compute: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_by: Option<OrderSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// Strategy for filling missing time buckets in grouped trend queries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BucketFillSpec {
    LastNDays {
        days: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<String>,
    },
}

/// Sort direction for [`OrderSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDirection {
    Asc,
    Desc,
}

const fn default_sort_direction() -> SortDirection {
    SortDirection::Asc
}

/// Ordering clause for a [`QuerySpec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderSpec {
    pub expr: String,
    #[serde(default = "default_sort_direction")]
    pub direction: SortDirection,
}

/// Container slot within a parent `ViewNode` (used to distinguish `Page.toolbar` from `children`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerSlot {
    Children,
    Toolbar,
}

/// Semantic color tone shared across display and feedback primitives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    Neutral,
    Accent,
    Positive,
    Warning,
    Danger,
}

/// Desktop layout hint for [`ViewNodeKind::Page`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopLayout {
    SingleColumn,
    #[serde(alias = "split_2col")]
    TwoColumn,
    Split,
}

/// Explicit desktop column placement hint for direct children of [`ViewNodeKind::Page`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopColumn {
    Left,
    Right,
    Full,
}

/// Stack alignment for [`ViewNodeKind::VStack`] and [`ViewNodeKind::HStack`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StackAlignment {
    Leading,
    Center,
    Trailing,
    Top,
    Bottom,
}

/// Supported chart types for [`ViewNodeKind::Chart`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartType {
    Bar,
    Line,
    Area,
    Pie,
    HorizontalBar,
}

/// One selectable option of a [`ViewNodeKind::SegmentedControl`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentedOption {
    pub value: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// Horizontal reference threshold line rendered on a [`ViewNodeKind::Chart`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThresholdLine {
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
}

/// Typography style for [`ViewNodeKind::Text`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextStyle {
    Headline,
    Subheadline,
    Body,
    Caption,
    Monospace,
}

/// Visual emphasis style for [`ViewNodeKind::Button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Destructive,
    Plain,
}

/// Form mode for [`ViewNodeKind::Form`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormMode {
    Create,
    Edit,
}

/// Timer operating mode for [`ViewNodeKind::LiveTimer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerMode {
    #[default]
    Countdown,
    Stopwatch,
}

/// Presentation style for [`ViewNodeKind::RandomPicker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickerStyle {
    #[default]
    Wheel,
    BlindBox,
}

/// Action invocation binding attached to interactive view nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionBinding {
    pub action: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
}

/// Node in a view tree; every structural sub-item carries a unique `id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewNode {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<DesktopColumn>,
    #[serde(flatten)]
    pub kind: ViewNodeKind,
}

/// Cross-platform semantic view primitives (all structural sub-items modeled as child `ViewNode`s).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewNodeKind {
    Page {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desktop_layout: Option<DesktopLayout>,
        #[serde(default)]
        toolbar: Vec<ViewNode>,
        #[serde(default)]
        children: Vec<ViewNode>,
    },
    Section {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default)]
        children: Vec<ViewNode>,
    },
    #[serde(rename = "v_stack")]
    VStack {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spacing: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alignment: Option<StackAlignment>,
        #[serde(default)]
        children: Vec<ViewNode>,
    },
    #[serde(rename = "h_stack")]
    HStack {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spacing: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alignment: Option<StackAlignment>,
        #[serde(default)]
        children: Vec<ViewNode>,
    },
    MetricGrid {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        columns: Option<u8>,
        #[serde(default)]
        children: Vec<ViewNode>,
    },
    MetricCard {
        label: String,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
    Chart {
        chart_type: ChartType,
        data: String,
        x: String,
        y: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        threshold_line: Option<ThresholdLine>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
    List {
        data: String,
        item_template: Box<ViewNode>,
        empty_state: Box<ViewNode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_delete: Option<ActionBinding>,
    },
    RecordRow {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trailing: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        badge: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progress: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_tap: Option<ActionBinding>,
    },
    EmptyState {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<ActionBinding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_label: Option<String>,
    },
    Text {
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<TextStyle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
    ActionChips {
        #[serde(default)]
        children: Vec<ViewNode>,
    },
    ChipItem {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        action: ActionBinding,
    },
    Button {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<ButtonStyle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shortcut: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        disabled: Option<String>,
        action: ActionBinding,
    },
    IconButton {
        icon: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shortcut: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        disabled: Option<String>,
        action: ActionBinding,
    },
    SearchBar {
        state_key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
    },
    ProgressBar {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        current: String,
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        show_percentage: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
    SegmentedControl {
        state_key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        options: Vec<SegmentedOption>,
    },
    Form {
        entity: String,
        mode: FormMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        record_id: Option<String>,
        submit_action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        submit_label: Option<String>,
        #[serde(default)]
        children: Vec<ViewNode>,
    },
    FieldInput {
        field: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
    },
    // --- v0.4.0 WS-B: Time & Rhythm primitives ---
    HeatmapGrid {
        data: String,
        date_field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale_max: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        days: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_day_tap: Option<ActionBinding>,
    },
    LiveTimer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default)]
        mode: TimerMode,
        default_seconds: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preset_seconds: Option<Vec<u32>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_complete: Option<ActionBinding>,
    },
    Timeline {
        data: String,
        date_field: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        badge: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_tap: Option<ActionBinding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_state: Option<Box<ViewNode>>,
    },
    // --- v0.4.0 WS-C: Space & Showcase primitives ---
    CoverShelf {
        data: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cover_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        badge: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progress: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        columns: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_tap: Option<ActionBinding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_state: Option<Box<ViewNode>>,
    },
    KanbanBoard {
        data: String,
        group_field: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trailing: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        on_move: ActionBinding,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_tap: Option<ActionBinding>,
    },
    QuadrantBoard {
        data: String,
        x_field: String,
        y_field: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x_min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x_max: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y_min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y_max: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quadrant_labels: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_tap: Option<ActionBinding>,
    },
    // --- v0.4.0 WS-D: Gamify & Local Rich Media primitives ---
    StampGrid {
        data: String,
        date_field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_count: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stamp_icon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_stamp: Option<ActionBinding>,
    },
    RandomPicker {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        options: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<PickerStyle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_pick: Option<ActionBinding>,
    },
    MediaGallery {
        data: String,
        media_field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        date_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        columns: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_tap: Option<ActionBinding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_add: Option<ActionBinding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_state: Option<Box<ViewNode>>,
    },
    // --- v0.5.0 WS-E: Rich Media Interaction v1 primitives ---
    ImagePinboard {
        data: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_media_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_attachment_id: Option<String>,
        x_field: String,
        y_field: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_pin_tap: Option<ActionBinding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_pin_add: Option<ActionBinding>,
    },
    Filmstrip {
        data: String,
        media_field: String,
        date_field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_tap: Option<ActionBinding>,
    },
    CompareSlider {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before_media_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_media_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        date_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        allow_export_card: Option<bool>,
    },
    // --- v0.5.0 WS-F: Physical Micro-Interaction v1 primitive ---
    TactileDial {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state_key: Option<String>,
        label: String,
        min: f64,
        max: f64,
        step: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_change: Option<ActionBinding>,
    },
}

impl ViewNode {
    /// Returns references to all direct child nodes across all slots (`toolbar`, `children`, `item_template`, `empty_state`).
    #[must_use]
    pub fn all_child_nodes(&self) -> Vec<(ContainerSlot, &ViewNode)> {
        match &self.kind {
            ViewNodeKind::Page {
                toolbar, children, ..
            } => {
                let mut out = Vec::with_capacity(toolbar.len() + children.len());
                for node in toolbar {
                    out.push((ContainerSlot::Toolbar, node));
                }
                for node in children {
                    out.push((ContainerSlot::Children, node));
                }
                out
            }
            ViewNodeKind::Section { children, .. }
            | ViewNodeKind::VStack { children, .. }
            | ViewNodeKind::HStack { children, .. }
            | ViewNodeKind::MetricGrid { children, .. }
            | ViewNodeKind::ActionChips { children }
            | ViewNodeKind::Form { children, .. } => children
                .iter()
                .map(|node| (ContainerSlot::Children, node))
                .collect(),
            ViewNodeKind::List {
                item_template,
                empty_state,
                ..
            } => vec![
                (ContainerSlot::Children, item_template.as_ref()),
                (ContainerSlot::Children, empty_state.as_ref()),
            ],
            ViewNodeKind::Timeline {
                empty_state: Some(empty),
                ..
            }
            | ViewNodeKind::CoverShelf {
                empty_state: Some(empty),
                ..
            }
            | ViewNodeKind::MediaGallery {
                empty_state: Some(empty),
                ..
            } => vec![(ContainerSlot::Children, empty.as_ref())],
            ViewNodeKind::MetricCard { .. }
            | ViewNodeKind::Chart { .. }
            | ViewNodeKind::RecordRow { .. }
            | ViewNodeKind::EmptyState { .. }
            | ViewNodeKind::Text { .. }
            | ViewNodeKind::ChipItem { .. }
            | ViewNodeKind::Button { .. }
            | ViewNodeKind::IconButton { .. }
            | ViewNodeKind::SearchBar { .. }
            | ViewNodeKind::ProgressBar { .. }
            | ViewNodeKind::SegmentedControl { .. }
            | ViewNodeKind::FieldInput { .. }
            | ViewNodeKind::HeatmapGrid { .. }
            | ViewNodeKind::LiveTimer { .. }
            | ViewNodeKind::Timeline {
                empty_state: None, ..
            }
            | ViewNodeKind::CoverShelf {
                empty_state: None, ..
            }
            | ViewNodeKind::KanbanBoard { .. }
            | ViewNodeKind::QuadrantBoard { .. }
            | ViewNodeKind::StampGrid { .. }
            | ViewNodeKind::RandomPicker { .. }
            | ViewNodeKind::MediaGallery {
                empty_state: None, ..
            }
            | ViewNodeKind::ImagePinboard { .. }
            | ViewNodeKind::Filmstrip { .. }
            | ViewNodeKind::CompareSlider { .. }
            | ViewNodeKind::TactileDial { .. } => Vec::new(),
        }
    }

    /// Returns a slice of child nodes in the requested [`ContainerSlot`], if this node supports vector children there.
    #[must_use]
    pub fn slot_vec(&self, slot: ContainerSlot) -> Option<&[ViewNode]> {
        match (&self.kind, slot) {
            (ViewNodeKind::Page { toolbar, .. }, ContainerSlot::Toolbar) => Some(toolbar),
            (ViewNodeKind::Page { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::Section { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::VStack { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::HStack { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::MetricGrid { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::ActionChips { children }, ContainerSlot::Children)
            | (ViewNodeKind::Form { children, .. }, ContainerSlot::Children) => Some(children),
            _ => None,
        }
    }

    /// Returns a mutable reference to the child vector in the requested [`ContainerSlot`], if supported.
    pub fn slot_vec_mut(&mut self, slot: ContainerSlot) -> Option<&mut Vec<ViewNode>> {
        match (&mut self.kind, slot) {
            (ViewNodeKind::Page { toolbar, .. }, ContainerSlot::Toolbar) => Some(toolbar),
            (ViewNodeKind::Page { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::Section { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::VStack { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::HStack { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::MetricGrid { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::ActionChips { children }, ContainerSlot::Children)
            | (ViewNodeKind::Form { children, .. }, ContainerSlot::Children) => Some(children),
            _ => None,
        }
    }

    /// Collects all node IDs in this subtree (pre-order).
    #[must_use]
    pub fn collect_subtree_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        self.collect_subtree_ids_into(&mut ids);
        ids
    }

    fn collect_subtree_ids_into(&self, out: &mut Vec<String>) {
        out.push(self.id.clone());
        for (_, child) in self.all_child_nodes() {
            child.collect_subtree_ids_into(out);
        }
    }

    /// Finds a descendant (or self) by `id`.
    #[must_use]
    pub fn find_node(&self, id: &str) -> Option<&ViewNode> {
        if self.id == id {
            return Some(self);
        }
        for (_, child) in self.all_child_nodes() {
            if let Some(found) = child.find_node(id) {
                return Some(found);
            }
        }
        None
    }

    /// Finds a mutable reference to a descendant (or self) by `id`.
    pub fn find_node_mut(&mut self, id: &str) -> Option<&mut ViewNode> {
        if self.id == id {
            return Some(self);
        }
        match &mut self.kind {
            ViewNodeKind::Page {
                toolbar, children, ..
            } => {
                for child in toolbar.iter_mut().chain(children.iter_mut()) {
                    if let Some(found) = child.find_node_mut(id) {
                        return Some(found);
                    }
                }
                None
            }
            ViewNodeKind::Section { children, .. }
            | ViewNodeKind::VStack { children, .. }
            | ViewNodeKind::HStack { children, .. }
            | ViewNodeKind::MetricGrid { children, .. }
            | ViewNodeKind::ActionChips { children }
            | ViewNodeKind::Form { children, .. } => {
                for child in children {
                    if let Some(found) = child.find_node_mut(id) {
                        return Some(found);
                    }
                }
                None
            }
            ViewNodeKind::List {
                item_template,
                empty_state,
                ..
            } => item_template
                .find_node_mut(id)
                .or_else(|| empty_state.find_node_mut(id)),
            ViewNodeKind::Timeline {
                empty_state: Some(empty),
                ..
            }
            | ViewNodeKind::CoverShelf {
                empty_state: Some(empty),
                ..
            }
            | ViewNodeKind::MediaGallery {
                empty_state: Some(empty),
                ..
            } => empty.find_node_mut(id),
            ViewNodeKind::MetricCard { .. }
            | ViewNodeKind::Chart { .. }
            | ViewNodeKind::RecordRow { .. }
            | ViewNodeKind::EmptyState { .. }
            | ViewNodeKind::Text { .. }
            | ViewNodeKind::ChipItem { .. }
            | ViewNodeKind::Button { .. }
            | ViewNodeKind::IconButton { .. }
            | ViewNodeKind::SearchBar { .. }
            | ViewNodeKind::ProgressBar { .. }
            | ViewNodeKind::SegmentedControl { .. }
            | ViewNodeKind::FieldInput { .. }
            | ViewNodeKind::HeatmapGrid { .. }
            | ViewNodeKind::LiveTimer { .. }
            | ViewNodeKind::Timeline {
                empty_state: None, ..
            }
            | ViewNodeKind::CoverShelf {
                empty_state: None, ..
            }
            | ViewNodeKind::KanbanBoard { .. }
            | ViewNodeKind::QuadrantBoard { .. }
            | ViewNodeKind::StampGrid { .. }
            | ViewNodeKind::RandomPicker { .. }
            | ViewNodeKind::MediaGallery {
                empty_state: None, ..
            }
            | ViewNodeKind::ImagePinboard { .. }
            | ViewNodeKind::Filmstrip { .. }
            | ViewNodeKind::CompareSlider { .. }
            | ViewNodeKind::TactileDial { .. } => None,
        }
    }

    /// Returns a concise display label if this node carries one (used in diff summaries).
    #[must_use]
    pub fn display_label(&self) -> Option<&str> {
        match &self.kind {
            ViewNodeKind::Page { title, .. }
            | ViewNodeKind::RecordRow { title, .. }
            | ViewNodeKind::EmptyState { title, .. }
            | ViewNodeKind::Timeline { title, .. }
            | ViewNodeKind::CoverShelf { title, .. }
            | ViewNodeKind::KanbanBoard { title, .. } => Some(title.as_str()),
            ViewNodeKind::Section { title, .. }
            | ViewNodeKind::Chart { title, .. }
            | ViewNodeKind::HeatmapGrid { title, .. }
            | ViewNodeKind::LiveTimer { title, .. }
            | ViewNodeKind::StampGrid { title, .. }
            | ViewNodeKind::RandomPicker { title, .. }
            | ViewNodeKind::ImagePinboard { title, .. }
            | ViewNodeKind::Filmstrip { title, .. }
            | ViewNodeKind::CompareSlider { title, .. } => title.as_deref(),
            ViewNodeKind::MetricCard { label, .. }
            | ViewNodeKind::ChipItem { label, .. }
            | ViewNodeKind::Button { label, .. }
            | ViewNodeKind::IconButton { label, .. }
            | ViewNodeKind::FieldInput { label, .. }
            | ViewNodeKind::QuadrantBoard { label, .. }
            | ViewNodeKind::TactileDial { label, .. } => Some(label.as_str()),
            ViewNodeKind::Text { content, .. } => Some(content.as_str()),
            ViewNodeKind::Form { entity, .. }
            | ViewNodeKind::List { data: entity, .. }
            | ViewNodeKind::MediaGallery { data: entity, .. } => Some(entity.as_str()),
            ViewNodeKind::SearchBar { state_key, .. }
            | ViewNodeKind::SegmentedControl { state_key, .. } => Some(state_key.as_str()),
            ViewNodeKind::ProgressBar { label, .. } => label.as_deref(),
            ViewNodeKind::VStack { .. }
            | ViewNodeKind::HStack { .. }
            | ViewNodeKind::MetricGrid { .. }
            | ViewNodeKind::ActionChips { .. } => None,
        }
    }
}

impl ViewNodeKind {
    /// Returns the serialized `type` tag name of this primitive.
    #[must_use]
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Page { .. } => "page",
            Self::Section { .. } => "section",
            Self::VStack { .. } => "v_stack",
            Self::HStack { .. } => "h_stack",
            Self::MetricGrid { .. } => "metric_grid",
            Self::MetricCard { .. } => "metric_card",
            Self::Chart { .. } => "chart",
            Self::List { .. } => "list",
            Self::RecordRow { .. } => "record_row",
            Self::EmptyState { .. } => "empty_state",
            Self::Text { .. } => "text",
            Self::ActionChips { .. } => "action_chips",
            Self::ChipItem { .. } => "chip_item",
            Self::Button { .. } => "button",
            Self::IconButton { .. } => "icon_button",
            Self::SearchBar { .. } => "search_bar",
            Self::ProgressBar { .. } => "progress_bar",
            Self::SegmentedControl { .. } => "segmented_control",
            Self::Form { .. } => "form",
            Self::FieldInput { .. } => "field_input",
            Self::HeatmapGrid { .. } => "heatmap_grid",
            Self::LiveTimer { .. } => "live_timer",
            Self::Timeline { .. } => "timeline",
            Self::CoverShelf { .. } => "cover_shelf",
            Self::KanbanBoard { .. } => "kanban_board",
            Self::QuadrantBoard { .. } => "quadrant_board",
            Self::StampGrid { .. } => "stamp_grid",
            Self::RandomPicker { .. } => "random_picker",
            Self::MediaGallery { .. } => "media_gallery",
            Self::ImagePinboard { .. } => "image_pinboard",
            Self::Filmstrip { .. } => "filmstrip",
            Self::CompareSlider { .. } => "compare_slider",
            Self::TactileDial { .. } => "tactile_dial",
        }
    }

    /// Returns a Chinese human-readable primitive name for diff summaries.
    #[must_use]
    pub const fn display_name_zh(&self) -> &'static str {
        match self {
            Self::Page { .. } => "页面",
            Self::Section { .. } => "分区",
            Self::VStack { .. } => "纵向容器",
            Self::HStack { .. } => "横向容器",
            Self::MetricGrid { .. } => "指标网格",
            Self::MetricCard { .. } => "指标卡片",
            Self::Chart { .. } => "图表",
            Self::List { .. } => "列表",
            Self::RecordRow { .. } => "记录行",
            Self::EmptyState { .. } => "空状态",
            Self::Text { .. } => "文本",
            Self::ActionChips { .. } => "快捷标签组",
            Self::ChipItem { .. } => "快捷标签",
            Self::Button { .. } => "按钮",
            Self::IconButton { .. } => "图标按钮",
            Self::SearchBar { .. } => "搜索栏",
            Self::ProgressBar { .. } => "进度条",
            Self::SegmentedControl { .. } => "分段切换器",
            Self::Form { .. } => "表单",
            Self::FieldInput { .. } => "表单输入项",
            Self::HeatmapGrid { .. } => "热力图网格",
            Self::LiveTimer { .. } => "实时计时器",
            Self::Timeline { .. } => "时间轴",
            Self::CoverShelf { .. } => "封面书架",
            Self::KanbanBoard { .. } => "看板",
            Self::QuadrantBoard { .. } => "四象限画布",
            Self::StampGrid { .. } => "印章墙",
            Self::RandomPicker { .. } => "随机抽选器",
            Self::MediaGallery { .. } => "媒体画廊",
            Self::ImagePinboard { .. } => "图钉标注板",
            Self::Filmstrip { .. } => "时间胶片",
            Self::CompareSlider { .. } => "前后对比滑块",
            Self::TactileDial { .. } => "刻度旋钮",
        }
    }

    /// Allowed scalar/object property names for `ui.update_node` RFC 7396 merge patches.
    /// Structural child arrays (`children`, `toolbar`, `item_template`, `empty_state`), `id`, and `type` are excluded.
    #[must_use]
    pub const fn allowed_patch_fields(&self) -> &'static [&'static str] {
        match self {
            Self::Page { .. } => &["title", "subtitle", "desktop_layout"],
            Self::Section { .. } => &["title", "subtitle"],
            Self::VStack { .. } | Self::HStack { .. } => &["spacing", "alignment"],
            Self::MetricGrid { .. } => &["columns"],
            Self::MetricCard { .. } => &["label", "value", "subtitle", "tone"],
            Self::Chart { .. } => &[
                "chart_type",
                "data",
                "x",
                "y",
                "title",
                "y_label",
                "threshold_line",
                "tone",
            ],
            Self::List { .. } => &["data", "on_delete"],
            Self::RecordRow { .. } => &[
                "title", "subtitle", "trailing", "badge", "tone", "progress", "on_tap",
            ],
            Self::EmptyState { .. } => &["icon", "title", "subtitle", "action", "action_label"],
            Self::Text { .. } => &["content", "style", "tone"],
            Self::ActionChips { .. } => &[],
            Self::ChipItem { .. } => &["label", "icon", "active", "tone", "action"],
            Self::Button { .. } => &["label", "icon", "style", "shortcut", "disabled", "action"],
            Self::IconButton { .. } => &["icon", "label", "shortcut", "disabled", "action"],
            Self::SearchBar { .. } => &["state_key", "placeholder"],
            Self::ProgressBar { .. } => &[
                "label",
                "current",
                "target",
                "subtitle",
                "show_percentage",
                "tone",
            ],
            Self::SegmentedControl { .. } => &["state_key", "label", "options"],
            Self::Form { .. } => &[
                "entity",
                "mode",
                "record_id",
                "submit_action",
                "submit_label",
            ],
            Self::FieldInput { .. } => &["field", "label", "placeholder"],
            Self::HeatmapGrid { .. } => &[
                "data",
                "date_field",
                "value_field",
                "scale_max",
                "days",
                "title",
                "tone",
                "on_day_tap",
            ],
            Self::LiveTimer { .. } => &[
                "title",
                "mode",
                "default_seconds",
                "preset_seconds",
                "tone",
                "on_complete",
            ],
            Self::Timeline { .. } => &[
                "data",
                "date_field",
                "title",
                "subtitle",
                "badge",
                "media_field",
                "tone",
                "on_tap",
            ],
            Self::CoverShelf { .. } => &[
                "data",
                "title",
                "subtitle",
                "cover_field",
                "badge",
                "progress",
                "columns",
                "tone",
                "on_tap",
            ],
            Self::KanbanBoard { .. } => &[
                "data",
                "group_field",
                "title",
                "subtitle",
                "trailing",
                "tone",
                "on_move",
                "on_tap",
            ],
            Self::QuadrantBoard { .. } => &[
                "data",
                "x_field",
                "y_field",
                "label",
                "x_min",
                "x_max",
                "y_min",
                "y_max",
                "quadrant_labels",
                "tone",
                "on_tap",
            ],
            Self::StampGrid { .. } => &[
                "data",
                "date_field",
                "title",
                "target_count",
                "stamp_icon",
                "tone",
                "on_stamp",
            ],
            Self::RandomPicker { .. } => &[
                "data",
                "options",
                "label_field",
                "title",
                "button_label",
                "style",
                "tone",
                "on_pick",
            ],
            Self::MediaGallery { .. } => &[
                "data",
                "media_field",
                "caption",
                "date_field",
                "columns",
                "on_tap",
                "on_add",
            ],
            Self::ImagePinboard { .. } => &[
                "data",
                "base_media_field",
                "base_attachment_id",
                "x_field",
                "y_field",
                "label",
                "note_field",
                "tone_field",
                "title",
                "on_pin_tap",
                "on_pin_add",
            ],
            Self::Filmstrip { .. } => &[
                "data",
                "media_field",
                "date_field",
                "caption",
                "title",
                "tone",
                "on_tap",
            ],
            Self::CompareSlider { .. } => &[
                "data",
                "media_field",
                "before_media_field",
                "after_media_field",
                "before_label",
                "after_label",
                "date_field",
                "title",
                "allow_export_card",
            ],
            Self::TactileDial { .. } => &[
                "field",
                "state_key",
                "label",
                "min",
                "max",
                "step",
                "unit",
                "tone",
                "on_change",
            ],
        }
    }
}

/// Declarative action definition executed by `holm-runtime`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<ConfirmSpec>,
    pub steps: Vec<ActionStep>,
}

/// Non-blocking confirmation dialog shown by the native shell before invoking an action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmSpec {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_label: Option<String>,
    #[serde(default)]
    pub destructive: bool,
}

/// Presentation style for [`ActionStep::Navigate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresentationMode {
    Push,
    Sheet,
}

/// Tactile feedback style for [`ActionStep::Haptic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HapticStyle {
    Light,
    Medium,
    Heavy,
    Success,
    Warning,
    Error,
}

/// Thirteen non-blocking declarative action step operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ActionStep {
    Validate {
        condition: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        field_id: Option<String>,
        message: String,
    },
    SetState {
        key: String,
        value: String,
    },
    Branch {
        when: String,
        then: Vec<ActionStep>,
        #[serde(default)]
        else_steps: Vec<ActionStep>,
    },
    InsertRecord {
        entity: String,
        data: BTreeMap<String, String>,
    },
    UpdateRecord {
        entity: String,
        record_id: String,
        data: BTreeMap<String, String>,
    },
    DeleteRecord {
        entity: String,
        record_id: String,
    },
    Navigate {
        view_id: String,
        presentation: PresentationMode,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        params: BTreeMap<String, String>,
    },
    Dismiss,
    Toast {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
    Haptic {
        style: HapticStyle,
    },
    /// Read-only navigation deep link to another island (no write grant required).
    NavigateIsland {
        target_island_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view_id: Option<String>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        params: BTreeMap<String, String>,
    },
    /// Dispatch an action on another island (requires explicit local `dispatch_action` grant).
    DispatchIslandAction {
        target_island_id: String,
        action_id: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        args: BTreeMap<String, String>,
    },
    /// Insert a record into another island's entity (requires explicit local `write_record` grant).
    InsertCrossIslandRecord {
        target_island_id: String,
        entity: String,
        data: BTreeMap<String, String>,
    },
}
