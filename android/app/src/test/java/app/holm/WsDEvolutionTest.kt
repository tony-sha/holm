package app.holm

import app.holm.theme.ThemePackLocalHelper
import app.holm.ui.DirectLayoutBlockInfo
import app.holm.ui.DirectLayoutEditorDefaults
import app.holm.ui.DirectLayoutValidator
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WsDEvolutionTest {
    @Test
    fun layoutUndoDurationIsFiveSeconds() {
        assertEquals(5_000L, DirectLayoutEditorDefaults.LAYOUT_UNDO_DURATION_MS)
    }

    @Test
    fun layoutValidatorGuardsTitleAndLastBlock() {
        assertTrue(DirectLayoutValidator.validateTitle("  月度支出  ", isChinese = true).isSuccess)
        assertEquals("月度支出", DirectLayoutValidator.validateTitle("  月度支出  ", isChinese = true).getOrNull())
        assertTrue(DirectLayoutValidator.validateTitle("   ", isChinese = true).isFailure)
        assertTrue(DirectLayoutValidator.validateTitle("字".repeat(65), isChinese = true).isFailure)

        val onlyBlock = DirectLayoutBlockInfo(
            id = "only_block",
            displayTitle = "记录列表",
            isTopLevelPageChild = true,
            canMoveUp = false,
            canMoveDown = false,
            isOnlyPageBlock = true,
        )
        val msg = DirectLayoutValidator.guardRemove(onlyBlock, isChinese = true)
        assertNotNull(msg)
        assertTrue(msg!!.contains("至少需要保留一个"))

        val removableBlock = onlyBlock.copy(isOnlyPageBlock = false)
        assertNull(DirectLayoutValidator.guardRemove(removableBlock, isChinese = true))
    }

    @Test
    fun themePackLocalHelperChecksContrastAndHumanizesErrors() {
        val validJson = """
            {
              "schema_version": "holm.theme-pack/v1",
              "pack_id": "kyoto_matcha",
              "name": "京都抹茶",
              "name_en": "Kyoto Matcha",
              "author": "Holm Community",
              "palette": {
                "light": {
                  "bg_surface": "#F4F6F0",
                  "bg_card": "#FFFFFF",
                  "text_primary": "#1D261C",
                  "text_secondary": "#4A5947",
                  "accent": "#2E6A43",
                  "accent_fg": "#FFFFFF"
                },
                "dark": {
                  "bg_surface": "#121712",
                  "bg_card": "#1A211A",
                  "text_primary": "#ECF2EA",
                  "text_secondary": "#A7B8A3",
                  "accent": "#76C48D",
                  "accent_fg": "#0F1B12"
                }
              }
            }
        """.trimIndent()
        assertTrue(ThemePackLocalHelper.localContrastWarnings(validJson, isChinese = true).isEmpty())

        val lowContrast = validJson.replace("#1D261C", "#929292")
        val warnings = ThemePackLocalHelper.localContrastWarnings(lowContrast, isChinese = true)
        assertTrue(warnings.isNotEmpty())
        assertTrue(warnings.first().contains("4.5:1"))

        assertTrue(
            ThemePackLocalHelper.humanizeError("invalid hex color for accent", isChinese = true)
                .contains("#RRGGBB")
        )
        assertTrue(
            ThemePackLocalHelper.humanizeError("unknown field custom_css", isChinese = true)
                .contains("不支持的字段")
        )
    }
}
