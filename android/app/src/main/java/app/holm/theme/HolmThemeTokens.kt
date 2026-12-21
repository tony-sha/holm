package app.holm.theme

import androidx.compose.foundation.Canvas
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow

enum class ThemeStyle(val wireName: String) {
    NATIVE("native"),
    EDITORIAL_PAPER("editorial_paper"),
    SWISS_BRUTAL("swiss_brutal"),
    CYBER_TELEMETRY("cyber_telemetry"),
    BENTO_GLASS("bento_glass"),
    EINK_MONO("eink_mono"),
    WASHI_JOURNAL("washi_journal"),
    RETRO_ARCADE("retro_arcade"),
    FILM_STUDIO("film_studio"),
    BOTANICAL_ZEN("botanical_zen"),
    BLUEPRINT_ARCH("blueprint_arch"),
    WARM_CLAY("warm_clay"),
    ;

    companion object {
        fun fromWire(value: String?): ThemeStyle =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: NATIVE
    }
}

enum class SurfaceKnob(val wireName: String) {
    AUTO("auto"),
    CLEAN("clean"),
    TEXTURED("textured"),
    GLASS("glass"),
    FLAT("flat"),
    ;

    companion object {
        fun fromWire(value: String?): SurfaceKnob =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: AUTO
    }
}

enum class TypographyKnob(val wireName: String) {
    AUTO("auto"),
    SANS("sans"),
    SERIF("serif"),
    MONO("mono"),
    ROUNDED("rounded"),
    ;

    companion object {
        fun fromWire(value: String?): TypographyKnob =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: AUTO
    }
}

enum class DensityKnob(val wireName: String) {
    COMFORTABLE("comfortable"),
    COMPACT("compact"),
    ;

    companion object {
        fun fromWire(value: String?): DensityKnob =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: COMFORTABLE
    }
}

enum class BannerStyle(val wireName: String) {
    NONE("none"),
    HORIZON("horizon"),
    GRID("grid"),
    DOTS("dots"),
    WASH("wash"),
    ;

    companion object {
        fun fromWire(value: String?): BannerStyle =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: NONE
    }
}

enum class ColorModePreference(val wireName: String) {
    SYSTEM("system"),
    LIGHT("light"),
    DARK("dark"),
    ;

    companion object {
        fun fromWire(value: String?): ColorModePreference =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: SYSTEM
    }
}

enum class ChartVisualKind {
    ROUNDED_SMOOTH,
    SHARP_EDITORIAL,
    BRUTAL_STEPPED,
    TELEMETRY_GLOW,
    GLASS_CAPSULE,
    EINK_HATCHED,
    WASHI_SOFT,
    ARCADE_PIXEL,
    FILM_FRAME,
    ZEN_ORGANIC,
    BLUEPRINT_DRAFT,
    CLAY_CAPSULE,
}

// ---------------------------------------------------------------------------
// IR v1.0 Morphological Geometry Tokens (4 tokens x 12 themes)
// ---------------------------------------------------------------------------

enum class ThemeProgressStyle(val wireName: String) {
    AUTO("auto"),
    BAR_ROUNDED("bar_rounded"),
    BAR_SHARP("bar_sharp"),
    SEGMENTED("segmented"),
    TICKS("ticks"),
    INK_BRUSH("ink_brush"),
    ;

    companion object {
        fun fromWire(value: String?): ThemeProgressStyle =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: AUTO
    }
}

enum class ThemeDividerStyle(val wireName: String) {
    AUTO("auto"),
    HAIRLINE("hairline"),
    DASHED("dashed"),
    DOUBLE_RULE("double_rule"),
    DOTTED("dotted"),
    SPACER("spacer"),
    ;

    companion object {
        fun fromWire(value: String?): ThemeDividerStyle =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: AUTO
    }
}

enum class ThemeChartGeometry(val wireName: String) {
    AUTO("auto"),
    SMOOTH("smooth"),
    CRISP("crisp"),
    STEPPED("stepped"),
    CAPSULE("capsule"),
    HATCHED("hatched"),
    ;

    companion object {
        fun fromWire(value: String?): ThemeChartGeometry =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: AUTO
    }
}

enum class ThemeElevationModel(val wireName: String) {
    AUTO("auto"),
    FLAT("flat"),
    SOFT_SHADOW("soft_shadow"),
    HARD_OFFSET("hard_offset"),
    FROSTED("frosted"),
    RECESSED("recessed"),
    ;

    companion object {
        fun fromWire(value: String?): ThemeElevationModel =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: AUTO
    }
}

/** Concrete resolved morphological tokens (never AUTO). */
@Immutable
data class ResolvedThemeMorphology(
    val progressStyle: ThemeProgressStyle,
    val dividerStyle: ThemeDividerStyle,
    val chartGeometry: ThemeChartGeometry,
    val elevationModel: ThemeElevationModel,
)

/** 8 procedural offline surface patterns (zero bitmaps, zero external URLs). */
enum class HolmPatternKind(val wireName: String) {
    NONE("none"),
    DOTS("dots"),
    GRID("grid"),
    DIAGONAL("diagonal"),
    PAPER_GRAIN("paper_grain"),
    LINEN_WEAVE("linen_weave"),
    HALFTONE_SOFT("halftone_soft"),
    TERRAZZO_SUBTLE("terrazzo_subtle"),
    ;

    companion object {
        fun fromWire(value: String?): HolmPatternKind =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: NONE
    }
}

/**
 * Curated offline vector sticker catalog (24 zero-bitmap path symbols) matching
 * `crates/holm-ir/src/ir.rs::STICKER_WHITELIST`.
 */
object HolmVectorAssetsV10 {
    val stickerWhitelist: List<String> = listOf(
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
    )

    private val stickerSet: Set<String> = stickerWhitelist.toSet()

    fun isAllowedSticker(id: String?): Boolean = !id.isNullOrBlank() && id in stickerSet

