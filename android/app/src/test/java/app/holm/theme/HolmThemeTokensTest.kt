package app.holm.theme

import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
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
    fun allTwelveLightPalettesAreTrueLightPaperWithZeroDarkFlash() {
        val lightPalettes = HolmThemeCatalog.allPalettes().filter { !it.isDark }
        assertEquals("Expected 12 light palettes", 12, lightPalettes.size)
        for (palette in lightPalettes) {
            val surfaceLum = ContrastUtils.relativeLuminance(palette.bgSurface)
            val cardLum = ContrastUtils.relativeLuminance(palette.bgCard)
            assertTrue(
                "${palette.style.wireName} light bgSurface luminance $surfaceLum must exceed 0.78",
                surfaceLum > 0.78,
            )
            assertTrue(
                "${palette.style.wireName} light bgCard luminance $cardLum must exceed 0.78",
                cardLum > 0.78,
            )
        }
    }

    @Test
    fun unknownThemeWireValuesFallBackSafely() {
        assertEquals(ThemeStyle.NATIVE, ThemeStyle.fromWire("unknown_style"))
        assertEquals(SurfaceKnob.AUTO, SurfaceKnob.fromWire("neon"))
        assertEquals(TypographyKnob.AUTO, TypographyKnob.fromWire("comic"))
        assertEquals(DensityKnob.COMFORTABLE, DensityKnob.fromWire("huge"))
        assertEquals(BannerStyle.NONE, BannerStyle.fromWire("stars"))
    }

    @Test
    fun customDesignJsonParsesSnakeCaseAndAliasAndRoundTrips() {
        val json = """
            {
              "style": "washi_journal",
              "custom_design": {
                "custom_theme_name": "雨夜书房",
                "appearance": "dark",
                "canvas_bg": "#10141C",
                "card_bg": "#1B2230",
                "ink_primary": "#F2F4F8",
                "ink_secondary": "#B8C0CE",
                "accent": "#7AA2F7",
                "accent_fg": "#0A0F14",
                "accent_secondary": "#9ECE6A",
                "border_color": "#2E3A4E",
                "card_radius": 18,
                "border_width": 2,
                "shadow_style": "none",
                "surface_pattern": "dots"
              }
            }
        """.trimIndent()
        val decoded = HolmThemeSpec.fromJson(json)
        val design = decoded.customDesign
        assertNotNull(design)
        assertEquals(ThemeStyle.WASHI_JOURNAL, decoded.style)
        assertEquals("雨夜书房", design!!.customThemeName)
        assertEquals(ThemeAppearance.DARK, design.appearance)
        assertEquals("#10141C", design.canvasBg)
        assertEquals("#1B2230", design.cardBg)
        assertEquals("#F2F4F8", design.inkPrimary)
        assertEquals("#7AA2F7", design.accent)
        assertEquals(18, design.cardRadius)
        assertEquals(2, design.borderWidth)
        assertEquals("none", design.shadowStyle)
        assertEquals("dots", design.surfacePattern)

        val roundTripped = HolmThemeSpec.fromJson(decoded.toJson())
        assertEquals(decoded, roundTripped)

        // Legacy/alias key `custom` is accepted as a fallback.
        val alias = HolmThemeSpec.fromJson("""{"style":"native","custom":{"accent":"#336699","card_radius":12}}""")
        assertEquals("#336699", alias.customDesign?.accent)
        assertEquals(12, alias.customDesign?.cardRadius)
    }

    @Test
    fun customDesignLayersOverPackPaletteAndPresetRevertClearsIt() {
        val pack = HolmThemePackPalette(
            light = HolmThemePackModePalette(
                bgSurface = "#FFFDF5",
                bgCard = "#FFF7E0",
                textPrimary = "#1A1A1A",
                textSecondary = "#444444",
                accent = "#AA3300",
                accentFg = "#FFFFFF",
            ),
            dark = HolmThemePackModePalette(
                bgSurface = "#141210",
                bgCard = "#1F1B17",
                textPrimary = "#F5F0E8",
                textSecondary = "#C8BEB0",
                accent = "#FFAA55",
                accentFg = "#1A1208",
            ),
        )
        val custom = HolmCustomThemeDesign(
            customThemeName = "晨雾",
            appearance = ThemeAppearance.LIGHT,
            canvasBg = "#F4F8F5",
            cardBg = "#FFFFFF",
            inkPrimary = "#122018",
            inkSecondary = "#445A4C",
            accent = "#1E7A4C",
            borderColor = "#B9D2C4",
            cardRadius = 20,
            borderWidth = 3,
            shadowStyle = "none",
            surfacePattern = "grid",
        )
        val spec = HolmThemeSpec(
            style = ThemeStyle.BOTANICAL_ZEN,
            packPalette = pack,
            customDesign = custom,
        )
        val tokens = HolmThemeTokens.resolve(spec, systemIsDark = true)
        // Explicit custom appearance LIGHT wins over system dark.
        assertTrue(!tokens.isDark)
        assertEquals(0xFFF4F8F5.toLong() and 0xFFFFFFFFL, tokens.bgSurface.toArgb().toLong() and 0xFFFFFFFFL)
        assertEquals(0xFFFFFFFFL, tokens.bgCard.toArgb().toLong() and 0xFFFFFFFFL)
        assertEquals(0xFF1E7A4C.toLong() and 0xFFFFFFFFL, tokens.accent.toArgb().toLong() and 0xFFFFFFFFL)
        assertEquals(20.dp, tokens.cornerRadius)
        assertEquals(3.dp, tokens.borderWidth)
        assertEquals(HolmPatternKind.GRID, tokens.surfacePattern)

        // Contrast healing guarantees AA on custom colors.
        val primaryOnCard = ContrastUtils.contrastRatio(
            tokens.textPrimary.toArgb().toLong() and 0xFFFFFFFFL,
            tokens.bgCard.toArgb().toLong() and 0xFFFFFFFFL,
        )
        val accentFgOnAccent = ContrastUtils.contrastRatio(
            tokens.accentFg.toArgb().toLong() and 0xFFFFFFFFL,
            tokens.accent.toArgb().toLong() and 0xFFFFFFFFL,
        )
        assertTrue("custom primary/card contrast $primaryOnCard < 4.5", primaryOnCard >= 4.5)
        assertTrue("custom accentFg/accent contrast $accentFgOnAccent < 4.5", accentFgOnAccent >= 4.5)

        // One-tap revert to preset drops customDesign/packPalette and restores base tokens.
        val revertedSpec = spec.copy(style = ThemeStyle.BOTANICAL_ZEN, customDesign = null, packPalette = null)
        assertNull(revertedSpec.customDesign)
        assertNull(revertedSpec.packPalette)
        val reverted = HolmThemeTokens.resolve(revertedSpec, systemIsDark = true)
        assertTrue(reverted.isDark)
    }

    @Test
    fun customDesignContrastHealingFixesUnreadableInk() {
        val spec = HolmThemeSpec(
            style = ThemeStyle.NATIVE,
            customDesign = HolmCustomThemeDesign(
                appearance = ThemeAppearance.LIGHT,
                canvasBg = "#FFFFFF",
                cardBg = "#FFFFFF",
                inkPrimary = "#EEEEEE",
                inkSecondary = "#F0F0F0",
                accent = "#FFFF00",
                accentFg = "#FFFFEE",
            ),
        )
        val tokens = HolmThemeTokens.resolve(spec, systemIsDark = false)
        val primaryOnCard = ContrastUtils.contrastRatio(
            tokens.textPrimary.toArgb().toLong() and 0xFFFFFFFFL,
            tokens.bgCard.toArgb().toLong() and 0xFFFFFFFFL,
        )
        val secondaryOnCard = ContrastUtils.contrastRatio(
            tokens.textSecondary.toArgb().toLong() and 0xFFFFFFFFL,
            tokens.bgCard.toArgb().toLong() and 0xFFFFFFFFL,
        )
        val accentFgOnAccent = ContrastUtils.contrastRatio(
            tokens.accentFg.toArgb().toLong() and 0xFFFFFFFFL,
            tokens.accent.toArgb().toLong() and 0xFFFFFFFFL,
        )
        assertTrue("healed primary contrast $primaryOnCard < 4.5", primaryOnCard >= 4.5)
        assertTrue("healed secondary contrast $secondaryOnCard < 4.5", secondaryOnCard >= 4.5)
        assertTrue("healed accentFg contrast $accentFgOnAccent < 4.5", accentFgOnAccent >= 4.5)
    }
}
