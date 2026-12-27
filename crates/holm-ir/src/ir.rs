use crate::theme_pack::ThemePackPalette;
use crate::value::HolmValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Current primary IR version.
pub const IR_VERSION_V0_5: &str = "0.5";
/// IR v1.0 sealed specification version (38 primitives).
pub const IR_VERSION_V1_0: &str = "1.0";
/// IR v1.1 additive specification version (41 primitives: +code_diff, +log_stream, +json_tree).
pub const IR_VERSION_V1_1: &str = "1.1";
/// IR v1.2 additive specification version (44 primitives: +artifact_canvas, +node_graph, +interval_track).
pub const IR_VERSION_V1_2: &str = "1.2";

/// Maximum byte length allowed for `tone_expr` expressions.
pub const MAX_TONE_EXPR_LEN: usize = 256;
/// Maximum nesting depth allowed for `MicroAtomNode` trees (root = 1, max = 3).
pub const MAX_MICRO_ATOM_DEPTH: usize = 3;
/// Maximum direct children allowed inside a single `MicroAtomNode::Row` or `Col`.
pub const MAX_MICRO_ATOM_CHILDREN: usize = 6;
/// Maximum total nodes allowed inside a single `MicroAtomNode` card layout.
pub const MAX_MICRO_ATOM_NODES: usize = 16;
/// Hard cap on rendered pebbles inside a `PebbleJar`.
pub const MAX_PEBBLES: usize = 60;

/// Built-in curated vector sticker whitelist (24 zero-bitmap path assets).
pub const STICKER_WHITELIST: &[&str] = &[
    "sticker_washi_mint",
    "sticker_washi_kraft",
    "sticker_seal_wax",
    "sticker_star_spark",
    "sticker_coffee_bean",
    "sticker_leaf_pressed",
    "sticker_paperclip",
    "sticker_pushpin_red",
    "sticker_tape_grid",
    "sticker_stamp_ok",
    "sticker_moon_crescent",
    "sticker_sun_sketch",
    "sticker_heart_doodle",
    "sticker_bolt_ink",
    "sticker_book_mini",
    "sticker_note_corner",
    "sticker_arrow_curl",
    "sticker_award_ribbon",
    "sticker_drop_dew",
    "sticker_flower_daisy",
    "sticker_mountain_peak",
    "sticker_wave_line",
    "sticker_clock_mini",
    "sticker_cat_paw",
];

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_attachment_id: Option<String>,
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
    pub enum_labels: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_slot: Option<IndexSlot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deprecated_at: Option<i64>,
    /// Engine-managed system field (e.g. `order_idx`, `sort_order`, `created_at`, `updated_at`).
    /// Never rendered as a visible `FieldInput`; auto-filled on insert and protected on update.
    #[serde(default, skip_serializing_if = "is_false")]
    pub system: bool,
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

    /// Default morphological geometry tokens for this preset when a token is set to `auto`.
    #[must_use]
    pub const fn default_morphology(self) -> ResolvedThemeMorphology {
        match self {
            Self::Native => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::BarRounded,
                divider_style: ThemeDividerStyle::Hairline,
                chart_geometry: ThemeChartGeometry::Smooth,
                elevation_model: ThemeElevationModel::SoftShadow,
            },
            Self::EditorialPaper => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::InkBrush,
                divider_style: ThemeDividerStyle::DoubleRule,
                chart_geometry: ThemeChartGeometry::Smooth,
                elevation_model: ThemeElevationModel::Flat,
            },
            Self::SwissBrutal => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::BarSharp,
                divider_style: ThemeDividerStyle::DoubleRule,
                chart_geometry: ThemeChartGeometry::Stepped,
                elevation_model: ThemeElevationModel::HardOffset,
            },
            Self::CyberTelemetry => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::Ticks,
                divider_style: ThemeDividerStyle::Dashed,
                chart_geometry: ThemeChartGeometry::Crisp,
                elevation_model: ThemeElevationModel::Recessed,
            },
            Self::BentoGlass => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::BarRounded,
                divider_style: ThemeDividerStyle::Hairline,
                chart_geometry: ThemeChartGeometry::Capsule,
                elevation_model: ThemeElevationModel::Frosted,
            },
            Self::EinkMono => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::Segmented,
                divider_style: ThemeDividerStyle::Dotted,
                chart_geometry: ThemeChartGeometry::Hatched,
                elevation_model: ThemeElevationModel::Flat,
            },
            Self::WashiJournal => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::InkBrush,
                divider_style: ThemeDividerStyle::Dashed,
                chart_geometry: ThemeChartGeometry::Smooth,
                elevation_model: ThemeElevationModel::Flat,
            },
            Self::RetroArcade => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::Segmented,
                divider_style: ThemeDividerStyle::Dashed,
                chart_geometry: ThemeChartGeometry::Stepped,
                elevation_model: ThemeElevationModel::HardOffset,
            },
            Self::FilmStudio => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::Ticks,
                divider_style: ThemeDividerStyle::Hairline,
                chart_geometry: ThemeChartGeometry::Crisp,
                elevation_model: ThemeElevationModel::Recessed,
            },
            Self::BotanicalZen => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::BarRounded,
                divider_style: ThemeDividerStyle::Spacer,
                chart_geometry: ThemeChartGeometry::Smooth,
                elevation_model: ThemeElevationModel::SoftShadow,
            },
            Self::BlueprintArch => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::Ticks,
                divider_style: ThemeDividerStyle::Dotted,
                chart_geometry: ThemeChartGeometry::Crisp,
                elevation_model: ThemeElevationModel::Flat,
            },
            Self::WarmClay => ResolvedThemeMorphology {
                progress_style: ThemeProgressStyle::BarRounded,
                divider_style: ThemeDividerStyle::Spacer,
                chart_geometry: ThemeChartGeometry::Capsule,
                elevation_model: ThemeElevationModel::SoftShadow,
            },
        }
    }
}

