package app.holm.theme

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HolmThemeTokensTest {
    @Test
    fun allTwentyFourThemeVariantsPassWcagAaContrast() {
        val palettes = HolmThemeCatalog.allPalettes()
        assertEquals("Expected 12 themes x 2 modes = 24 palettes", 24, palettes.size)

        for (palette in palettes) {
            val primaryOnCard = ContrastUtils.contrastRatio(palette.textPrimary, palette.bgCard)
            val secondaryOnCard = ContrastUtils.contrastRatio(palette.textSecondary, palette.bgCard)
            val tertiaryOnCard = ContrastUtils.contrastRatio(palette.textTertiary, palette.bgCard)
            val accentOnCard = ContrastUtils.contrastRatio(palette.accent, palette.bgCard)
            val primaryOnSurface = ContrastUtils.contrastRatio(palette.textPrimary, palette.bgSurface)
            val accentFgOnAccent = ContrastUtils.contrastRatio(palette.accentFg, palette.accent)
            val label = "${palette.style.wireName}/${if (palette.isDark) "dark" else "light"}"

            assertTrue("$label primary/card contrast $primaryOnCard < 4.5", primaryOnCard >= 4.5)
            assertTrue("$label secondary/card contrast $secondaryOnCard < 4.5", secondaryOnCard >= 4.5)
            assertTrue("$label tertiary/card contrast $tertiaryOnCard < 4.5", tertiaryOnCard >= 4.5)
            assertTrue("$label accent/card contrast $accentOnCard < 4.5", accentOnCard >= 4.5)
            assertTrue("$label primary/surface contrast $primaryOnSurface < 4.5", primaryOnSurface >= 4.5)
            assertTrue("$label accentFg/accent contrast $accentFgOnAccent < 4.5", accentFgOnAccent >= 4.5)
        }
    }

    @Test
    fun allTwelveThemeWireNamesRoundTrip() {
        for (style in ThemeStyle.entries) {
            assertEquals(style, ThemeStyle.fromWire(style.wireName))
        }
    }

    @Test
    fun themeSpecJsonRoundTripsAllKnobs() {
        val original = HolmThemeSpec(
            style = ThemeStyle.CYBER_TELEMETRY,
            accent = "teal",
            surface = SurfaceKnob.GLASS,
            typography = TypographyKnob.MONO,
            density = DensityKnob.COMPACT,
            banner = BannerStyle.GRID,
            colorMode = ColorModePreference.DARK,
        )
        val decoded = HolmThemeSpec.fromJson(original.toJson())
        assertEquals(original, decoded)
    }

    @Test
    fun einkMonoIgnoresAccentColorOverrides() {
        assertNull(HolmThemeCatalog.accentOverrideArgb("rose", isDark = false, style = ThemeStyle.EINK_MONO))
        assertNull(HolmThemeCatalog.accentOverrideArgb("blue", isDark = true, style = ThemeStyle.EINK_MONO))
    }

    @Test
    fun unknownThemeWireValuesFallBackSafely() {
        assertEquals(ThemeStyle.NATIVE, ThemeStyle.fromWire("unknown_style"))
        assertEquals(SurfaceKnob.AUTO, SurfaceKnob.fromWire("neon"))
        assertEquals(TypographyKnob.AUTO, TypographyKnob.fromWire("comic"))
        assertEquals(DensityKnob.COMFORTABLE, DensityKnob.fromWire("huge"))
        assertEquals(BannerStyle.NONE, BannerStyle.fromWire("stars"))
    }
}
