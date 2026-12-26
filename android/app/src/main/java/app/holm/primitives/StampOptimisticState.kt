package app.holm.primitives

/**
 * Island-scoped overlay of optimistic stamps for one [StampGridModel].
 *
 * Persisted stamps are carried by [StampCellModel.stamped]; [stampedDates]
 * holds the ISO dates the user just stamped locally before the action
 * round-trips. The overlay is bound to [islandId] so a mark made on one
 * island cannot be resolved against the same ISO-date cell on another island
 * while the process lives (the F-3 cross-island leak).
 *
 * This is a pure reducer: the Compose layer owns the `remember(islandId)`
 * lifecycle, while all transition/count rules live here and are JVM-tested.
 */
internal data class StampOptimisticState(
    val islandId: String? = null,
    val stampedDates: Set<String> = emptySet(),
) {
    /** Returns a copy with [dateIso] added to the optimistic set. */
    fun stamp(dateIso: String): StampOptimisticState =
        copy(stampedDates = stampedDates + dateIso)

    fun isDateStamped(dateIso: String): Boolean = dateIso in stampedDates

    /** A cell is active when persisted-stamped or present in the overlay. */
    fun isCellStamped(cell: StampCellModel): Boolean =
        cell.stamped || cell.dateIso in stampedDates

    /** Number of cells currently presented as stamped. */
    fun effectiveCount(cells: List<StampCellModel>): Int =
        cells.count { isCellStamped(it) }
}

/**
 * Pure scope transition behind the keyed `remember(islandId)` reset.
 *
 * A different [islandId] discards the previous island's optimistic dates; the
 * same scope returns the overlay unchanged. `null` scope (preview/generic
 * grids) is treated as its own stable scope.
 */
internal fun StampOptimisticState.forIsland(islandId: String?): StampOptimisticState =
    if (islandId == this.islandId) {
        this
    } else {
        StampOptimisticState(islandId = islandId)
    }