/// Concrete morphological tokens resolved from [`ThemeSpec`] (never `auto`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResolvedThemeMorphology {
    pub progress_style: ThemeProgressStyle,
    pub divider_style: ThemeDividerStyle,
    pub chart_geometry: ThemeChartGeometry,
    pub elevation_model: ThemeElevationModel,
}

/// Progress bar geometry token for [`ThemeSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeProgressStyle {
    #[default]
    Auto,
    BarRounded,
    BarSharp,
    Segmented,
    Ticks,
    InkBrush,
}

/// Divider rule geometry token for [`ThemeSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeDividerStyle {
    #[default]
    Auto,
    Hairline,
    Dashed,
    DoubleRule,
    Dotted,
    Spacer,
}

/// Chart line/bar geometry token for [`ThemeSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChartGeometry {
    #[default]
    Auto,
    Smooth,
    Crisp,
    Stepped,
    Capsule,
    Hatched,
}

/// Surface elevation model token for [`ThemeSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeElevationModel {
    #[default]
    Auto,
    Flat,
    SoftShadow,
    HardOffset,
    Frosted,
    Recessed,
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

const fn is_default_theme_progress_style(v: &ThemeProgressStyle) -> bool {
    matches!(v, ThemeProgressStyle::Auto)
}

const fn is_default_theme_divider_style(v: &ThemeDividerStyle) -> bool {
    matches!(v, ThemeDividerStyle::Auto)
}

const fn is_default_theme_chart_geometry(v: &ThemeChartGeometry) -> bool {
    matches!(v, ThemeChartGeometry::Auto)
}

const fn is_default_theme_elevation_model(v: &ThemeElevationModel) -> bool {
    matches!(v, ThemeElevationModel::Auto)
}

/// Appearance polarity preference for a [`CustomThemeDesign`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeAppearance {
    #[default]
    System,
    Light,
    Dark,
}

/// Agent-authored custom design overrides layered atop `ThemeSpec::style` baseline.
/// Strictly closed tokens + strict `#RRGGBB` hex colors (zero arbitrary CSS/URLs/fonts).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomThemeDesign {
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "name")]
    pub custom_theme_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<ThemeAppearance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_bg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_bg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink_primary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ink_secondary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_fg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_secondary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_radius: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_pattern: Option<String>,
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
    #[serde(default, skip_serializing_if = "is_default_theme_progress_style")]
    pub progress_style: ThemeProgressStyle,
    #[serde(default, skip_serializing_if = "is_default_theme_divider_style")]
    pub divider_style: ThemeDividerStyle,
    #[serde(default, skip_serializing_if = "is_default_theme_chart_geometry")]
    pub chart_geometry: ThemeChartGeometry,
    #[serde(default, skip_serializing_if = "is_default_theme_elevation_model")]
    pub elevation_model: ThemeElevationModel,
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "custom")]
    pub custom_design: Option<CustomThemeDesign>,
}

