package app.holm.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Locale

/**
 * Item111 I-HISTORY-COPY-01 Android parity coverage for the display-only
 * revision summary / epoch mapper. Plain JVM only.
 */
class Item111RevisionHistoryCopyTest {

    @Test
    fun agentLoopMapsToAssistantCopyInBothLanguages() {
        assertEquals("AI 助手创建", RevisionHistoryCopy.summarize("agent_loop", isEnglish = false))
        assertEquals("Created by the assistant", RevisionHistoryCopy.summarize("agent_loop", isEnglish = true))
        assertEquals("AI 助手创建", RevisionHistoryCopy.summarize(" AGENT_LOOP ", isEnglish = false))
    }

    @Test
    fun initAndSeedTagsMapToSafeInitialCopy() {
        assertEquals("初始版本", RevisionHistoryCopy.summarize("init", isEnglish = false))
        assertEquals("内置种子版本", RevisionHistoryCopy.summarize("seed", isEnglish = false))
        assertEquals("Initial version", RevisionHistoryCopy.summarize("init", isEnglish = true))
    }

    @Test
    fun rollbackSummaryHidesUlidAndNestedRawText() {
        val raw = "Rollback to 01J8Z3K7M2P9Q4R6T8V0WXY1AB (切换为双列布局)"
        val zh = RevisionHistoryCopy.summarize(raw, isEnglish = false)
        val en = RevisionHistoryCopy.summarize(raw, isEnglish = true)
        assertEquals("已回滚至历史版本", zh)
        assertEquals("Rolled back to an earlier version", en)
        assertFalse(zh.contains("01J8Z3K7M2P9Q4R6T8V0WXY1AB"))
        assertFalse(en.contains("Rollback to"))
    }

    @Test
    fun cyberTelemetrySentenceMapsToLocalizedName() {
        assertEquals(
            "更新主题为「暗夜遥测」",
            RevisionHistoryCopy.summarize("更新主题为 cyber_telemetry", isEnglish = false),
        )
        assertEquals(
            "Switched theme to “Cyber Telemetry”",
            RevisionHistoryCopy.summarize("更新主题为 cyber_telemetry", isEnglish = true),
        )
    }

    @Test
    fun everyKnownThemeIdLocalizesInsideSentence() {
        // raw id -> (zh name, en name), mirrors HolmThemeStyle.
        val themes = mapOf(
            "native" to ("原生极简" to "Native Minimal"),
            "editorial_paper" to ("纸墨志" to "Editorial Paper"),
            "swiss_brutal" to ("波普野兽派" to "Swiss Brutal"),
            "cyber_telemetry" to ("暗夜遥测" to "Cyber Telemetry"),
            "bento_glass" to ("柔光玻璃" to "Bento Glass"),
            "eink_mono" to ("墨水屏" to "E-Ink Mono"),
            "washi_journal" to ("和纸手账" to "Washi Journal"),
            "retro_arcade" to ("复古掌机" to "Retro Arcade"),
            "film_studio" to ("胶片暗房" to "Film Studio"),
            "botanical_zen" to ("森系茶室" to "Botanical Zen"),
            "blueprint_arch" to ("建筑蓝图" to "Blueprint Arch"),
            "warm_clay" to ("温润陶瓷" to "Warm Clay"),
        )
        themes.forEach { (raw, names) ->
            val zh = RevisionHistoryCopy.summarize("更新主题为 $raw", isEnglish = false)
            val en = RevisionHistoryCopy.summarize("更新主题为 $raw", isEnglish = true)
            assertTrue("zh $raw -> $zh", zh.contains(names.first))
            assertFalse("zh $raw must not leak id: $zh", zh.contains(raw))
            assertTrue("en $raw -> $en", en.contains(names.second))
            assertFalse("en $raw must not leak id: $en", en.contains(raw))
        }
    }

