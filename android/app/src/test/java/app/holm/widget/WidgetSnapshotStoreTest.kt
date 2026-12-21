package app.holm.widget

import app.holm.core.DeepLinkParser
import app.holm.core.HolmDeepLink
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WidgetSnapshotStoreTest {
    @Test
    fun snapshotRoundTripsAndRespectsLimits() {
        val snapshot = WidgetSnapshot(
            updatedAtMs = 1_765_000_000_000L,
            pinnedIsland = WidgetIslandSummary(
                id = "habit_pulse",
                name = "习惯脉搏",
                pillText = "3/4",
                metrics = listOf(
                    WidgetMetricItem(label = "今日完成", value = "3", subtitle = "目标 4"),
                    WidgetMetricItem(label = "连续坚持", value = "12 天"),
                    WidgetMetricItem(label = "溢出项", value = "99"),
                ),
                progressRatio = 1.5f,
                quickActions = listOf(
                    WidgetQuickAction("a1", "喝水", "quick_log"),
                    WidgetQuickAction("a2", "散步", "quick_log"),
                    WidgetQuickAction("a3", "多余", "quick_log"),
                ),
            ),
            recentIslands = (0 until 5).map { idx ->
                WidgetIslandSummary(id = "i_$idx", name = "小岛 $idx", pillText = "0")
            },
        )

        val encoded = snapshot.toBoundedJsonString()
        assertTrue(encoded.toByteArray(Charsets.UTF_8).size <= WidgetSnapshot.MAX_ENCODED_BYTES)

        val decoded = WidgetSnapshot.fromJsonString(encoded)
        assertNotNull(decoded)
        assertEquals("habit_pulse", decoded!!.pinnedIsland!!.id)
        assertEquals(2, decoded.pinnedIsland!!.metrics.size)
        assertEquals(2, decoded.pinnedIsland!!.quickActions.size)
        assertEquals(1.0f, decoded.pinnedIsland!!.progressRatio!!, 0.001f)
        assertEquals(3, decoded.recentIslands.size)
    }

    @Test
    fun snapshotRejectsOversizedOrMalformedJson() {
        assertNull(WidgetSnapshot.fromJsonString(null))
        assertNull(WidgetSnapshot.fromJsonString(""))
        assertNull(WidgetSnapshot.fromJsonString("{not-json"))
        val huge = "x".repeat(WidgetSnapshot.MAX_ENCODED_BYTES + 10)
        assertNull(WidgetSnapshot.fromJsonString(huge))
    }

    @Test
    fun islandOrderHelperMatchesRustReorderSemantics() {
        val items = listOf("a", "b", "c", "d")
        val reordered = IslandOrderHelper.applyOrder(items, listOf("c", "unknown", "a")) { it }
        assertEquals(listOf("c", "a", "b", "d"), reordered)

        assertEquals(listOf("c", "a", "b", "d"), IslandOrderHelper.moveToTop(items, "c"))
        assertEquals(items, IslandOrderHelper.moveToTop(items, "a"))
        assertEquals(listOf("a", "c", "b", "d"), IslandOrderHelper.moveBy(items, "c", -1))
        assertEquals(listOf("a", "b", "d", "c"), IslandOrderHelper.moveBy(items, "c", 1))
        assertEquals(items, IslandOrderHelper.moveBy(items, "d", 1))
    }

    @Test
    fun deepLinkParserHandlesQuickLogUri() {
        val parsed = DeepLinkParser.parse("holm://island/daily_ledger/quick-log?note=%E7%BE%8E%E5%BC%8F")
        assertTrue(parsed is HolmDeepLink.OpenIsland)
        val open = parsed as HolmDeepLink.OpenIsland
        assertEquals("daily_ledger", open.islandId)
        assertTrue(open.isQuickLog)
        assertEquals("美式", open.quickNote)
    }
}