impl ThemeSpec {
    /// Resolves any `auto` morphological tokens against [`Self::style`].
    #[must_use]
    pub const fn resolved_morphology(&self) -> ResolvedThemeMorphology {
        let base = self.style.default_morphology();
        ResolvedThemeMorphology {
            progress_style: if matches!(self.progress_style, ThemeProgressStyle::Auto) {
                base.progress_style
            } else {
                self.progress_style
            },
            divider_style: if matches!(self.divider_style, ThemeDividerStyle::Auto) {
                base.divider_style
            } else {
                self.divider_style
            },
            chart_geometry: if matches!(self.chart_geometry, ThemeChartGeometry::Auto) {
                base.chart_geometry
            } else {
                self.chart_geometry
            },
            elevation_model: if matches!(self.elevation_model, ThemeElevationModel::Auto) {
                base.elevation_model
            } else {
                self.elevation_model
            },
        }
    }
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

impl Tone {
    /// Parses a `tone_expr` evaluation result into a [`Tone`].
    /// Maps `"critical"` and `"danger"` to [`Tone::Danger`].
    #[must_use]
    pub fn from_expr_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "neutral" => Some(Self::Neutral),
            "accent" => Some(Self::Accent),
            "positive" => Some(Self::Positive),
            "warning" => Some(Self::Warning),
            "critical" | "danger" => Some(Self::Danger),
            _ => None,
        }
    }
}

/// Macro layout archetype for [`ViewNodeKind::Page`] (IR v1.0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageArchetype {
    #[default]
    HeroCockpit,
    EditorialMagazine,
    ArtifactCard,
    JourneyPath,
    WorkbenchSplit,
}

/// Orthogonal surface treatment for [`NodeStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeSurface {
    #[default]
    Inherit,
    Card,
    Tinted,
    Translucent,
    Outlined,
    Inverted,
}

/// Orthogonal visual emphasis level for [`NodeStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeEmphasis {
    Subtle,
    #[default]
    Default,
    Elevated,
    Hero,
}

/// Orthogonal corner shape modifier for [`NodeStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeShape {
    #[default]
    ThemeDefault,
    Sharp,
    Rounded,
    Pill,
    Chamfer,
}

/// Orthogonal column span modifier for [`NodeStyle`] inside `BentoGrid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NodeSpan {
    #[default]
    #[serde(rename = "1")]
    One,
    #[serde(rename = "2")]
    Two,
    #[serde(rename = "full")]
    Full,
}

/// Pure CSS/Canvas procedural background texture for [`NodeStyle`] (zero `url(` / external assets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodePattern {
    #[default]
    None,
    Dots,
    Grid,
    Diagonal,
    PaperGrain,
    LinenWeave,
    HalftoneSoft,
    TerrazzoSubtle,
}

/// Motion accent for [`NodeStyle`] (strictly obeys reduced-motion preferences).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeMotion {
    #[default]
    None,
    Spring,
    Float,
    Pulse,
}

/// Node-level orthogonal styling modifiers attached to [`ViewNode`] (IR v1.0).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeStyle {
    #[serde(default)]
    pub surface: NodeSurface,
    #[serde(default)]
    pub emphasis: NodeEmphasis,
    #[serde(default)]
    pub shape: NodeShape,
    #[serde(default)]
    pub span: NodeSpan,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_span: Option<u8>,
    #[serde(default)]
    pub pattern: NodePattern,
    #[serde(default)]
    pub motion: NodeMotion,
}

/// Ephemeral in-memory cross-filter wiring between sibling view nodes (zero SQLite writes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum CrossFilterSpec {
    Source {
        channel: String,
        value_field: String,
    },
    Target {
        channel: String,
        match_field: String,
    },
}

/// Visual variant for [`ViewNodeKind::MetricCard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetricCardVariant {
    #[default]
    Tile,
    Hero,
    Gauge,
    Ring,
    Spark,
    Ticker,
}

/// Visual variant for [`ViewNodeKind::RecordRow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordRowVariant {
    #[default]
    List,
    Ticket,
    Card,
    Bubble,
    Compact,
}

