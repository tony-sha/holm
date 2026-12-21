package app.holm.ui

import app.holm.theme.BannerStyle
import app.holm.theme.HolmThemeSpec
import app.holm.theme.ThemeStyle
import app.holm.theme.TypographyKnob
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.holm_ffi.FfiChangeScope

class ThemePreviewPolicyTest {
    @Test
    fun previewThemeOverridesActiveAndFallsBackWhenNull() {
        val active = HolmThemeSpec(style = ThemeStyle.NATIVE)
        val preview = HolmThemeSpec(
            style = ThemeStyle.RETRO_ARCADE,
            typography = TypographyKnob.MONO,
            banner = BannerStyle.GRID,
        )
        assertEquals(preview, resolveShaperPreviewTheme(active, preview))
        assertEquals(active, resolveShaperPreviewTheme(active, null))
    }

    @Test
    fun changeScopeThemeLabelIsLocalized() {
        assertEquals("主题", localizedChangeScopeLabel(FfiChangeScope.THEME, isEnglish = false))
        assertEquals("Theme", localizedChangeScopeLabel(FfiChangeScope.THEME, isEnglish = true))
    }
}