    fun stickerAccentArgb(id: String): Long = when (id) {
        "sticker_washi_mint" -> 0xB89EDAC4L
        "sticker_washi_kraft" -> 0xC8DEC5A1L
        "sticker_seal_wax" -> 0xFFAE3B3BL
        "sticker_star_spark" -> 0xFFE5A93CL
        "sticker_coffee_bean" -> 0xFF6A4834L
        "sticker_leaf_pressed" -> 0xFF5D8A5AL
        "sticker_paperclip" -> 0xFF7B8794L
        "sticker_pushpin_red" -> 0xFFD94A38L
        "sticker_tape_grid" -> 0xB8CBD5E1L
        "sticker_stamp_ok" -> 0xFF2F855AL
        "sticker_moon_crescent" -> 0xFF6D5D9EL
        "sticker_sun_sketch" -> 0xFFEA9C2BL
        "sticker_heart_doodle" -> 0xFFE05776L
        "sticker_bolt_ink" -> 0xFFE07A1FL
        "sticker_book_mini" -> 0xFF4F6D8AL
        "sticker_note_corner" -> 0xFFE8CA7AL
        "sticker_arrow_curl" -> 0xFF55606EL
        "sticker_award_ribbon" -> 0xFFC84B31L
        "sticker_drop_dew" -> 0xFF3E92CCL
        "sticker_flower_daisy" -> 0xFFEDB458L
        "sticker_mountain_peak" -> 0xFF4C6A7FL
        "sticker_wave_line" -> 0xFF2B8AA3L
        "sticker_clock_mini" -> 0xFF6E655FL
        "sticker_cat_paw" -> 0xFFC78E8EL
        else -> 0xB8CBD5E1L
    }

    /** Short symbol glyph fallback for compact inline chips (pure Unicode, zero bitmap). */
    fun stickerSymbol(id: String): String = when (id) {
        "sticker_star_spark" -> "✦"
        "sticker_moon_crescent" -> "☾"
        "sticker_sun_sketch" -> "☼"
        "sticker_heart_doodle" -> "♡"
        "sticker_bolt_ink" -> "⚡"
        "sticker_leaf_pressed" -> "❦"
        "sticker_flower_daisy" -> "✿"
        "sticker_drop_dew" -> "◆"
        "sticker_mountain_peak" -> "▲"
        "sticker_wave_line" -> "≈"
        "sticker_stamp_ok" -> "✓"
        "sticker_arrow_curl" -> "↷"
        "sticker_award_ribbon" -> "★"
        "sticker_clock_mini" -> "◔"
        "sticker_coffee_bean" -> "●"
        else -> "▪"
    }
}

@Immutable
data class HolmThemeSpec(
    val style: ThemeStyle = ThemeStyle.NATIVE,
    val accent: String? = null,
    val surface: SurfaceKnob = SurfaceKnob.AUTO,
    val typography: TypographyKnob = TypographyKnob.AUTO,
    val density: DensityKnob = DensityKnob.COMFORTABLE,
    val banner: BannerStyle = BannerStyle.NONE,
    val colorMode: ColorModePreference = ColorModePreference.SYSTEM,
    val progressStyle: ThemeProgressStyle = ThemeProgressStyle.AUTO,
    val dividerStyle: ThemeDividerStyle = ThemeDividerStyle.AUTO,
    val chartGeometry: ThemeChartGeometry = ThemeChartGeometry.AUTO,
    val elevationModel: ThemeElevationModel = ThemeElevationModel.AUTO,
) {
    fun toJson(): String = JSONObject().apply {
        put("style", style.wireName)
        if (!accent.isNullOrBlank()) put("accent", accent)
        put("surface", surface.wireName)
        put("typography", typography.wireName)
        put("density", density.wireName)
        put("banner", banner.wireName)
        put("color_mode", colorMode.wireName)
        if (progressStyle != ThemeProgressStyle.AUTO) put("progress_style", progressStyle.wireName)
        if (dividerStyle != ThemeDividerStyle.AUTO) put("divider_style", dividerStyle.wireName)
        if (chartGeometry != ThemeChartGeometry.AUTO) put("chart_geometry", chartGeometry.wireName)
        if (elevationModel != ThemeElevationModel.AUTO) put("elevation_model", elevationModel.wireName)
    }.toString()

    companion object {
        fun fromJson(json: String?): HolmThemeSpec {
            if (json.isNullOrBlank()) return HolmThemeSpec()
            return runCatching {
                val obj = JSONObject(json)
                HolmThemeSpec(
                    style = ThemeStyle.fromWire(obj.optString("style")),
                    accent = obj.optString("accent").takeIf { it.isNotBlank() && it != "null" },
                    surface = SurfaceKnob.fromWire(obj.optString("surface")),
                    typography = TypographyKnob.fromWire(obj.optString("typography")),
                    density = DensityKnob.fromWire(obj.optString("density")),
                    banner = BannerStyle.fromWire(obj.optString("banner")),
                    colorMode = ColorModePreference.fromWire(obj.optString("color_mode")),
                    progressStyle = ThemeProgressStyle.fromWire(obj.optString("progress_style")),
                    dividerStyle = ThemeDividerStyle.fromWire(obj.optString("divider_style")),
                    chartGeometry = ThemeChartGeometry.fromWire(obj.optString("chart_geometry")),
                    elevationModel = ThemeElevationModel.fromWire(obj.optString("elevation_model")),
                )
            }.getOrDefault(HolmThemeSpec())
        }
    }
}

/**
 * Raw ARGB hex palette so JVM tests can assert WCAG AA contrast (>= 4.5:1) directly.
 */
data class RawThemePalette(
    val style: ThemeStyle,
    val isDark: Boolean,
    val bgSurface: Long,
    val bgCard: Long,
    val textPrimary: Long,
    val textSecondary: Long,
    val textTertiary: Long = textSecondary,
    val accent: Long,
    val accentFg: Long = if (isDark) 0xFF0A0F14 else 0xFFFFFFFF,
    val border: Long,
    val borderWidthDp: Float,
    val hardShadowOffsetDp: Float,
    val cornerRadiusDp: Float,
    val chartKind: ChartVisualKind,
)

