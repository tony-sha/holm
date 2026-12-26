package app.holm.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Item 98 JVM coverage for the explicit layout-editor Cancel transition.
 *
 * [HolmViewModel] needs Android/FFI collaborators, so the exit/toggle state
 * semantics live in the pure [DirectLayoutEditState] reducer and are exercised
 * here without Robolectric. The ViewModel maps HolmUiState into this reducer
 * and writes back only `isEditingLayout` / `layoutErrorMessage`.
 */
class DirectLayoutCancelTest {

    private fun editingState(): DirectLayoutEditState = DirectLayoutEditState(
        isEditing = true,
        errorMessage = "last-block guard",
        undoPrevRevId = "rev_prev_1",
        undoIslandId = "island_caffeine",
        undoMessage = "已调整布局，5 秒内可撤回",
    )

    @Test
    fun exitClearsEditingAndErrorButPreservesUndoTicket() {
        val exited = editingState().exited()

        assertFalse(exited.isEditing)
        assertNull(exited.errorMessage)
        // The 5-second Snackbar undo ticket must survive Cancel.
        assertEquals("rev_prev_1", exited.undoPrevRevId)
        assertEquals("island_caffeine", exited.undoIslandId)
        assertEquals("已调整布局，5 秒内可撤回", exited.undoMessage)
    }

    @Test
    fun exitFromInactiveStateStaysInactive() {
        val idle = DirectLayoutEditState(
            isEditing = false,
            errorMessage = null,
            undoPrevRevId = "rev_prev_2",
        )

        val exited = idle.exited()

        assertFalse(exited.isEditing)
        assertNull(exited.errorMessage)
        assertEquals("rev_prev_2", exited.undoPrevRevId)
    }

    @Test
    fun toggleFlipsEditingAndClearsErrorInBothDirections() {
        val on = DirectLayoutEditState(isEditing = false, errorMessage = "old")
            .toggled()

        assertTrue(on.isEditing)
        assertNull(on.errorMessage)

        val off = editingState().toggled()

        assertFalse(off.isEditing)
        assertNull(off.errorMessage)
        // Toggle-off goes through the same cleanup and keeps the undo ticket.
        assertEquals("rev_prev_1", off.undoPrevRevId)
        assertEquals("island_caffeine", off.undoIslandId)
    }

    @Test
    fun reducerDoesNotMutateInput() {
        val original = editingState()
        val snapshot = original.copy()

        original.exited()
        original.toggled()

        assertEquals(snapshot, original)
    }
}
