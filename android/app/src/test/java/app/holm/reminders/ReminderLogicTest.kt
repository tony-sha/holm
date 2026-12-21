package app.holm.reminders

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReminderLogicTest {
    @Test
    fun reconcileCancelsStaleAndSchedulesOnlyNew() {
        val existing = setOf("k1", "k2", "k_deleted_island")
        val desired = listOf(
            ReminderPlanItem("k2", "island_a", "Title", "Body", 1000L),
            ReminderPlanItem("k3", "island_b", "Title", "Body", 2000L),
        )
        val diff = ReminderLogic.reconcile(existing, desired)
        assertEquals(setOf("k1", "k_deleted_island"), diff.toCancelKeys)
        assertEquals(listOf("k3"), diff.toSchedule.map { it.dedupKey })
    }

    @Test
    fun quietHoursHandlesOvernightAndDaytimeWindows() {
        // Overnight 22:00 - 08:00
        assertTrue(ReminderLogic.isInQuietHours(23 * 60, 22 * 60, 8 * 60))
        assertTrue(ReminderLogic.isInQuietHours(7 * 60 + 59, 22 * 60, 8 * 60))
        assertFalse(ReminderLogic.isInQuietHours(8 * 60, 22 * 60, 8 * 60))
        assertFalse(ReminderLogic.isInQuietHours(14 * 60, 22 * 60, 8 * 60))

        // Daytime 12:00 - 14:00
        assertTrue(ReminderLogic.isInQuietHours(13 * 60, 12 * 60, 14 * 60))
        assertFalse(ReminderLogic.isInQuietHours(14 * 60, 12 * 60, 14 * 60))

        // Equal start/end disables quiet window
        assertFalse(ReminderLogic.isInQuietHours(10 * 60, 22 * 60, 22 * 60))
    }

    @Test
    fun formatsMinutesZeroPadded() {
        assertEquals("08:05", ReminderLogic.formatMinutes(8 * 60 + 5))
        assertEquals("22:00", ReminderLogic.formatMinutes(22 * 60))
    }
}