object ContrastUtils {
    fun relativeLuminance(argb: Long): Double {
        val r = channelToLinear(((argb shr 16) and 0xFFL).toInt())
        val g = channelToLinear(((argb shr 8) and 0xFFL).toInt())
        val b = channelToLinear((argb and 0xFFL).toInt())
        return 0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    private fun channelToLinear(channel: Int): Double {
        val s = channel / 255.0
        return if (s <= 0.03928) s / 12.92 else ((s + 0.055) / 1.055).pow(2.4)
    }

    fun contrastRatio(fgArgb: Long, bgArgb: Long): Double {
        val l1 = relativeLuminance(fgArgb)
        val l2 = relativeLuminance(bgArgb)
        val lighter = max(l1, l2)
        val darker = min(l1, l2)
        return (lighter + 0.05) / (darker + 0.05)
    }
}

/**
 * Single source of truth for the 12 creative themes x Light/Dark (24 sets),
 * matching `DesignTokens.swift` and `crates/holm-html/src/assets.rs` hex-for-hex.
 */
object HolmThemeCatalog {
    val curatedAccents: List<String> = listOf(
        "blue",
        "amber",
        "emerald",
        "rose",
        "indigo",
        "teal",
        "purple",
    )

    fun rawPalette(style: ThemeStyle, isDark: Boolean): RawThemePalette = when (style) {
        ThemeStyle.NATIVE -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF111113,
                bgCard = 0xFF1C1C1F,
                textPrimary = 0xFFF5F5F7,
                textSecondary = 0xFFD1D1D6,
                accent = 0xFF409CFF,
                border = 0x17FFFFFF,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 12f,
                chartKind = ChartVisualKind.ROUNDED_SMOOTH,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFF5F5F7,
                bgCard = 0xFFFFFFFF,
                textPrimary = 0xFF1D1D1F,
                textSecondary = 0xFF515154,
                textTertiary = 0xFF59595E,
                accent = 0xFF0066CC,
                accentFg = 0xFFFFFFFF,
                border = 0x141D1D1F,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 12f,
                chartKind = ChartVisualKind.ROUNDED_SMOOTH,
            )
        }

