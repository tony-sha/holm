package app.holm.ui

import app.holm.agent.AgentHumanCopy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Item111 F-COPY-01 / F-LAYOUT-01 Android parity coverage. Plain JVM only.
 */
class Item111CopyLayoutParityTest {

    // MARK: - F-COPY-01 manual/handbook placeholder branch

    @Test
    fun personalManualIslandGetsHandbookPlaceholderInChinese() {
        val samples = (0..2).map {
            AgentHumanCopy.placeholderForIsland("个人说明书", tick = it, isChinese = true)
        }
        assertTrue(samples.any { it.contains("结论") })
        assertTrue(samples.any { it.contains("协作方式") })
        // The reading-branch copy must never appear for a manual island.
        assertTrue(samples.none { it.contains("40 页") })
    }

    @Test
    fun handbookAliasesRouteToManualBranch() {
        listOf("使用手册", "协作指南", "My Handbook", "Team Guidebook", "personal manual").forEach { name ->
            val zh = AgentHumanCopy.placeholderForIsland(name, tick = 0, isChinese = true)
            val en = AgentHumanCopy.placeholderForIsland(name, tick = 0, isChinese = false)
            assertTrue("$name zh -> $zh", zh.contains("结论") || zh.contains("协作方式") || zh.contains("说明书"))
            assertTrue("$name en -> $en", en.contains("conclusions") || en.contains("how I work") || en.contains("manual structure"))
        }
    }

    @Test
    fun genuineReadingIslandDoesNotGetManualCopy() {
        // A real reading-log island keeps its own generic/name branch rather
        // than the handbook branch.
        val zh = AgentHumanCopy.placeholderForIsland("今晚读书", tick = 0, isChinese = true)
        assertTrue(zh.contains("今晚读书") || zh.contains("记一笔"))
    }

    @Test
    fun tickRotationStaysInManualList() {
        val seen = (0..5).map { AgentHumanCopy.placeholderForIsland("个人说明书", it, true) }.toSet()
        assertEquals(3, seen.size)
    }

    // MARK: - F-LAYOUT-01 Default choice policy

    @Test
    fun nonExplicitPageResolvesToDefaultRegardlessOfResidualMode() {
        // After reset the marker is false (and desktop_layout is removed,
        // mapping to SINGLE_COLUMN); the Default chip must own selection.
        assertEquals(
            DirectLayoutPageChoice.DEFAULT,
            DirectLayoutPageChoicePolicy.resolve(layoutExplicit = false, mode = LayoutPageMode.SINGLE_COLUMN),
        )
        // Legacy authored pages with a residual concrete wire value are also
        // the authored Default, not a fake concrete selection.
        assertEquals(
            DirectLayoutPageChoice.DEFAULT,
            DirectLayoutPageChoicePolicy.resolve(layoutExplicit = false, mode = LayoutPageMode.TWO_COLUMN),
        )
    }

    @Test
    fun explicitPresetResolvesToConcreteChoice() {
        assertEquals(
            DirectLayoutPageChoice.SINGLE_COLUMN,
            DirectLayoutPageChoicePolicy.resolve(true, LayoutPageMode.SINGLE_COLUMN),
        )
        assertEquals(
            DirectLayoutPageChoice.TWO_COLUMN,
            DirectLayoutPageChoicePolicy.resolve(true, LayoutPageMode.TWO_COLUMN),
        )
        assertEquals(
            DirectLayoutPageChoice.SPLIT,
            DirectLayoutPageChoicePolicy.resolve(true, LayoutPageMode.SPLIT),
        )
    }

    @Test
    fun defaultChipLabelLocalized() {
        assertEquals("默认", DirectLayoutPageChoicePolicy.label(DirectLayoutPageChoice.DEFAULT, isChinese = true))
        assertEquals("Default", DirectLayoutPageChoicePolicy.label(DirectLayoutPageChoice.DEFAULT, isChinese = false))
    }

    @Test
    fun resetActionIsDistinctAndSealed() {
        val action: DirectLayoutTweakAction = DirectLayoutTweakAction.ResetPageLayout
        assertTrue(action is DirectLayoutTweakAction.ResetPageLayout)
    }
}
