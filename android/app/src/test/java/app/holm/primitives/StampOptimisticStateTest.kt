package app.holm.primitives

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * JVM regression coverage for F-3: optimistic stamp overlay must be scoped per
 * island so a mark made on island A cannot leak onto the same ISO-date cell
 * of island B inside one process (device defect f3-cross-island-stamp-leak).
 */
class StampOptimisticStateTest {

    private fun cell(dateIso: String, stamped: Boolean = false) =
        StampCellModel(dateIso = dateIso, stamped = stamped, label = dateIso)

    @Test
    fun stampOnIslandA_doesNotLeakToSameDateOnIslandB() {
        // Reproduces the device scenario: A7 gesture lab stamps 2026-12-20,
        // then the user switches to A8 theme lab which has an unstamped cell
        // on the same calendar date.
        val islandA = "a7_gesture_lab"
        val islandB = "a8_theme_lab"
        val date = "2026-12-20"

        val stateA = StampOptimisticState(islandId = islandA).stamp(date)
        assertTrue(stateA.isDateStamped(date))
        assertEquals(1, stateA.effectiveCount(listOf(cell(date))))

        // Keyed remember(islandId) transition resets the overlay on switch.
        val stateB = stateA.forIsland(islandB)

        assertEquals(islandB, stateB.islandId)
        assertFalse("optimistic date must not cross islands", stateB.isDateStamped(date))
        val bCell = cell(date, stamped = false)
        assertFalse("B same-date cell must not render stamped", stateB.isCellStamped(bCell))
        assertEquals("B count must stay 0, not phantom 1/10", 0, stateB.effectiveCount(listOf(bCell)))
    }

    @Test
    fun sameIslandTransition_keepsOptimisticDates() {
        val state = StampOptimisticState(islandId = "a7_gesture_lab").stamp("2026-12-20")
        val same = state.forIsland("a7_gesture_lab")
        assertTrue(same.isDateStamped("2026-12-20"))
        assertEquals(1, same.stampedDates.size)
    }

    @Test
    fun persistedStampOnB_stillCountsAfterSwitch() {
        // DB truth (cell.stamped) is authoritative and must survive scope
        // changes even though the optimistic overlay is discarded.
        val stateA = StampOptimisticState(islandId = "a7").stamp("2026-12-20")
        val stateB = stateA.forIsland("a8")

        val persistedCell = cell("2026-12-20", stamped = true)
        assertTrue(stateB.isCellStamped(persistedCell))
        assertEquals(1, stateB.effectiveCount(listOf(persistedCell)))
    }

    @Test
    fun stampAccumulatesDistinctDates_andIdempotentForSameDate() {
        var state = StampOptimisticState(islandId = "a7")
        state = state.stamp("2026-12-19").stamp("2026-12-20")
        state = state.stamp("2026-12-20") // re-stamp same day
        assertEquals(setOf("2026-12-19", "2026-12-20"), state.stampedDates)

        val cells = listOf(
            cell("2026-12-19"),
            cell("2026-12-20"),
            cell("2026-12-21"),
        )
        assertEquals(2, state.effectiveCount(cells))
    }

    @Test
    fun nullIslandScope_isStableAndIsolatedFromNamedScope() {
        val generic = StampOptimisticState().stamp("2026-12-20")
        // null -> null keeps the overlay.
        assertTrue(generic.forIsland(null).isDateStamped("2026-12-20"))
        // null -> named island resets.
        val named = generic.forIsland("a8")
        assertFalse(named.isDateStamped("2026-12-20"))
        // named -> null resets to a fresh generic scope.
        val backToNull = StampOptimisticState(islandId = "a8").stamp("2026-12-20").forIsland(null)
        assertFalse(backToNull.isDateStamped("2026-12-20"))
    }
}