        ThemeStyle.EDITORIAL_PAPER -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF1B1814,
                bgCard = 0xFF24201A,
                textPrimary = 0xFFEFE8DA,
                textSecondary = 0xFFBDB3A2,
                accent = 0xFFE29578,
                border = 0xFF3C352B,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 4f,
                chartKind = ChartVisualKind.SHARP_EDITORIAL,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFF6F1E7,
                bgCard = 0xFFFBF8F1,
                textPrimary = 0xFF231F1A,
                textSecondary = 0xFF5E564B,
                accent = 0xFF8C3B2B,
                border = 0xFFD8CFC0,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 4f,
                chartKind = ChartVisualKind.SHARP_EDITORIAL,
            )
        }

        ThemeStyle.SWISS_BRUTAL -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF141414,
                bgCard = 0xFF1E1E1E,
                textPrimary = 0xFFFFFFFF,
                textSecondary = 0xFFD4D4D4,
                accent = 0xFFFF7A45,
                border = 0xFFF5F5F5,
                borderWidthDp = 2f,
                hardShadowOffsetDp = 3f,
                cornerRadiusDp = 2f,
                chartKind = ChartVisualKind.BRUTAL_STEPPED,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFFFF8E7,
                bgCard = 0xFFFFFFFF,
                textPrimary = 0xFF0F0F0F,
                textSecondary = 0xFF333333,
                accent = 0xFFC83200,
                border = 0xFF0F0F0F,
                borderWidthDp = 2f,
                hardShadowOffsetDp = 3f,
                cornerRadiusDp = 2f,
                chartKind = ChartVisualKind.BRUTAL_STEPPED,
            )
        }

        ThemeStyle.CYBER_TELEMETRY -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF0A0F14,
                bgCard = 0xFF111922,
                textPrimary = 0xFFE6F4F1,
                textSecondary = 0xFF8BA7B3,
                accent = 0xFF00D4AA,
                border = 0x4700E5B4,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 6f,
                chartKind = ChartVisualKind.TELEMETRY_GLOW,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFEBF1F5,
                bgCard = 0xFFF7FAFC,
                textPrimary = 0xFF0F2130,
                textSecondary = 0xFF3D5568,
                accent = 0xFF00796B,
                border = 0xFF9AB3C4,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 6f,
                chartKind = ChartVisualKind.TELEMETRY_GLOW,
            )
        }

        ThemeStyle.BENTO_GLASS -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF10131C,
                bgCard = 0xFF1E222E,
                textPrimary = 0xFFF3F5FA,
                textSecondary = 0xFFB6BECF,
                accent = 0xFF818CF8,
                border = 0x1FFFFFFF,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 20f,
                chartKind = ChartVisualKind.GLASS_CAPSULE,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFEEF2F9,
                bgCard = 0xFFF9FAFD,
                textPrimary = 0xFF181C26,
                textSecondary = 0xFF4A5268,
                accent = 0xFF4338CA,
                border = 0xA6FFFFFF,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 20f,
                chartKind = ChartVisualKind.GLASS_CAPSULE,
            )
        }

        ThemeStyle.EINK_MONO -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF121210,
                bgCard = 0xFF1A1A17,
                textPrimary = 0xFFF5F5F0,
                textSecondary = 0xFFC4C4BE,
                textTertiary = 0xFFB3B3AC,
                accent = 0xFFF5F5F0,
                accentFg = 0xFF121210,
                border = 0xFFF5F5F0,
                borderWidthDp = 1.5f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 2f,
                chartKind = ChartVisualKind.EINK_HATCHED,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFF4F4F0,
                bgCard = 0xFFFFFFFF,
                textPrimary = 0xFF000000,
                textSecondary = 0xFF404040,
                textTertiary = 0xFF4A4A4A,
                accent = 0xFF000000,
                accentFg = 0xFFFFFFFF,
                border = 0xFF000000,
                borderWidthDp = 1.5f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 2f,
                chartKind = ChartVisualKind.EINK_HATCHED,
            )
        }

        ThemeStyle.WASHI_JOURNAL -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF1A1714,
                bgCard = 0xFF24201B,
                textPrimary = 0xFFF2ECE1,
                textSecondary = 0xFFC2B7A6,
                textTertiary = 0xFFADA18F,
                accent = 0xFFE59886,
                accentFg = 0xFF1A1714,
                border = 0xFF3E362C,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 10f,
                chartKind = ChartVisualKind.WASHI_SOFT,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFF8F4EC,
                bgCard = 0xFFFFFCF6,
                textPrimary = 0xFF26211B,
                textSecondary = 0xFF5A5044,
                textTertiary = 0xFF63584B,
                accent = 0xFFA84432,
                accentFg = 0xFFFFFFFF,
                border = 0xFFDDD2C1,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 10f,
                chartKind = ChartVisualKind.WASHI_SOFT,
            )
        }

        ThemeStyle.RETRO_ARCADE -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF0F1612,
                bgCard = 0xFF17221B,
                textPrimary = 0xFFD8F3B8,
                textSecondary = 0xFF9CB88A,
                textTertiary = 0xFF8CA87B,
                accent = 0xFF8BD95A,
                accentFg = 0xFF0F1612,
                border = 0xA65F9E4A,
                borderWidthDp = 2f,
                hardShadowOffsetDp = 2f,
                cornerRadiusDp = 2f,
                chartKind = ChartVisualKind.ARCADE_PIXEL,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFE9F0DF,
                bgCard = 0xFFF6FAEF,
                textPrimary = 0xFF182618,
                textSecondary = 0xFF3A4D35,
                textTertiary = 0xFF43573D,
                accent = 0xFF235A2C,
                accentFg = 0xFFFFFFFF,
                border = 0xFF2B4628,
                borderWidthDp = 2f,
                hardShadowOffsetDp = 2f,
                cornerRadiusDp = 2f,
                chartKind = ChartVisualKind.ARCADE_PIXEL,
            )
        }

        ThemeStyle.FILM_STUDIO -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF120F0F,
                bgCard = 0xFF1C1717,
                textPrimary = 0xFFF2E9E4,
                textSecondary = 0xFFC2B2AC,
                textTertiary = 0xFFB09F99,
                accent = 0xFFF07167,
                accentFg = 0xFF120F0F,
                border = 0xFF3B3131,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 4f,
                chartKind = ChartVisualKind.FILM_FRAME,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFEFECE8,
                bgCard = 0xFFFAF8F5,
                textPrimary = 0xFF1E1A18,
                textSecondary = 0xFF544944,
                textTertiary = 0xFF5D524C,
                accent = 0xFF9E2A2B,
                accentFg = 0xFFFFFFFF,
                border = 0xFFC9BFB6,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 4f,
                chartKind = ChartVisualKind.FILM_FRAME,
            )
        }

        ThemeStyle.BOTANICAL_ZEN -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF111713,
                bgCard = 0xFF19221C,
                textPrimary = 0xFFE8EFE9,
                textSecondary = 0xFFAEBEB1,
                textTertiary = 0xFF9BAC9E,
                accent = 0xFF81C798,
                accentFg = 0xFF111713,
                border = 0xFF2F4034,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 12f,
                chartKind = ChartVisualKind.ZEN_ORGANIC,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFEFF3EE,
                bgCard = 0xFFF8FAF7,
                textPrimary = 0xFF1E2A22,
                textSecondary = 0xFF47584B,
                textTertiary = 0xFF4F6154,
                accent = 0xFF2E6044,
                accentFg = 0xFFFFFFFF,
                border = 0xFFCBD6C9,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 12f,
                chartKind = ChartVisualKind.ZEN_ORGANIC,
            )
        }

        ThemeStyle.BLUEPRINT_ARCH -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF0B1B2E,
                bgCard = 0xFF122742,
                textPrimary = 0xFFE8F2FC,
                textSecondary = 0xFFA9C6E2,
                textTertiary = 0xFF97B6D5,
                accent = 0xFF7CC4FA,
                accentFg = 0xFF0B1B2E,
                border = 0xE63B6C9E,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 3f,
                chartKind = ChartVisualKind.BLUEPRINT_DRAFT,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFE9F0F8,
                bgCard = 0xFFF6F9FD,
                textPrimary = 0xFF0E2744,
                textSecondary = 0xFF314D6D,
                textTertiary = 0xFF3B5878,
                accent = 0xFF0F52BA,
                accentFg = 0xFFFFFFFF,
                border = 0xFF8EB1D6,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 3f,
                chartKind = ChartVisualKind.BLUEPRINT_DRAFT,
            )
        }

        ThemeStyle.WARM_CLAY -> if (isDark) {
            RawThemePalette(
                style = style,
                isDark = true,
                bgSurface = 0xFF1B1411,
                bgCard = 0xFF261D19,
                textPrimary = 0xFFF5EAE3,
                textSecondary = 0xFFCCB5A8,
                textTertiary = 0xFFBA9F92,
                accent = 0xFFE79D7F,
                accentFg = 0xFF1B1411,
                border = 0xFF45362E,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 18f,
                chartKind = ChartVisualKind.CLAY_CAPSULE,
            )
        } else {
            RawThemePalette(
                style = style,
                isDark = false,
                bgSurface = 0xFFF5ECE6,
                bgCard = 0xFFFCF7F3,
                textPrimary = 0xFF2B1F19,
                textSecondary = 0xFF604B40,
                textTertiary = 0xFF695347,
                accent = 0xFF9E4B2F,
                accentFg = 0xFFFFFFFF,
                border = 0xFFDECBC0,
                borderWidthDp = 1f,
                hardShadowOffsetDp = 0f,
                cornerRadiusDp = 18f,
                chartKind = ChartVisualKind.CLAY_CAPSULE,
            )
        }
    }

    fun accentOverrideArgb(name: String?, isDark: Boolean, style: ThemeStyle): Long? {
        if (name.isNullOrBlank()) return null
        if (style == ThemeStyle.EINK_MONO) return null // E-Ink strictly zero-color
        return when (name.lowercase()) {
            "blue", "sky" -> if (isDark) 0xFF409CFF else 0xFF0071E3
            "amber", "orange" -> if (isDark) 0xFFFFB340 else 0xFFB45309
            "emerald", "green", "mint" -> if (isDark) 0xFF34D399 else 0xFF047857
            "rose", "red", "pink" -> if (isDark) 0xFFFB7185 else 0xFFBE123C
            "indigo" -> if (isDark) 0xFF818CF8 else 0xFF4338CA
            "teal", "cyan" -> if (isDark) 0xFF2DD4BF else 0xFF0F766E
            "purple" -> if (isDark) 0xFFC084FC else 0xFF7E22CE
            else -> null
        }
    }

    fun defaultMorphology(style: ThemeStyle): ResolvedThemeMorphology = when (style) {
        ThemeStyle.NATIVE -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.BAR_ROUNDED,
            dividerStyle = ThemeDividerStyle.HAIRLINE,
            chartGeometry = ThemeChartGeometry.SMOOTH,
            elevationModel = ThemeElevationModel.SOFT_SHADOW,
        )
        ThemeStyle.EDITORIAL_PAPER -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.INK_BRUSH,
            dividerStyle = ThemeDividerStyle.DOUBLE_RULE,
            chartGeometry = ThemeChartGeometry.SMOOTH,
            elevationModel = ThemeElevationModel.FLAT,
        )
        ThemeStyle.SWISS_BRUTAL -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.BAR_SHARP,
            dividerStyle = ThemeDividerStyle.DOUBLE_RULE,
            chartGeometry = ThemeChartGeometry.STEPPED,
            elevationModel = ThemeElevationModel.HARD_OFFSET,
        )
        ThemeStyle.CYBER_TELEMETRY -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.TICKS,
            dividerStyle = ThemeDividerStyle.DASHED,
            chartGeometry = ThemeChartGeometry.CRISP,
            elevationModel = ThemeElevationModel.RECESSED,
        )
        ThemeStyle.BENTO_GLASS -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.BAR_ROUNDED,
            dividerStyle = ThemeDividerStyle.HAIRLINE,
            chartGeometry = ThemeChartGeometry.CAPSULE,
            elevationModel = ThemeElevationModel.FROSTED,
        )
        ThemeStyle.EINK_MONO -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.SEGMENTED,
            dividerStyle = ThemeDividerStyle.DOTTED,
            chartGeometry = ThemeChartGeometry.HATCHED,
            elevationModel = ThemeElevationModel.FLAT,
        )
        ThemeStyle.WASHI_JOURNAL -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.INK_BRUSH,
            dividerStyle = ThemeDividerStyle.DASHED,
            chartGeometry = ThemeChartGeometry.SMOOTH,
            elevationModel = ThemeElevationModel.FLAT,
        )
        ThemeStyle.RETRO_ARCADE -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.SEGMENTED,
            dividerStyle = ThemeDividerStyle.DASHED,
            chartGeometry = ThemeChartGeometry.STEPPED,
            elevationModel = ThemeElevationModel.HARD_OFFSET,
        )
        ThemeStyle.FILM_STUDIO -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.TICKS,
            dividerStyle = ThemeDividerStyle.HAIRLINE,
            chartGeometry = ThemeChartGeometry.CRISP,
            elevationModel = ThemeElevationModel.RECESSED,
        )
        ThemeStyle.BOTANICAL_ZEN -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.BAR_ROUNDED,
            dividerStyle = ThemeDividerStyle.SPACER,
            chartGeometry = ThemeChartGeometry.SMOOTH,
            elevationModel = ThemeElevationModel.SOFT_SHADOW,
        )
        ThemeStyle.BLUEPRINT_ARCH -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.TICKS,
            dividerStyle = ThemeDividerStyle.DOTTED,
            chartGeometry = ThemeChartGeometry.CRISP,
            elevationModel = ThemeElevationModel.FLAT,
        )
        ThemeStyle.WARM_CLAY -> ResolvedThemeMorphology(
            progressStyle = ThemeProgressStyle.BAR_ROUNDED,
            dividerStyle = ThemeDividerStyle.SPACER,
            chartGeometry = ThemeChartGeometry.CAPSULE,
            elevationModel = ThemeElevationModel.SOFT_SHADOW,
        )
    }

    fun allPalettes(): List<RawThemePalette> =
        ThemeStyle.entries.flatMap { style ->
            listOf(rawPalette(style, isDark = false), rawPalette(style, isDark = true))
        }
}