/// Visual variant for [`ViewNodeKind::Section`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SectionVariant {
    #[default]
    Card,
    Bare,
    Notebook,
    Terminal,
}

/// Meter rendering kind for [`MicroAtomNode::MicroMeter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicroMeterKind {
    #[default]
    Bar,
    Ring,
    Dots,
}

/// Thumbnail aspect ratio for [`MicroAtomNode::MicroThumb`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicroThumbAspect {
    #[default]
    Square,
    Portrait,
    Landscape,
}

/// Sparkline mark for [`MicroAtomNode::MicroSpark`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SparkMark {
    #[default]
    Line,
    Bar,
    Area,
}

/// Bounded micro-atom card layout tree (depth `<= 3`, children `<= 6`, total nodes `<= 16`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "atom", rename_all = "snake_case")]
pub enum MicroAtomNode {
    Row {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spacing: Option<u8>,
        #[serde(default)]
        children: Vec<MicroAtomNode>,
    },
    Col {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spacing: Option<u8>,
        #[serde(default)]
        children: Vec<MicroAtomNode>,
    },
    MicroText {
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<TextStyle>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_lines: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone_expr: Option<String>,
    },
    MicroBadge {
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone_expr: Option<String>,
    },
    MicroMeter {
        current: String,
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<MicroMeterKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone_expr: Option<String>,
    },
    MicroThumb {
        field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        aspect: Option<MicroThumbAspect>,
    },
    MicroSpark {
        data: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mark: Option<SparkMark>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone_expr: Option<String>,
    },
    MicroSpacer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weight: Option<u8>,
    },
}

/// Kind of [`ViewNodeKind::LayoutFrame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutFrameKind {
    BentoGrid,
    Tabs,
    Carousel,
    ViewLens,
}

/// Tab entry for `LayoutFrame(tabs)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameTabSpec {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// Lens projection mode for `LayoutFrame(view_lens)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewLensMode {
    Kanban,
    Quadrant,
    Shelf,
    Timeline,
    List,
}

/// One lens specification inside `LayoutFrame(view_lens)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewLensSpec {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub mode: ViewLensMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_field: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
}

/// Grammar-of-graphics mark for [`ViewNodeKind::VisualPlot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlotMark {
    Bar,
    Line,
    Area,
    Point,
    Arc,
    Lollipop,
    Band,
}

/// Horizontal reference line on [`ViewNodeKind::VisualPlot`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlotReferenceLine {
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
    #[serde(default)]
    pub dashed: bool,
}

/// Declarative annotation rule on [`ViewNodeKind::VisualPlot`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum PlotAnnotation {
    Peak {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
    Trough {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
    Anomaly {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        z_threshold: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
    PointIndex {
        index: usize,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
}

/// Container silhouette for [`ViewNodeKind::PebbleJar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JarShape {
    #[default]
    Mason,
    Flask,
    Pill,
}

/// Scene variant for [`ViewNodeKind::LivingScene`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LivingSceneKind {
    LiveVector,
    LivingDiorama,
}

/// Whitelisted data-bound vector preset for `LivingScene(live_vector)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveVectorPreset {
    LiquidCup,
    SproutPot,
    BudgetOrb,
}

/// Controlled environment aspect for `LivingScene(living_diorama)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DioramaAspect {
    Flourish,
    Weather,
    Warmth,
    Activity,
}

/// Declarative rule driving a [`LivingScene`](ViewNodeKind::LivingScene) diorama.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DioramaRule {
    pub aspect: DioramaAspect,
    pub expr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_state: Option<String>,
}

/// Canvas variant for [`ViewNodeKind::CreativeCanvas`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreativeCanvasKind {
    Moodboard,
    NativeSketch,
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

const fn is_false(v: &bool) -> bool {
    !*v
}

const fn is_default_form_presentation(v: &FormPresentation) -> bool {
    matches!(v, FormPresentation::Compact)
}

const fn is_default_field_input_style(v: &FieldInputStyle) -> bool {
    matches!(v, FieldInputStyle::Auto)
}

const fn is_default_field_input_role(v: &FieldInputRole) -> bool {
    matches!(v, FieldInputRole::Default)
}

/// Form presentation variant for [`ViewNodeKind::Form`] (Item 99 capture_pack P0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormPresentation {
    #[default]
    Compact,
    InlineComposer,
    NaturalDraft,
}