    @Test
    fun unknownThemeTokenDoesNotLeakAndGetsSafeCopy() {
        val zh = RevisionHistoryCopy.summarize("更新主题为 future_quantum_theme", isEnglish = false)
        assertEquals("更新主题", zh)
        assertFalse(zh.contains("future_quantum_theme"))
    }

    @Test
    fun emptyAndNullSummariesUseGenericUpdateCopy() {
        assertEquals("版本更新", RevisionHistoryCopy.summarize(null, isEnglish = false))
        assertEquals("Version update", RevisionHistoryCopy.summarize("   ", isEnglish = true))
    }

    @Test
    fun unknownSnakeCaseEngineeringTokensCollapseToGeneric() {
        assertEquals("版本更新", RevisionHistoryCopy.summarize("set_grid_columns_v2", isEnglish = false))
        assertEquals("Version update", RevisionHistoryCopy.summarize("some_internal_action", isEnglish = true))
    }

    @Test
    fun bareUlidCollapsesToGeneric() {
        val ulid = "01J8Z3K7M2P9Q4R6T8V0WXY1AB"
        assertEquals("版本更新", RevisionHistoryCopy.summarize(ulid, isEnglish = false))
    }

    @Test
    fun naturalChineseSummariesArePreserved() {
        val raw = "将标题重命名为「我的说明书」"
        assertEquals(raw, RevisionHistoryCopy.summarize(raw, isEnglish = false))
        assertEquals("切换为双列布局", RevisionHistoryCopy.summarize("切换为双列布局", isEnglish = false))
        assertEquals("恢复默认布局", RevisionHistoryCopy.summarize("恢复默认布局", isEnglish = false))
    }

    @Test
    fun embeddedThemeIdIsLocalizedButSentenceKept() {
        assertEquals(
            "已切换视觉风格 暗夜遥测",
            RevisionHistoryCopy.summarize("已切换视觉风格 cyber_telemetry", isEnglish = false),
        )
    }

    @Test
    fun zeroAndNegativeEpochsClassifyBuiltInAndNeverRender1970() {
        assertEquals(RevisionHistoryCopy.TimestampKind.BUILT_IN, RevisionHistoryCopy.timestampKind(0L))
        assertEquals(RevisionHistoryCopy.TimestampKind.BUILT_IN, RevisionHistoryCopy.timestampKind(-1L))
        assertEquals("内置版本", RevisionHistoryCopy.timestampText(0L, isEnglish = false))
        assertEquals("Built-in version", RevisionHistoryCopy.timestampText(-42L, isEnglish = true))
    }

    @Test
    fun positiveEpochFormatsPost1970Date() {
        // 2023-11-14T22:13:20Z in epoch millis.
        val ms = 1_700_000_000_000L
        assertEquals(RevisionHistoryCopy.TimestampKind.VALID, RevisionHistoryCopy.timestampKind(ms))
        val text = RevisionHistoryCopy.timestampText(ms, isEnglish = false, locale = Locale.US)
        assertFalse(text.contains("1970"))
        assertTrue(text.contains("2023"))
    }

    @Test
    fun rollbackActionLabelCarriesSchemaRevision() {
        assertEquals("回滚至 v7", RevisionHistoryCopy.rollbackActionLabel(7L, isEnglish = false))
        assertEquals("Roll back to v7", RevisionHistoryCopy.rollbackActionLabel(7L, isEnglish = true))
    }

    @Test
    fun accessibilityLabelUsesMappedSummaryAndHidesRawTokens() {
        val label = RevisionHistoryCopy.rollbackAccessibilityLabel(
            summary = "Rollback to 01J8Z3K7M2P9Q4R6T8V0WXY1AB (x)",
            schemaRev = 3L,
            isEnglish = false,
        )
        assertEquals("回滚到版本 v3：已回滚至历史版本", label)
        assertFalse(label.contains("01J8Z3K7M2P9Q4R6T8V0WXY1AB"))
    }
}