@Immutable
data class HolmThemeTokens(
    val spec: HolmThemeSpec,
    val isDark: Boolean,
    val bgSurface: Color,
    val bgCard: Color,
    val textPrimary: Color,
    val textSecondary: Color,
    val textTertiary: Color = textSecondary,
    val accent: Color,
    val accentFg: Color = if (isDark) Color(0xFF0A0F14) else Color.White,
    val border: Color,
    val borderWidth: Dp,
    val hardShadowOffset: Dp,
    val cornerRadius: Dp,
    val positive: Color,
    val warning: Color,
    val danger: Color,
    val chartKind: ChartVisualKind,
    val cardPadding: Dp,
    val sectionSpacing: Dp,
    val fontFamily: FontFamily,
    val titleFontFamily: FontFamily,
    val bannerStyle: BannerStyle,
    val morphology: ResolvedThemeMorphology = HolmThemeCatalog.defaultMorphology(spec.style),
) {
    val progressStyle: ThemeProgressStyle get() = morphology.progressStyle
    val dividerStyle: ThemeDividerStyle get() = morphology.dividerStyle
    val chartGeometry: ThemeChartGeometry get() = morphology.chartGeometry
    val elevationModel: ThemeElevationModel get() = morphology.elevationModel

    val heatmapCellRadius: Dp
        get() = when (spec.style) {
            ThemeStyle.RETRO_ARCADE, ThemeStyle.BLUEPRINT_ARCH, ThemeStyle.SWISS_BRUTAL, ThemeStyle.EINK_MONO -> 0.dp
            ThemeStyle.FILM_STUDIO -> 1.dp
            ThemeStyle.EDITORIAL_PAPER -> 2.dp
            ThemeStyle.WASHI_JOURNAL, ThemeStyle.NATIVE -> 3.dp
            ThemeStyle.BOTANICAL_ZEN, ThemeStyle.CYBER_TELEMETRY -> 4.dp
            ThemeStyle.WARM_CLAY, ThemeStyle.BENTO_GLASS -> 6.dp
        }

    fun heatmapLevelColor(level: Int): Color {
        val clamped = level.coerceIn(0, 4)
        if (spec.style == ThemeStyle.EINK_MONO) {
            return if (isDark) {
                listOf(
                    Color(0xFF1F1F1B),
                    Color(0xFF44443E),
                    Color(0xFF767670),
                    Color(0xFFB3B3AC),
                    Color(0xFFF5F5F0),
                )[clamped]
            } else {
                listOf(
                    Color(0xFFEFEFE9),
                    Color(0xFFC8C8C2),
                    Color(0xFF8E8E88),
                    Color(0xFF4A4A46),
                    Color(0xFF000000),
                )[clamped]
            }
        }
        return when (clamped) {
            0 -> if (isDark) Color(0xFF2A2A2E) else Color(0xFFE6E6EA)
            1 -> accent.copy(alpha = if (isDark) 0.28f else 0.22f)
            2 -> accent.copy(alpha = if (isDark) 0.50f else 0.44f)
            3 -> accent.copy(alpha = if (isDark) 0.75f else 0.70f)
            else -> accent
        }
    }

    fun toneColor(tone: String?): Color = when (tone?.lowercase()) {
        "accent" -> accent
        "positive" -> positive
        "warning" -> warning
        "danger", "critical" -> danger
        else -> textPrimary
    }

    fun toMaterialColorScheme(): ColorScheme = if (isDark) {
        darkColorScheme(
            primary = accent,
            onPrimary = if (spec.style == ThemeStyle.EINK_MONO) Color(0xFF121210) else Color(0xFF0A0F14),
            background = bgSurface,
            onBackground = textPrimary,
            surface = bgSurface,
            onSurface = textPrimary,
            surfaceVariant = bgCard,
            onSurfaceVariant = textSecondary,
            outline = border,
            error = danger,
        )
    } else {
        lightColorScheme(
            primary = accent,
            onPrimary = Color.White,
            background = bgSurface,
            onBackground = textPrimary,
            surface = bgSurface,
            onSurface = textPrimary,
            surfaceVariant = bgCard,
            onSurfaceVariant = textSecondary,
            outline = border,
            error = danger,
        )
    }

    fun toMaterialTypography(): Typography {
        val body = fontFamily
        val title = titleFontFamily
        return Typography(
            headlineMedium = TextStyle(fontFamily = title, fontWeight = FontWeight.SemiBold, fontSize = 24.sp, lineHeight = 30.sp),
            titleLarge = TextStyle(fontFamily = title, fontWeight = FontWeight.SemiBold, fontSize = 20.sp, lineHeight = 26.sp),
            titleMedium = TextStyle(fontFamily = title, fontWeight = FontWeight.SemiBold, fontSize = 16.sp, lineHeight = 22.sp),
            bodyLarge = TextStyle(fontFamily = body, fontWeight = FontWeight.Normal, fontSize = 15.sp, lineHeight = 21.sp),
            bodyMedium = TextStyle(fontFamily = body, fontWeight = FontWeight.Normal, fontSize = 14.sp, lineHeight = 19.sp),
            labelLarge = TextStyle(fontFamily = body, fontWeight = FontWeight.Medium, fontSize = 14.sp, lineHeight = 18.sp),
            labelSmall = TextStyle(fontFamily = body, fontWeight = FontWeight.Medium, fontSize = 11.sp, lineHeight = 14.sp),
        )
    }

    companion object {
        fun resolve(spec: HolmThemeSpec, systemIsDark: Boolean): HolmThemeTokens {
            val isDark = when (spec.colorMode) {
                ColorModePreference.SYSTEM -> systemIsDark
                ColorModePreference.LIGHT -> false
                ColorModePreference.DARK -> true
            }
            val raw = HolmThemeCatalog.rawPalette(spec.style, isDark)
            val resolvedAccentArgb = HolmThemeCatalog.accentOverrideArgb(spec.accent, isDark, spec.style) ?: raw.accent

            val resolvedBgCard = when (spec.surface) {
                SurfaceKnob.FLAT -> Color(raw.bgSurface)
                SurfaceKnob.GLASS -> Color(raw.bgCard).copy(alpha = if (isDark) 0.72f else 0.80f)
                else -> Color(raw.bgCard)
            }
            val resolvedBorderWidth = when (spec.surface) {
                SurfaceKnob.FLAT -> 0.5.dp
                else -> raw.borderWidthDp.dp
            }
            val resolvedShadow = when (spec.surface) {
                SurfaceKnob.FLAT -> 0.dp
                else -> raw.hardShadowOffsetDp.dp
            }

            val defaultBodyFont = when (spec.style) {
                ThemeStyle.CYBER_TELEMETRY, ThemeStyle.RETRO_ARCADE -> FontFamily.Monospace
                else -> FontFamily.SansSerif
            }
            val defaultTitleFont = when (spec.style) {
                ThemeStyle.EDITORIAL_PAPER, ThemeStyle.WASHI_JOURNAL, ThemeStyle.FILM_STUDIO, ThemeStyle.BOTANICAL_ZEN -> FontFamily.Serif
                ThemeStyle.CYBER_TELEMETRY, ThemeStyle.RETRO_ARCADE, ThemeStyle.BLUEPRINT_ARCH -> FontFamily.Monospace
                else -> FontFamily.SansSerif
            }
            val bodyFont = when (spec.typography) {
                TypographyKnob.SANS, TypographyKnob.ROUNDED -> FontFamily.SansSerif
                TypographyKnob.SERIF -> FontFamily.Serif
                TypographyKnob.MONO -> FontFamily.Monospace
                TypographyKnob.AUTO -> defaultBodyFont
            }
            val titleFont = when (spec.typography) {
                TypographyKnob.SANS, TypographyKnob.ROUNDED -> FontFamily.SansSerif
                TypographyKnob.SERIF -> FontFamily.Serif
                TypographyKnob.MONO -> FontFamily.Monospace
                TypographyKnob.AUTO -> defaultTitleFont
            }

            val isCompact = spec.density == DensityKnob.COMPACT
            val isMono = spec.style == ThemeStyle.EINK_MONO
            val defaultMorph = HolmThemeCatalog.defaultMorphology(spec.style)
            val resolvedMorph = ResolvedThemeMorphology(
                progressStyle = if (spec.progressStyle == ThemeProgressStyle.AUTO) defaultMorph.progressStyle else spec.progressStyle,
                dividerStyle = if (spec.dividerStyle == ThemeDividerStyle.AUTO) defaultMorph.dividerStyle else spec.dividerStyle,
                chartGeometry = if (spec.chartGeometry == ThemeChartGeometry.AUTO) defaultMorph.chartGeometry else spec.chartGeometry,
                elevationModel = if (spec.elevationModel == ThemeElevationModel.AUTO) defaultMorph.elevationModel else spec.elevationModel,
            )

            return HolmThemeTokens(
                spec = spec,
                isDark = isDark,
                bgSurface = Color(raw.bgSurface),
                bgCard = resolvedBgCard,
                textPrimary = Color(raw.textPrimary),
                textSecondary = Color(raw.textSecondary),
                textTertiary = Color(raw.textTertiary),
                accent = Color(resolvedAccentArgb),
                accentFg = Color(raw.accentFg),
                border = Color(raw.border),
                borderWidth = resolvedBorderWidth,
                hardShadowOffset = resolvedShadow,
                cornerRadius = raw.cornerRadiusDp.dp,
                positive = if (isMono) Color(raw.textPrimary) else if (isDark) Color(0xFF34D399) else Color(0xFF047857),
                warning = if (isMono) Color(raw.textPrimary) else if (isDark) Color(0xFFFBBF24) else Color(0xFFB45309),
                danger = if (isMono) Color(raw.textPrimary) else if (isDark) Color(0xFFF87171) else Color(0xFFB91C1C),
                chartKind = raw.chartKind,
                cardPadding = if (isCompact) 10.dp else 14.dp,
                sectionSpacing = if (isCompact) 10.dp else 16.dp,
                fontFamily = bodyFont,
                titleFontFamily = titleFont,
                bannerStyle = spec.banner,
                morphology = resolvedMorph,
            )
        }
    }
}

