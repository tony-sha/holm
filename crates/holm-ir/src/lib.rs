//! Declarative IR v0.5, closed [`HolmValue`], anti-fragile typed patches, and view-tree diff for Holm.

pub mod a2ui_adapter;
pub mod diff;
pub mod ir;
pub mod patch;
pub mod theme_pack;
pub mod value;

pub use a2ui_adapter::{
    lower_a2ui_to_island_ir, lower_a2ui_to_panel_spec, slugify_island_id, A2uiError,
    A2uiIslandLowering, A2uiIslandOptions, CanonicalPanelSpec, PanelAction,
    PanelArtifactCanvasSpec, PanelChoiceCardMetric, PanelChoiceCardOption, PanelChoiceCardsSpec,
    PanelCodeDiffSpec, PanelField, PanelFieldOption, PanelIntervalTrackSpec, PanelJsonTreeSpec,
    PanelLogStreamSpec, PanelNodeGraphSpec, PanelSection, PanelSectionItem,
    CANONICAL_PANEL_SCHEMA_VERSION, MAX_A2UI_COMPONENTS, MAX_A2UI_DEPTH, MAX_A2UI_STRING_CHARS,
};
pub use diff::{
    count_diff_summary, diff_ir, format_one_line_summary, ChangeScope, ChangeSummaryItem,
    DiffSummaryCounts, IrDiff, NodeDiffEntry, NodeDiffKind,
};
pub use ir::{
    ActionBinding, ActionDef, ActionStep, ArtifactCanvasItem, ArtifactCheckItem, BucketFillSpec,
    ButtonStyle, ChartType, ConfirmSpec, ContainerSlot, CreativeCanvasKind, CrossFilterSpec,
    CustomThemeDesign, DesktopColumn, DesktopLayout, DioramaAspect, DioramaRule, EntitySpec,
    FieldInputRole, FieldInputStyle, FieldSpec, FieldType, FormMode, FormPresentation,
    FrameTabSpec, HapticStyle, IndexSlot, IntervalTrackEntry, IslandIr, IslandMeta, JarShape,
    LayoutFrameKind, LiveVectorPreset, LivingSceneKind, LogStreamStaticEntry, MetricCardVariant,
    MicroAtomNode, MicroMeterKind, MicroThumbAspect, NodeEmphasis, NodeGraphEdge, NodeGraphNode,
    NodeMotion, NodePattern, NodeShape, NodeSpan, NodeStyle, NodeSurface, OrderSpec, PageArchetype,
    PickerStyle, PlotAnnotation, PlotMark, PlotReferenceLine, PresentationMode, PromptStarterItem,
    QuerySpec, RecordRowVariant, ReminderRule, ReminderSpec, ResolvedThemeMorphology, SchemaSpec,
    SectionVariant, SortDirection, SparkMark, StackAlignment, StateFieldSpec, TextStyle,
    ThemeAppearance, ThemeBanner, ThemeChartGeometry, ThemeDensity, ThemeDividerStyle,
    ThemeElevationModel, ThemeProgressStyle, ThemeSpec, ThemeStyle, ThemeSurface, ThemeTypography,
    ThresholdLine, ThresholdOperator, TimerMode, Tone, ViewLensMode, ViewLensSpec, ViewNode,
    ViewNodeKind, ARTIFACT_CANVAS_MODES, ARTIFACT_CHECK_STATUSES, CODE_DIFF_LANGUAGES,
    INTERVAL_TRACK_MODES, INTERVAL_TRACK_STATUSES, IR_VERSION_V0_5, IR_VERSION_V1_0,
    IR_VERSION_V1_1, IR_VERSION_V1_2, MAX_MICRO_ATOM_CHILDREN, MAX_MICRO_ATOM_DEPTH,
    MAX_MICRO_ATOM_NODES, MAX_PEBBLES, MAX_TONE_EXPR_LEN, NODE_GRAPH_DIRECTIONS,
    NODE_GRAPH_EDGE_STYLES, NODE_GRAPH_LAYOUTS, NODE_GRAPH_STATUSES, STICKER_WHITELIST,
};
pub use patch::{
    apply_patch_bundle, PatchBundle, PatchDiagnostic, PatchErrorCode, PatchOp, PositionAnchor,
    ShapeOutput, UnsupportedAlternative, UnsupportedCapability,
};
pub use theme_pack::{
    contrast_ratio_hex, contrast_ratio_rgb, is_valid_hex_color, parse_and_validate_theme_pack,
    parse_hex_rgb, relative_luminance, validate_theme_pack, validate_theme_pack_palette, ThemePack,
    ThemePackError, ThemePackModePalette, ThemePackPalette, MAX_THEME_PACK_BYTES,
    THEME_PACK_SCHEMA_VERSION, WCAG_AA_MIN_CONTRAST,
};
pub use value::HolmValue;
