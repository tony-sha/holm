package app.holm.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import uniffi.holm_ffi.FfiIslandSnapshot
import uniffi.holm_ffi.FfiRefreshPolicy
import uniffi.holm_ffi.FfiResolvedArena

/**
 * Item118 N1 — deterministic reducer for a failed `loadSnapshot`.
 *
 * A failed island switch/reload must drop the previous island's snapshot/canvas
 * so the sidebar-highlighted island and the center canvas cannot diverge
 * (sidebar A / center B split-brain), while the error banner and active island
 * selection survive. Plain JVM test: the UniFFI data classes are ordinary
 * Kotlin data classes.
 */
class Item118SnapshotFailureReducerTest {

    private fun snapshot(): FfiIslandSnapshot = FfiIslandSnapshot(
        islandId = "item118_hike",
        headRevId = "rev-1",
        schemaRev = 7L,
        viewId = "home",
        resolvedState = emptyMap(),
        arena = FfiResolvedArena(
            snapshotSeq = 3UL,
            refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
            rootIndex = 0u,
            nodes = emptyList(),
            theme = null,
        ),
    )

    @Test
    fun failureClearsStaleSnapshotButKeepsIslandSelectionAndBanner() {
        val current = HolmUiState(
            activeIslandId = "item118_hike",
            snapshot = snapshot(),
            errorMessage = null,
        )

        val next = snapshotLoadFailureState(current, "item118 simulated snapshot failure")

        assertNull("old canvas snapshot must be cleared", next.snapshot)
        assertEquals("item118 simulated snapshot failure", next.errorMessage)
        assertEquals("active island stays selected for retry", "item118_hike", next.activeIslandId)
    }

    @Test
    fun failureWithNullMessageStillClearsSnapshot() {
        val current = HolmUiState(activeIslandId = "a", snapshot = snapshot())

        val next = snapshotLoadFailureState(current, null)

        assertNull(next.snapshot)
        assertNull(next.errorMessage)
        assertEquals("a", next.activeIslandId)
    }

    @Test
    fun failureWithoutPriorSnapshotIsIdempotent() {
        val current = HolmUiState(activeIslandId = "b", snapshot = null)

        val next = snapshotLoadFailureState(current, "boom")

        assertNull(next.snapshot)
        assertEquals("boom", next.errorMessage)
        assertEquals("b", next.activeIslandId)
    }

    @Test
    fun failureDoesNotRewriteNavigationStack() {
        val current = HolmUiState(
            activeIslandId = "item118_hike",
            snapshot = snapshot(),
            viewStack = listOf(RouteEntry("home"), RouteEntry("detail")),
        )

        val next = snapshotLoadFailureState(current, "boom")

        assertEquals(listOf(RouteEntry("home"), RouteEntry("detail")), next.viewStack)
    }
}
