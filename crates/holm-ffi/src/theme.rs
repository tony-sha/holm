//! UniFFI bindings for curated island ThemeSpec persistence (Theme Studio v1).
//!
//! Strictly flat enums/records with zero arbitrary CSS or hex strings.
//! Persisting a theme appends a new immutable revision so Time Machine can roll back anytime.

use holm_agent_bridge::theme_normalize::CURATED_THEME_ACCENTS;
use holm_ir::{
    IslandIr, ThemeBanner, ThemeChartGeometry, ThemeDensity, ThemeDividerStyle,
    ThemeElevationModel, ThemeProgressStyle, ThemeSpec, ThemeStyle, ThemeSurface, ThemeTypography,
};

use crate::{current_unix_ms, FfiRevisionInfo, HolmEngine, HolmFfiError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiThemeStyle {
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

impl From<ThemeStyle> for FfiThemeStyle {
    fn from(v: ThemeStyle) -> Self {
        match v {
            ThemeStyle::Native => Self::Native,
            ThemeStyle::EditorialPaper => Self::EditorialPaper,
            ThemeStyle::SwissBrutal => Self::SwissBrutal,
            ThemeStyle::CyberTelemetry => Self::CyberTelemetry,
            ThemeStyle::BentoGlass => Self::BentoGlass,
            ThemeStyle::EinkMono => Self::EinkMono,
            ThemeStyle::WashiJournal => Self::WashiJournal,
            ThemeStyle::RetroArcade => Self::RetroArcade,
            ThemeStyle::FilmStudio => Self::FilmStudio,
            ThemeStyle::BotanicalZen => Self::BotanicalZen,
            ThemeStyle::BlueprintArch => Self::BlueprintArch,
            ThemeStyle::WarmClay => Self::WarmClay,
        }
    }
}

impl From<FfiThemeStyle> for ThemeStyle {
    fn from(v: FfiThemeStyle) -> Self {
        match v {
            FfiThemeStyle::Native => Self::Native,
            FfiThemeStyle::EditorialPaper => Self::EditorialPaper,
            FfiThemeStyle::SwissBrutal => Self::SwissBrutal,
            FfiThemeStyle::CyberTelemetry => Self::CyberTelemetry,
            FfiThemeStyle::BentoGlass => Self::BentoGlass,
            FfiThemeStyle::EinkMono => Self::EinkMono,
            FfiThemeStyle::WashiJournal => Self::WashiJournal,
            FfiThemeStyle::RetroArcade => Self::RetroArcade,
            FfiThemeStyle::FilmStudio => Self::FilmStudio,
            FfiThemeStyle::BotanicalZen => Self::BotanicalZen,
            FfiThemeStyle::BlueprintArch => Self::BlueprintArch,
            FfiThemeStyle::WarmClay => Self::WarmClay,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiThemeSurface {
    Auto,
    Clean,
    Textured,
    Glass,
    Flat,
}

impl From<ThemeSurface> for FfiThemeSurface {
    fn from(v: ThemeSurface) -> Self {
        match v {
            ThemeSurface::Auto => Self::Auto,
            ThemeSurface::Clean => Self::Clean,
            ThemeSurface::Textured => Self::Textured,
            ThemeSurface::Glass => Self::Glass,
            ThemeSurface::Flat => Self::Flat,
        }
    }
}

impl From<FfiThemeSurface> for ThemeSurface {
    fn from(v: FfiThemeSurface) -> Self {
        match v {
            FfiThemeSurface::Auto => Self::Auto,
            FfiThemeSurface::Clean => Self::Clean,
            FfiThemeSurface::Textured => Self::Textured,
            FfiThemeSurface::Glass => Self::Glass,
            FfiThemeSurface::Flat => Self::Flat,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiThemeTypography {
    Auto,
    Sans,
    Serif,
    Mono,
    Rounded,
}

impl From<ThemeTypography> for FfiThemeTypography {
    fn from(v: ThemeTypography) -> Self {
        match v {
            ThemeTypography::Auto => Self::Auto,
            ThemeTypography::Sans => Self::Sans,
            ThemeTypography::Serif => Self::Serif,
            ThemeTypography::Mono => Self::Mono,
            ThemeTypography::Rounded => Self::Rounded,
        }
    }
}

impl From<FfiThemeTypography> for ThemeTypography {
    fn from(v: FfiThemeTypography) -> Self {
        match v {
            FfiThemeTypography::Auto => Self::Auto,
            FfiThemeTypography::Sans => Self::Sans,
            FfiThemeTypography::Serif => Self::Serif,
            FfiThemeTypography::Mono => Self::Mono,
            FfiThemeTypography::Rounded => Self::Rounded,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiThemeDensity {
    Comfortable,
    Compact,
}

impl From<ThemeDensity> for FfiThemeDensity {
    fn from(v: ThemeDensity) -> Self {
        match v {
            ThemeDensity::Comfortable => Self::Comfortable,
            ThemeDensity::Compact => Self::Compact,
        }
    }
}

impl From<FfiThemeDensity> for ThemeDensity {
    fn from(v: FfiThemeDensity) -> Self {
        match v {
            FfiThemeDensity::Comfortable => Self::Comfortable,
            FfiThemeDensity::Compact => Self::Compact,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiThemeBanner {
    None,
    Horizon,
    Grid,
    Dots,
    Wash,
}

impl From<ThemeBanner> for FfiThemeBanner {
    fn from(v: ThemeBanner) -> Self {
        match v {
            ThemeBanner::None => Self::None,
            ThemeBanner::Horizon => Self::Horizon,
            ThemeBanner::Grid => Self::Grid,
            ThemeBanner::Dots => Self::Dots,
            ThemeBanner::Wash => Self::Wash,
        }
    }
}

impl From<FfiThemeBanner> for ThemeBanner {
    fn from(v: FfiThemeBanner) -> Self {
        match v {
            FfiThemeBanner::None => Self::None,
            FfiThemeBanner::Horizon => Self::Horizon,
            FfiThemeBanner::Grid => Self::Grid,
            FfiThemeBanner::Dots => Self::Dots,
            FfiThemeBanner::Wash => Self::Wash,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Enum)]
pub enum FfiThemeProgressStyle {
    #[default]
    Auto,
    BarRounded,
    BarSharp,
    Segmented,
    Ticks,
    InkBrush,
}

impl From<ThemeProgressStyle> for FfiThemeProgressStyle {
    fn from(v: ThemeProgressStyle) -> Self {
        match v {
            ThemeProgressStyle::Auto => Self::Auto,
            ThemeProgressStyle::BarRounded => Self::BarRounded,
            ThemeProgressStyle::BarSharp => Self::BarSharp,
            ThemeProgressStyle::Segmented => Self::Segmented,
            ThemeProgressStyle::Ticks => Self::Ticks,
            ThemeProgressStyle::InkBrush => Self::InkBrush,
        }
    }
}

impl From<FfiThemeProgressStyle> for ThemeProgressStyle {
    fn from(v: FfiThemeProgressStyle) -> Self {
        match v {
            FfiThemeProgressStyle::Auto => Self::Auto,
            FfiThemeProgressStyle::BarRounded => Self::BarRounded,
            FfiThemeProgressStyle::BarSharp => Self::BarSharp,
            FfiThemeProgressStyle::Segmented => Self::Segmented,
            FfiThemeProgressStyle::Ticks => Self::Ticks,
            FfiThemeProgressStyle::InkBrush => Self::InkBrush,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Enum)]
pub enum FfiThemeDividerStyle {
    #[default]
    Auto,
    Hairline,
    Dashed,
    DoubleRule,
    Dotted,
    Spacer,
}

impl From<ThemeDividerStyle> for FfiThemeDividerStyle {
    fn from(v: ThemeDividerStyle) -> Self {
        match v {
            ThemeDividerStyle::Auto => Self::Auto,
            ThemeDividerStyle::Hairline => Self::Hairline,
            ThemeDividerStyle::Dashed => Self::Dashed,
            ThemeDividerStyle::DoubleRule => Self::DoubleRule,
            ThemeDividerStyle::Dotted => Self::Dotted,
            ThemeDividerStyle::Spacer => Self::Spacer,
        }
    }
}

impl From<FfiThemeDividerStyle> for ThemeDividerStyle {
    fn from(v: FfiThemeDividerStyle) -> Self {
        match v {
            FfiThemeDividerStyle::Auto => Self::Auto,
            FfiThemeDividerStyle::Hairline => Self::Hairline,
            FfiThemeDividerStyle::Dashed => Self::Dashed,
            FfiThemeDividerStyle::DoubleRule => Self::DoubleRule,
            FfiThemeDividerStyle::Dotted => Self::Dotted,
            FfiThemeDividerStyle::Spacer => Self::Spacer,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Enum)]
pub enum FfiThemeChartGeometry {
    #[default]
    Auto,
    Smooth,
    Crisp,
    Stepped,
    Capsule,
    Hatched,
}

impl From<ThemeChartGeometry> for FfiThemeChartGeometry {
    fn from(v: ThemeChartGeometry) -> Self {
        match v {
            ThemeChartGeometry::Auto => Self::Auto,
            ThemeChartGeometry::Smooth => Self::Smooth,
            ThemeChartGeometry::Crisp => Self::Crisp,
            ThemeChartGeometry::Stepped => Self::Stepped,
            ThemeChartGeometry::Capsule => Self::Capsule,
            ThemeChartGeometry::Hatched => Self::Hatched,
        }
    }
}

impl From<FfiThemeChartGeometry> for ThemeChartGeometry {
    fn from(v: FfiThemeChartGeometry) -> Self {
        match v {
            FfiThemeChartGeometry::Auto => Self::Auto,
            FfiThemeChartGeometry::Smooth => Self::Smooth,
            FfiThemeChartGeometry::Crisp => Self::Crisp,
            FfiThemeChartGeometry::Stepped => Self::Stepped,
            FfiThemeChartGeometry::Capsule => Self::Capsule,
            FfiThemeChartGeometry::Hatched => Self::Hatched,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Enum)]
pub enum FfiThemeElevationModel {
    #[default]
    Auto,
    Flat,
    SoftShadow,
    HardOffset,
    Frosted,
    Recessed,
}

impl From<ThemeElevationModel> for FfiThemeElevationModel {
    fn from(v: ThemeElevationModel) -> Self {
        match v {
            ThemeElevationModel::Auto => Self::Auto,
            ThemeElevationModel::Flat => Self::Flat,
            ThemeElevationModel::SoftShadow => Self::SoftShadow,
            ThemeElevationModel::HardOffset => Self::HardOffset,
            ThemeElevationModel::Frosted => Self::Frosted,
            ThemeElevationModel::Recessed => Self::Recessed,
        }
    }
}

impl From<FfiThemeElevationModel> for ThemeElevationModel {
    fn from(v: FfiThemeElevationModel) -> Self {
        match v {
            FfiThemeElevationModel::Auto => Self::Auto,
            FfiThemeElevationModel::Flat => Self::Flat,
            FfiThemeElevationModel::SoftShadow => Self::SoftShadow,
            FfiThemeElevationModel::HardOffset => Self::HardOffset,
            FfiThemeElevationModel::Frosted => Self::Frosted,
            FfiThemeElevationModel::Recessed => Self::Recessed,
        }
    }
}

/// Flat declarative ThemeSpec exported over UniFFI (including 4 v0.6.0 morphological tokens).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThemeSpec {
    pub style: FfiThemeStyle,
    pub accent: Option<String>,
    pub surface: FfiThemeSurface,
    pub typography: FfiThemeTypography,
    pub density: FfiThemeDensity,
    pub banner: FfiThemeBanner,
    pub progress_style: FfiThemeProgressStyle,
    pub divider_style: FfiThemeDividerStyle,
    pub chart_geometry: FfiThemeChartGeometry,
    pub elevation_model: FfiThemeElevationModel,
}

impl From<ThemeSpec> for FfiThemeSpec {
    fn from(v: ThemeSpec) -> Self {
        Self {
            style: v.style.into(),
            accent: v.accent,
            surface: v.surface.into(),
            typography: v.typography.into(),
            density: v.density.into(),
            banner: v.banner.into(),
            progress_style: v.progress_style.into(),
            divider_style: v.divider_style.into(),
            chart_geometry: v.chart_geometry.into(),
            elevation_model: v.elevation_model.into(),
        }
    }
}

impl From<FfiThemeSpec> for ThemeSpec {
    fn from(v: FfiThemeSpec) -> Self {
        Self {
            style: v.style.into(),
            accent: v.accent,
            surface: v.surface.into(),
            typography: v.typography.into(),
            density: v.density.into(),
            banner: v.banner.into(),
            pack_palette: None,
            progress_style: v.progress_style.into(),
            divider_style: v.divider_style.into(),
            chart_geometry: v.chart_geometry.into(),
            elevation_model: v.elevation_model.into(),
        }
    }
}

#[uniffi::export]
impl HolmEngine {
    /// Returns the active `FfiThemeSpec` attached to an island's current head revision.
    pub fn get_island_theme(&self, island_id: String) -> Result<FfiThemeSpec, HolmFfiError> {
        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON for '{island_id}': {e}"),
            })?;
        Ok(ir.theme.unwrap_or_default().into())
    }

    /// Updates an island's curated `ThemeSpec` as a new immutable revision (schema_rev unchanged).
    /// Rejects non-curated accents (hex/CSS strings) and keeps E-Ink Mono strictly zero-color.
    pub fn set_island_theme(
        &self,
        island_id: String,
        theme: FfiThemeSpec,
        now_ms: i64,
    ) -> Result<FfiRevisionInfo, HolmFfiError> {
        let mut spec: ThemeSpec = theme.into();
        if let Some(ref raw_accent) = spec.accent {
            let lowered = raw_accent.trim().to_ascii_lowercase();
            if !CURATED_THEME_ACCENTS.contains(&lowered.as_str()) {
                return Err(HolmFfiError::InvalidInput {
                    message: format!("unsupported theme accent '{raw_accent}'"),
                });
            }
            spec.accent = Some(lowered);
        }
        if spec.style == ThemeStyle::EinkMono {
            spec.accent = None;
        }

        let storage = self.lock_storage()?;
        let head = storage.get_head_revision(&island_id)?;
        let mut ir: IslandIr =
            serde_json::from_str(&head.ir_json).map_err(|e| HolmFfiError::Runtime {
                message: format!("invalid head IR JSON for '{island_id}': {e}"),
            })?;
        ir.theme = if spec == ThemeSpec::default() {
            None
        } else {
            Some(spec.clone())
        };
        let next_ir_json = serde_json::to_string(&ir).map_err(|e| HolmFfiError::Runtime {
            message: format!("failed to serialize updated IR JSON: {e}"),
        })?;
        let ts = if now_ms > 0 {
            now_ms
        } else {
            current_unix_ms()
        };
        let summary = format!("更新主题为 {}", spec.style.as_str());
        let rev =
            storage.commit_revision(&island_id, None, &next_ir_json, None, &summary, false, ts)?;
        Ok(rev.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAFFEINE_SEED: &str = include_str!("../../../seeds/caffeine_tracker.json");

    #[test]
    fn theme_roundtrip_and_accent_sanitization() {
        let engine = HolmEngine::open_in_memory().expect("open engine");
        let island_id = engine
            .install_seed_if_empty(CAFFEINE_SEED.to_string())
            .expect("install seed");

        let initial = engine
            .get_island_theme(island_id.clone())
            .expect("get default theme");
        assert_eq!(initial.style, FfiThemeStyle::Native);

        let rev = engine
            .set_island_theme(
                island_id.clone(),
                FfiThemeSpec {
                    style: FfiThemeStyle::EditorialPaper,
                    accent: Some("Amber".to_string()),
                    surface: FfiThemeSurface::Textured,
                    typography: FfiThemeTypography::Serif,
                    density: FfiThemeDensity::Compact,
                    banner: FfiThemeBanner::Horizon,
                    progress_style: FfiThemeProgressStyle::InkBrush,
                    divider_style: FfiThemeDividerStyle::DoubleRule,
                    chart_geometry: FfiThemeChartGeometry::Smooth,
                    elevation_model: FfiThemeElevationModel::SoftShadow,
                },
                1_797_818_400_000,
            )
            .expect("set editorial paper");
        assert_eq!(rev.schema_rev, 1);

        let loaded = engine
            .get_island_theme(island_id.clone())
            .expect("get updated theme");
        assert_eq!(loaded.style, FfiThemeStyle::EditorialPaper);
        assert_eq!(loaded.accent.as_deref(), Some("amber"));
        assert_eq!(loaded.surface, FfiThemeSurface::Textured);
        assert_eq!(loaded.typography, FfiThemeTypography::Serif);
        assert_eq!(loaded.density, FfiThemeDensity::Compact);
        assert_eq!(loaded.banner, FfiThemeBanner::Horizon);
        assert_eq!(loaded.progress_style, FfiThemeProgressStyle::InkBrush);
        assert_eq!(loaded.divider_style, FfiThemeDividerStyle::DoubleRule);
        assert_eq!(loaded.chart_geometry, FfiThemeChartGeometry::Smooth);
        assert_eq!(loaded.elevation_model, FfiThemeElevationModel::SoftShadow);

        // Reject arbitrary hex / CSS injection.
        assert!(engine
            .set_island_theme(
                island_id.clone(),
                FfiThemeSpec {
                    style: FfiThemeStyle::SwissBrutal,
                    accent: Some("#ff0000".to_string()),
                    surface: FfiThemeSurface::Auto,
                    typography: FfiThemeTypography::Auto,
                    density: FfiThemeDensity::Comfortable,
                    banner: FfiThemeBanner::None,
                    progress_style: FfiThemeProgressStyle::Auto,
                    divider_style: FfiThemeDividerStyle::Auto,
                    chart_geometry: FfiThemeChartGeometry::Auto,
                    elevation_model: FfiThemeElevationModel::Auto,
                },
                1_797_818_401_000,
            )
            .is_err());

        // E-Ink Mono strips accent automatically.
        engine
            .set_island_theme(
                island_id.clone(),
                FfiThemeSpec {
                    style: FfiThemeStyle::EinkMono,
                    accent: Some("emerald".to_string()),
                    surface: FfiThemeSurface::Flat,
                    typography: FfiThemeTypography::Mono,
                    density: FfiThemeDensity::Comfortable,
                    banner: FfiThemeBanner::Dots,
                    progress_style: FfiThemeProgressStyle::Auto,
                    divider_style: FfiThemeDividerStyle::Auto,
                    chart_geometry: FfiThemeChartGeometry::Auto,
                    elevation_model: FfiThemeElevationModel::Auto,
                },
                1_797_818_402_000,
            )
            .expect("set eink mono");
        let eink = engine.get_island_theme(island_id).expect("get eink");
        assert_eq!(eink.style, FfiThemeStyle::EinkMono);
        assert!(eink.accent.is_none());
    }
}