/// Control rendering hint for [`ViewNodeKind::FieldInput`] (Item 99 capture_pack P0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldInputStyle {
    #[default]
    Auto,
    Text,
    Multiline,
    Segmented,
    Pills,
    Dropdown,
}

/// Semantic layout role for [`ViewNodeKind::FieldInput`] inside `InlineComposer` / `NaturalDraft`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldInputRole {
    #[default]
    Default,
    Title,
    Body,
    Meta,
}

/// Contextual cold-start prompt card item attached to [`ViewNodeKind::EmptyState`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptStarterItem {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prefill: BTreeMap<String, HolmValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_form_id: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_style: Option<NodeStyle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone_expr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_filter: Option<CrossFilterSpec>,
    #[serde(flatten)]
    pub kind: ViewNodeKind,
}

/// Cross-platform semantic view primitives (all structural sub-items modeled as child `ViewNode`s).
/// Static inline log entry for [`ViewNodeKind::LogStream`] and `PanelLogStreamSpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogStreamStaticEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Supported programming/markup languages for [`ViewNodeKind::CodeDiff`].
pub const CODE_DIFF_LANGUAGES: &[&str] = &[
    "plain",
    "rust",
    "swift",
    "typescript",
    "javascript",
    "python",
    "json",
    "yaml",
    "bash",
    "sql",
    "toml",
    "markdown",
    "html",
    "css",
];

/// Supported modes for [`ViewNodeKind::ArtifactCanvas`].
pub const ARTIFACT_CANVAS_MODES: &[&str] = &["single", "compare", "gallery"];
/// Supported acceptance check statuses for [`ArtifactCheckItem`].
pub const ARTIFACT_CHECK_STATUSES: &[&str] = &["pass", "fail", "warn", "pending"];
/// Supported layouts for [`ViewNodeKind::NodeGraph`].
pub const NODE_GRAPH_LAYOUTS: &[&str] = &["dag", "state", "layers"];
/// Supported directions for [`ViewNodeKind::NodeGraph`].
pub const NODE_GRAPH_DIRECTIONS: &[&str] = &["lr", "tb"];
/// Supported node statuses for [`NodeGraphNode`].
pub const NODE_GRAPH_STATUSES: &[&str] = &["healthy", "active", "warn", "error", "idle"];
/// Supported edge styles for [`NodeGraphEdge`].
pub const NODE_GRAPH_EDGE_STYLES: &[&str] = &["solid", "dashed"];
/// Supported modes for [`ViewNodeKind::IntervalTrack`].
pub const INTERVAL_TRACK_MODES: &[&str] = &["waterfall", "swimlane", "gantt"];
/// Supported statuses for [`IntervalTrackEntry`].
pub const INTERVAL_TRACK_STATUSES: &[&str] = &["ok", "warn", "error", "running"];

/// Single visual artifact item inside [`ViewNodeKind::ArtifactCanvas`] or `PanelArtifactCanvasSpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactCanvasItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_image_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_attachment_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_local_image_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

/// Outcome acceptance check pill inside [`ViewNodeKind::ArtifactCanvas`] or `PanelArtifactCanvasSpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactCheckItem {
    pub id: String,
    pub label: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Node descriptor inside [`ViewNodeKind::NodeGraph`] or `PanelNodeGraphSpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeGraphNode {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub badges: Vec<String>,
}

/// Directed edge descriptor inside [`ViewNodeKind::NodeGraph`] or `PanelNodeGraphSpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeGraphEdge {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
}