val LocalHolmTheme = staticCompositionLocalOf {
    HolmThemeTokens.resolve(HolmThemeSpec(), systemIsDark = false)
}

/**
 * Pure Canvas renderer for the 8 offline procedural textures (zero bitmaps, zero URLs).
 */
@Composable
fun HolmPatternOverlay(
    pattern: HolmPatternKind,
    tint: Color,
    modifier: Modifier = Modifier,
) {
    if (pattern == HolmPatternKind.NONE) return
    Canvas(modifier = modifier) {
        drawHolmPattern(pattern = pattern, tint = tint)
    }
}

fun DrawScope.drawHolmPattern(pattern: HolmPatternKind, tint: Color) {
    when (pattern) {
        HolmPatternKind.NONE -> Unit
        HolmPatternKind.DOTS -> {
            val step = 12.dp.toPx()
            val radius = 1.dp.toPx()
            var y = step * 0.5f
            while (y < size.height) {
                var x = step * 0.5f
                while (x < size.width) {
                    drawCircle(tint.copy(alpha = 0.14f), radius = radius, center = Offset(x, y))
                    x += step
                }
                y += step
            }
        }
        HolmPatternKind.GRID -> {
            val step = 16.dp.toPx()
            val stroke = 0.6.dp.toPx()
            var x = step
            while (x < size.width) {
                drawLine(tint.copy(alpha = 0.10f), Offset(x, 0f), Offset(x, size.height), stroke)
                x += step
            }
            var y = step
            while (y < size.height) {
                drawLine(tint.copy(alpha = 0.10f), Offset(0f, y), Offset(size.width, y), stroke)
                y += step
            }
        }
        HolmPatternKind.DIAGONAL -> {
            val step = 12.dp.toPx()
            val stroke = 0.8.dp.toPx()
            var offset = -size.height
            while (offset < size.width + size.height) {
                drawLine(
                    color = tint.copy(alpha = 0.08f),
                    start = Offset(offset, 0f),
                    end = Offset(offset - size.height, size.height),
                    strokeWidth = stroke,
                )
                offset += step
            }
        }
        HolmPatternKind.PAPER_GRAIN -> {
            val step = 9.dp.toPx()
            val r = 0.7.dp.toPx()
            var row = 0
            var y = 0f
            while (y < size.height) {
                var col = 0
                var x = 0f
                while (x < size.width) {
                    val hash = ((row * 73856093) xor (col * 19349663)) and 0xFF
                    if (hash % 3 == 0) {
                        val alpha = 0.03f + (hash / 255f) * 0.05f
                        drawCircle(tint.copy(alpha = alpha), r, Offset(x + (hash % 5) * 0.6.dp.toPx(), y))
                    }
                    x += step
                    col += 1
                }
                y += step
                row += 1
            }
        }
        HolmPatternKind.LINEN_WEAVE -> {
            val step = 8.dp.toPx()
            val stroke = 0.6.dp.toPx()
            var x = 0f
            while (x < size.width) {
                drawLine(tint.copy(alpha = 0.06f), Offset(x, 0f), Offset(x, size.height), stroke)
                x += step
            }
            var y = 0f
            while (y < size.height) {
                drawLine(tint.copy(alpha = 0.05f), Offset(0f, y), Offset(size.width, y), stroke)
                y += step
            }
        }
        HolmPatternKind.HALFTONE_SOFT -> {
            val step = 10.dp.toPx()
            val baseR = 1.6.dp.toPx()
            var row = 0
            var y = step * 0.5f
            while (y < size.height) {
                val shift = if (row % 2 == 0) 0f else step * 0.5f
                val t = (y / size.height.coerceAtLeast(1f)).coerceIn(0f, 1f)
                val r = baseR * (1f - t * 0.65f)
                var x = step * 0.5f + shift
                while (x < size.width) {
                    drawCircle(tint.copy(alpha = 0.12f * (1f - t * 0.5f)), r, Offset(x, y))
                    x += step
                }
                y += step
                row += 1
            }
        }
        HolmPatternKind.TERRAZZO_SUBTLE -> {
            val chip = 4.dp.toPx()
            val step = 28.dp.toPx()
            var row = 0
            var y = 10.dp.toPx()
            while (y < size.height) {
                var col = 0
                var x = 10.dp.toPx()
                while (x < size.width) {
                    val h = ((row.toLong() * 83492791L) xor (col.toLong() * 2971215073L)).toInt()
                    val dx = ((h and 0x7) - 3) * 1.4.dp.toPx()
                    val dy = (((h shr 3) and 0x7) - 3) * 1.4.dp.toPx()
                    val ang = ((h shr 6) and 0xF) * 22f
                    rotate(degrees = ang, pivot = Offset(x + dx, y + dy)) {
                        drawRoundRect(
                            color = tint.copy(alpha = 0.09f),
                            topLeft = Offset(x + dx - chip * 0.5f, y + dy - chip * 0.3f),
                            size = Size(chip, chip * 0.6f),
                            cornerRadius = CornerRadius(1.dp.toPx(), 1.dp.toPx()),
                        )
                    }
                    x += step
                    col += 1
                }
                y += step
                row += 1
            }
        }
    }
}

