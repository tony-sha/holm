package app.holm.primitives

import org.junit.Assert.assertEquals
import org.junit.Test

class TimeRhythmPrimitivesTest {
    @Test
    fun heatmapFiltersBySelectedRange() {
        val cells = (0 until 120).map { i ->
            HeatmapCellModel(
                dateIso = "2026-01-${(i % 28 + 1).toString().padStart(2, '0')}",
                count = i % 5,
                value = (i % 5).toDouble(),
                level = i % 5,
            )
        }
        assertEquals(28, TimeRhythmLogic.filterHeatmapCells(cells, HeatmapRange.DAYS_28).size)
        assertEquals(90, TimeRhythmLogic.filterHeatmapCells(cells, HeatmapRange.DAYS_90).size)
        assertEquals(120, TimeRhythmLogic.filterHeatmapCells(cells, HeatmapRange.YEAR).size)
    }

    @Test
    fun timerFormattingAndBoundsWork() {
        assertEquals("00:00", TimeRhythmLogic.formatClock(-5))
        assertEquals("00:00", TimeRhythmLogic.formatClock(0))
        assertEquals("01:05", TimeRhythmLogic.formatClock(65))
        assertEquals("25:00", TimeRhythmLogic.formatClock(1_500))
        assertEquals(1, TimeRhythmLogic.normalizeTimerSeconds(0))
        assertEquals(14_400, TimeRhythmLogic.normalizeTimerSeconds(99_999))
        assertEquals(listOf(300, 900, 1_500), TimeRhythmLogic.normalizePresets(listOf(1_500, 0, 300, 1_500, 900, 20_000)))
    }

    @Test
    fun timelineSortsDescendingByDateLabel() {
        val sorted = TimeRhythmLogic.sortTimelineDescending(
            listOf(
                TimelineEntryModel("r1", "2026-01-01", "First"),
                TimelineEntryModel("r3", "2026-01-03", "Third"),
                TimelineEntryModel("r2", "2026-01-02", "Second"),
            ),
        )
        assertEquals(listOf("r3", "r2", "r1"), sorted.map { it.recordId })
    }
}