/// Single time/cost/swimlane interval inside [`ViewNodeKind::IntervalTrack`] or `PanelIntervalTrackSpec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntervalTrackEntry {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<String>,
    pub label: String,
    pub start_ms: u64,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric_badge: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Closed 44-primitive view node union (38 IR v1.0 + 3 IR v1.1 + 3 IR v1.2 universal primitives).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewNodeKind {
    Page {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desktop_layout: Option<DesktopLayout>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        archetype: Option<PageArchetype>,
        /// Whether the user explicitly chose a desktop layout in the layout
        /// editor. `false` (the default, and the value for every legacy/seed
        /// document) means `desktop_layout` is merely the authored default and
        /// the archetype composition may still own the page form. Set `true`
        /// by `set_page_layout` so an explicit single-column choice forces the
        /// plain vertical stack.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        layout_explicit: bool,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variant: Option<SectionVariant>,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variant: Option<MetricCardVariant>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        spark_data: Option<String>,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_layout: Option<MicroAtomNode>,
        #[serde(default, skip_serializing_if = "is_false")]
        sortable: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sortable_filter_state_key: Option<String>,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variant: Option<RecordRowVariant>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_layout: Option<MicroAtomNode>,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        starter_prompts: Option<Vec<PromptStarterItem>>,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom_form: Option<Box<ViewNode>>,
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
        #[serde(default, skip_serializing_if = "is_default_form_presentation")]
        presentation: FormPresentation,
        #[serde(default, skip_serializing_if = "is_false")]
        collapsible: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trigger_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ai_assist_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sample_prompts: Option<Vec<String>>,
    },
    FieldInput {
        field: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(default, skip_serializing_if = "is_default_field_input_style")]
        input_style: FieldInputStyle,
        #[serde(default, skip_serializing_if = "is_default_field_input_role")]
        role: FieldInputRole,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_layout: Option<MicroAtomNode>,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_layout: Option<MicroAtomNode>,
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_layout: Option<MicroAtomNode>,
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
        before_text_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_text_field: Option<String>,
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
    // --- v0.6.0 / IR v1.0 sealed primitives (33 + 5 = 38 <= 38) ---
    LayoutFrame {
        frame_kind: LayoutFrameKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        columns: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state_key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tabs: Vec<FrameTabSpec>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lenses: Vec<ViewLensSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        snap: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        card_layout: Option<MicroAtomNode>,
        #[serde(default)]
        children: Vec<ViewNode>,
    },
    VisualPlot {
        mark: PlotMark,
        data: String,
        x: String,
        y: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        band_low: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        band_high: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        reference_lines: Vec<PlotReferenceLine>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        annotations: Vec<PlotAnnotation>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cross_filter_key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_select: Option<ActionBinding>,
    },
    PebbleJar {
        data: String,
        label_field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        date_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capacity: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        jar_shape: Option<JarShape>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shake_enabled: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_pebble_tap: Option<ActionBinding>,
    },
    LivingScene {
        scene_kind: LivingSceneKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vector_preset: Option<LiveVectorPreset>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value_expr: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_expr: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secondary_expr: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        diorama_rules: Vec<DioramaRule>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
    },
    CreativeCanvas {
        canvas_kind: CreativeCanvasKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        angle_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sticker_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_attachment_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_save_sketch: Option<ActionBinding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_move_item: Option<ActionBinding>,
    },
    CodeDiff {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view_mode: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_query: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        diff_text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before_text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        diff_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_path_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_lines: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_message: Option<String>,
    },
    LogStream {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_query: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        entries: Vec<LogStreamStaticEntry>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raw_log: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        log_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timestamp_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        level_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default_collapsed: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        show_level_filter: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_lines: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_message: Option<String>,
    },
    JsonTree {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_query: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        json_field: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        json_text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        initial_expand_depth: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        searchable: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_nodes: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_message: Option<String>,
    },
    ArtifactCanvas {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        items: Vec<ArtifactCanvasItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        checks: Vec<ArtifactCheckItem>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        allow_pin_annotations: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_message: Option<String>,
    },
    NodeGraph {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        direction: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        nodes: Vec<NodeGraphNode>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        edges: Vec<NodeGraphEdge>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selectable: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_message: Option<String>,
    },
    IntervalTrack {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit_label: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        intervals: Vec<IntervalTrackEntry>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        empty_message: Option<String>,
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
            | ViewNodeKind::Form { children, .. }
            | ViewNodeKind::LayoutFrame { children, .. } => children
                .iter()
                .map(|node| (ContainerSlot::Children, node))
                .collect(),
            ViewNodeKind::ActionChips {
                children,
                custom_form,
                ..
            } => {
                let mut out: Vec<(ContainerSlot, &ViewNode)> = children
                    .iter()
                    .map(|node| (ContainerSlot::Children, node))
                    .collect();
                if let Some(form) = custom_form.as_deref() {
                    out.push((ContainerSlot::Children, form));
                }
                out
            }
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
            | ViewNodeKind::TactileDial { .. }
            | ViewNodeKind::VisualPlot { .. }
            | ViewNodeKind::PebbleJar { .. }
            | ViewNodeKind::LivingScene { .. }
            | ViewNodeKind::CreativeCanvas { .. }
            | ViewNodeKind::CodeDiff { .. }
            | ViewNodeKind::LogStream { .. }
            | ViewNodeKind::JsonTree { .. }
            | ViewNodeKind::ArtifactCanvas { .. }
            | ViewNodeKind::NodeGraph { .. }
            | ViewNodeKind::IntervalTrack { .. } => Vec::new(),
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
            | (ViewNodeKind::ActionChips { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::Form { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::LayoutFrame { children, .. }, ContainerSlot::Children) => {
                Some(children)
            }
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
            | (ViewNodeKind::ActionChips { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::Form { children, .. }, ContainerSlot::Children)
            | (ViewNodeKind::LayoutFrame { children, .. }, ContainerSlot::Children) => {
                Some(children)
            }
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
            | ViewNodeKind::Form { children, .. }
            | ViewNodeKind::LayoutFrame { children, .. } => {
                for child in children {
                    if let Some(found) = child.find_node_mut(id) {
                        return Some(found);
                    }
                }
                None
            }
            ViewNodeKind::ActionChips {
                children,
                custom_form,
                ..
            } => {
                for child in children {
                    if let Some(found) = child.find_node_mut(id) {
                        return Some(found);
                    }
                }
                if let Some(form) = custom_form.as_deref_mut() {
                    return form.find_node_mut(id);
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
            | ViewNodeKind::TactileDial { .. }
            | ViewNodeKind::VisualPlot { .. }
            | ViewNodeKind::PebbleJar { .. }
            | ViewNodeKind::LivingScene { .. }
            | ViewNodeKind::CreativeCanvas { .. }
            | ViewNodeKind::CodeDiff { .. }
            | ViewNodeKind::LogStream { .. }
            | ViewNodeKind::JsonTree { .. }
            | ViewNodeKind::ArtifactCanvas { .. }
            | ViewNodeKind::NodeGraph { .. }
            | ViewNodeKind::IntervalTrack { .. } => None,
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
            | ViewNodeKind::CompareSlider { title, .. }
            | ViewNodeKind::VisualPlot { title, .. }
            | ViewNodeKind::PebbleJar { title, .. }
            | ViewNodeKind::LivingScene { title, .. }
            | ViewNodeKind::CreativeCanvas { title, .. }
            | ViewNodeKind::CodeDiff { title, .. }
            | ViewNodeKind::LogStream { title, .. }
            | ViewNodeKind::JsonTree { title, .. }
            | ViewNodeKind::ArtifactCanvas { title, .. }
            | ViewNodeKind::NodeGraph { title, .. }
            | ViewNodeKind::IntervalTrack { title, .. } => title.as_deref(),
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
            | ViewNodeKind::ActionChips { .. }
            | ViewNodeKind::LayoutFrame { .. } => None,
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
            Self::LayoutFrame { .. } => "layout_frame",
            Self::VisualPlot { .. } => "visual_plot",
            Self::PebbleJar { .. } => "pebble_jar",
            Self::LivingScene { .. } => "living_scene",
            Self::CreativeCanvas { .. } => "creative_canvas",
            Self::CodeDiff { .. } => "code_diff",
            Self::LogStream { .. } => "log_stream",
            Self::JsonTree { .. } => "json_tree",
            Self::ArtifactCanvas { .. } => "artifact_canvas",
            Self::NodeGraph { .. } => "node_graph",
            Self::IntervalTrack { .. } => "interval_track",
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
            Self::LayoutFrame { .. } => "布局容器",
            Self::VisualPlot { .. } => "图形图表",
            Self::PebbleJar { .. } => "弹珠罐",
            Self::LivingScene { .. } => "灵动场景",
            Self::CreativeCanvas { .. } => "创意画布",
            Self::CodeDiff { .. } => "代码差异",
            Self::LogStream { .. } => "日志流",
            Self::JsonTree { .. } => "结构化树",
            Self::ArtifactCanvas { .. } => "视觉核验画布",
            Self::NodeGraph { .. } => "结构拓扑图",
            Self::IntervalTrack { .. } => "时间泳道轨",
        }
    }

    /// Allowed scalar/object property names for `ui.update_node` RFC 7396 merge patches.
    /// Structural child arrays (`children`, `toolbar`, `item_template`, `empty_state`), `id`, and `type` are excluded.
    #[must_use]
    pub const fn allowed_patch_fields(&self) -> &'static [&'static str] {
        match self {
            Self::Page { .. } => &[
                "title",
                "subtitle",
                "desktop_layout",
                "archetype",
                "layout_explicit",
            ],
            Self::Section { .. } => &["title", "subtitle", "variant"],
            Self::VStack { .. } | Self::HStack { .. } => &["spacing", "alignment"],
            Self::MetricGrid { .. } => &["columns"],
            Self::MetricCard { .. } => &[
                "label",
                "value",
                "subtitle",
                "tone",
                "variant",
                "target",
                "spark_data",
            ],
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
            Self::List { .. } => &[
                "data",
                "on_delete",
                "card_layout",
                "sortable",
                "sort_field",
                "sortable_filter_state_key",
            ],
            Self::RecordRow { .. } => &[
                "title",
                "subtitle",
                "trailing",
                "badge",
                "tone",
                "progress",
                "on_tap",
                "variant",
                "card_layout",
            ],
            Self::EmptyState { .. } => &["icon", "title", "subtitle", "action", "action_label"],
            Self::Text { .. } => &["content", "style", "tone"],
            Self::ActionChips { .. } => &["custom_label"],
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
                "presentation",
                "collapsible",
                "trigger_label",
                "ai_assist_label",
                "sample_prompts",
            ],
            Self::FieldInput { .. } => &["field", "label", "placeholder", "input_style", "role"],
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
                "card_layout",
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
                "card_layout",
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
                "card_layout",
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
                "before_text_field",
                "after_text_field",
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
            Self::LayoutFrame { .. } => &[
                "frame_kind",
                "columns",
                "state_key",
                "data",
                "tabs",
                "lenses",
                "snap",
                "card_layout",
            ],
            Self::VisualPlot { .. } => &[
                "mark",
                "data",
                "x",
                "y",
                "band_low",
                "band_high",
                "reference_lines",
                "annotations",
                "title",
                "y_label",
                "tone",
                "cross_filter_key",
                "on_select",
            ],
            Self::PebbleJar { .. } => &[
                "data",
                "label_field",
                "value_field",
                "date_field",
                "tone_field",
                "capacity",
                "jar_shape",
                "title",
                "shake_enabled",
                "on_pebble_tap",
            ],
            Self::LivingScene { .. } => &[
                "scene_kind",
                "vector_preset",
                "value_expr",
                "max_expr",
                "secondary_expr",
                "diorama_rules",
                "title",
                "caption",
                "tone",
            ],
            Self::CreativeCanvas { .. } => &[
                "canvas_kind",
                "data",
                "media_field",
                "caption_field",
                "x_field",
                "y_field",
                "angle_field",
                "sticker_field",
                "base_attachment_id",
                "title",
                "on_save_sketch",
                "on_move_item",
            ],
            Self::CodeDiff { .. } => &[
                "title",
                "file_path",
                "language",
                "view_mode",
                "source_query",
                "diff_text",
                "before_text",
                "after_text",
                "diff_field",
                "before_field",
                "after_field",
                "file_path_field",
                "language_field",
                "max_lines",
                "empty_message",
            ],
            Self::LogStream { .. } => &[
                "title",
                "source_query",
                "entries",
                "raw_log",
                "log_field",
                "timestamp_field",
                "level_field",
                "group_field",
                "message_field",
                "detail_field",
                "default_collapsed",
                "show_level_filter",
                "max_lines",
                "empty_message",
            ],
            Self::JsonTree { .. } => &[
                "title",
                "source_query",
                "json_field",
                "json_text",
                "initial_expand_depth",
                "searchable",
                "max_nodes",
                "empty_message",
            ],
            Self::ArtifactCanvas { .. } => &[
                "title",
                "mode",
                "items",
                "checks",
                "allow_pin_annotations",
                "empty_message",
            ],
            Self::NodeGraph { .. } => &[
                "title",
                "layout",
                "direction",
                "nodes",
                "edges",
                "selectable",
                "empty_message",
            ],
            Self::IntervalTrack { .. } => &[
                "title",
                "mode",
                "total_ms",
                "unit_label",
                "intervals",
                "empty_message",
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
