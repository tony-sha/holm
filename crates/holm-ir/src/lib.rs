//! Declarative IR v0.5, closed [`HolmValue`], anti-fragile typed patches, and view-tree diff for Holm.

pub mod diff;
pub mod ir;
pub mod patch;
pub mod theme_pack;
pub mod value;

pub use diff::{
    count_diff_summary, diff_ir, format_one_line_summary, ChangeScope, ChangeSummaryItem,
    DiffSummaryCounts, IrDiff, NodeDiffEntry, NodeDiffKind,
};
pub use ir::{
    ActionBinding, ActionDef, ActionStep, BucketFillSpec, ButtonStyle, ChartType, ConfirmSpec,
    ContainerSlot, DesktopColumn, DesktopLayout, EntitySpec, FieldSpec, FieldType, FormMode,
    HapticStyle, IndexSlot, IslandIr, IslandMeta, OrderSpec, PickerStyle, PresentationMode,
    QuerySpec, ReminderRule, ReminderSpec, SchemaSpec, SortDirection, StackAlignment,
    StateFieldSpec, TextStyle, ThemeBanner, ThemeDensity, ThemeSpec, ThemeStyle, ThemeSurface,
    ThemeTypography, ThresholdLine, ThresholdOperator, TimerMode, Tone, ViewNode, ViewNodeKind,
    IR_VERSION_V0_5,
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