/**
 * Pure vector path renderer for the 24 curated stickers (`STICKER_WHITELIST`).
 */
@Composable
fun HolmVectorSticker(
    stickerId: String,
    modifier: Modifier = Modifier,
) {
    if (!HolmVectorAssetsV10.isAllowedSticker(stickerId)) return
    val baseColor = Color(HolmVectorAssetsV10.stickerAccentArgb(stickerId))
    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val strokeW = 1.6.dp.toPx()
        when (stickerId) {
            "sticker_washi_mint", "sticker_washi_kraft", "sticker_tape_grid" -> {
                drawRoundRect(
                    color = baseColor,
                    topLeft = Offset.Zero,
                    size = size,
                    cornerRadius = CornerRadius(2.dp.toPx(), 2.dp.toPx()),
                )
                if (stickerId == "sticker_tape_grid") {
                    val step = 6.dp.toPx()
                    var x = step
                    while (x < w) {
                        drawLine(Color.White.copy(alpha = 0.45f), Offset(x, 0f), Offset(x, h), 0.7.dp.toPx())
                        x += step
                    }
                }
            }
            "sticker_seal_wax" -> {
                drawCircle(baseColor, radius = kotlin.math.min(w, h) * 0.46f, center = Offset(w * 0.5f, h * 0.5f))
                drawCircle(
                    color = Color.White.copy(alpha = 0.38f),
                    radius = kotlin.math.min(w, h) * 0.30f,
                    center = Offset(w * 0.5f, h * 0.5f),
                    style = Stroke(width = strokeW * 0.7f),
                )
            }
            "sticker_star_spark" -> {
                val cx = w * 0.5f
                val cy = h * 0.5f
                val r = kotlin.math.min(w, h) * 0.44f
                val path = Path().apply {
                    moveTo(cx, cy - r)
                    quadraticTo(cx, cy, cx + r, cy)
                    quadraticTo(cx, cy, cx, cy + r)
                    quadraticTo(cx, cy, cx - r, cy)
                    quadraticTo(cx, cy, cx, cy - r)
                    close()
                }
                drawPath(path, color = baseColor)
            }
            "sticker_pushpin_red" -> {
                val cx = w * 0.5f
                drawCircle(baseColor, radius = kotlin.math.min(w, h) * 0.32f, center = Offset(cx, h * 0.36f))
                drawCircle(Color.White.copy(alpha = 0.45f), radius = kotlin.math.min(w, h) * 0.10f, center = Offset(cx - w * 0.08f, h * 0.28f))
                drawLine(Color(0xFF475569), Offset(cx, h * 0.62f), Offset(cx, h * 0.90f), strokeW)
            }
            "sticker_heart_doodle" -> {
                val path = Path().apply {
                    moveTo(w * 0.5f, h * 0.80f)
                    cubicTo(w * 0.10f, h * 0.55f, w * 0.10f, h * 0.20f, w * 0.5f, h * 0.34f)
                    cubicTo(w * 0.90f, h * 0.20f, w * 0.90f, h * 0.55f, w * 0.5f, h * 0.80f)
                    close()
                }
                drawPath(path, color = baseColor, style = Stroke(width = strokeW, cap = StrokeCap.Round, join = StrokeJoin.Round))
            }
            "sticker_moon_crescent" -> {
                drawCircle(baseColor, radius = kotlin.math.min(w, h) * 0.38f, center = Offset(w * 0.48f, h * 0.5f))
                drawCircle(Color.White.copy(alpha = 0.9f), radius = kotlin.math.min(w, h) * 0.30f, center = Offset(w * 0.62f, h * 0.42f))
            }
            "sticker_leaf_pressed" -> {
                val path = Path().apply {
                    moveTo(w * 0.2f, h * 0.82f)
                    quadraticTo(w * 0.22f, h * 0.18f, w * 0.82f, h * 0.18f)
                    quadraticTo(w * 0.78f, h * 0.78f, w * 0.2f, h * 0.82f)
                    close()
                }
                drawPath(path, color = baseColor.copy(alpha = 0.85f))
                drawLine(Color.White.copy(alpha = 0.55f), Offset(w * 0.25f, h * 0.78f), Offset(w * 0.76f, h * 0.24f), strokeW * 0.65f)
            }
            else -> {
                // Clean soft stamp dot badge for remaining curated vector stickers.
                val brush = Brush.linearGradient(listOf(baseColor, baseColor.copy(alpha = 0.72f)))
                drawRoundRect(
                    brush = brush,
                    topLeft = Offset(w * 0.12f, h * 0.12f),
                    size = Size(w * 0.76f, h * 0.76f),
                    cornerRadius = CornerRadius(kotlin.math.min(w, h) * 0.22f),
                )
                drawRoundRect(
                    color = Color.White.copy(alpha = 0.45f),
                    topLeft = Offset(w * 0.22f, h * 0.22f),
                    size = Size(w * 0.56f, h * 0.56f),
                    cornerRadius = CornerRadius(kotlin.math.min(w, h) * 0.14f),
                    style = Stroke(width = strokeW * 0.6f),
                )
            }
        }
    }
}
