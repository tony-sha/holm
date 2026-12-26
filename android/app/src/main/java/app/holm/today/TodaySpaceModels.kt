package app.holm.today

import app.holm.agent.AgentRoutineRunItem
import app.holm.theme.HolmThemeSpec
import app.holm.theme.ThemeStyle
import uniffi.holm_ffi.FfiAgentTodo
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiIslandSummary
import uniffi.holm_ffi.FfiResolvedArena
import uniffi.holm_ffi.FfiTodaySpacePin
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Local-only Today Space pin entry persisted in SQLite v8 (`today_space_pins`).
 */
data class TodaySpacePinItem(
    val islandId: String,
    val sortOrder: Long,
    val tileSpan: String = "1",
    val showLiveVector: Boolean = true,
    val pinnedAt: Long = 0L,
) {
    val isFullWidth: Boolean get() = tileSpan == "full"
    val isWide: Boolean get() = tileSpan == "2" || tileSpan == "full"

    companion object {
        fun fromFfi(row: FfiTodaySpacePin): TodaySpacePinItem = TodaySpacePinItem(
            islandId = row.islandId,
            sortOrder = row.sortOrder,
            tileSpan = row.tileSpan,
            showLiveVector = row.showLiveVector,
            pinnedAt = row.pinnedAt,
        )
    }
}

/**
 * Aggregated real-time tile snapshot for a single island in Today Space.
 * Built strictly from local SQLite queries (0 network, 0 implicit cross-island grants).
 */
data class TodayIslandTileData(
    val summary: FfiIslandSummary,
    val pin: TodaySpacePinItem,
    val themeStyle: ThemeStyle = ThemeStyle.NATIVE,
    val themeSpec: HolmThemeSpec = HolmThemeSpec(style = themeStyle),
    val accentHex: String? = null,
    val metricLabel: String? = null,
    val metricValue: String? = null,
    val progressRatio: Float? = null,
    val isRecommended: Boolean = false,
    val latestExcerptTitle: String? = null,
    val latestExcerptSubtitle: String? = null,
    val lastUpdatedShortDate: String? = null,
)

/**
 * Complete UI state rendered by [TodaySpaceScreen].
 */
data class TodaySpaceUiState(
    val tiles: List<TodayIslandTileData> = emptyList(),
    val explicitPins: List<TodaySpacePinItem> = emptyList(),
    val isUsingRecommendations: Boolean = false,
    val todayTodos: List<FfiAgentTodo> = emptyList(),
    val unreadRuns: List<AgentRoutineRunItem> = emptyList(),
    val loading: Boolean = false,
    val errorMessage: String? = null,
)

/**
 * Pure deterministic layout and pin-resolution helpers for Today Space Bento canvas.
 */
object TodaySpaceLayoutHelper {
    const val MIN_RECOMMENDED_PINS = 2
    const val MAX_PINNED_ISLANDS = 6
    const val DEFAULT_RECOMMENDED_COUNT = 3

    /**
     * Resolves visible island tiles:
     * - Filters out deleted islands gracefully (0 crashes on island deletion).
     * - Honors persisted `(sortOrder ASC, pinnedAt ASC)`.
     * - When no pins exist and [allowRecommendations] is true, offers up to 3 most recently
     *   updated islands as read-only recommendations without writing to SQLite.
     */
    fun resolveVisiblePins(
        allIslands: List<FfiIslandSummary>,
        storedPins: List<TodaySpacePinItem>,
        allowRecommendations: Boolean = false,
    ): Pair<List<TodaySpacePinItem>, Boolean> {
        val aliveIds = allIslands.map { it.islandId }.toSet()
        val livePins = storedPins
            .filter { it.islandId in aliveIds }
            .sortedWith(compareBy<TodaySpacePinItem> { it.sortOrder }.thenBy { it.pinnedAt })
            .take(MAX_PINNED_ISLANDS)
        if (livePins.isNotEmpty() || !allowRecommendations) {
            return livePins to false
        }
        val recommended = allIslands
            .sortedByDescending { it.updatedAt }
            .take(DEFAULT_RECOMMENDED_COUNT)
            .mapIndexed { idx, summary ->
                TodaySpacePinItem(
                    islandId = summary.islandId,
                    sortOrder = idx.toLong(),
                    tileSpan = if (idx == 0 && allIslands.size >= 3) "full" else "1",
                    showLiveVector = true,
                    pinnedAt = summary.updatedAt,
                )
            }
        return recommended to true
    }

    /**
     * Packs Bento tiles into balanced rows so deleting an island cleanly reflows the remaining
     * cards without leaving dangling empty spans.
     */
    fun arrangeBentoRows(tiles: List<TodayIslandTileData>): List<List<TodayIslandTileData>> {
        if (tiles.isEmpty()) return emptyList()
        val rows = mutableListOf<List<TodayIslandTileData>>()
        var pendingSingle: TodayIslandTileData? = null
        for (tile in tiles) {
            if (tile.pin.isWide) {
                if (pendingSingle != null) {
                    rows.add(listOf(pendingSingle))
                    pendingSingle = null
                }
                rows.add(listOf(tile))
            } else {
                if (pendingSingle == null) {
                    pendingSingle = tile
                } else {
                    rows.add(listOf(pendingSingle, tile))
                    pendingSingle = null
                }
            }
        }
        if (pendingSingle != null) {
            rows.add(listOf(pendingSingle))
        }
        return rows
    }

    /**
     * Extracts the user's latest real record excerpt from a local `home` arena snapshot
     * (0 network, 0 new FFI calls, Design v2 §3.3).
     */
    fun extractLatestExcerpt(arena: FfiResolvedArena?): Pair<String?, String?> {
        if (arena == null) return null to null
        var fallback: Pair<String?, String?>? = null
        for (node in arena.nodes) {
            when (val k = node.kind) {
                is FfiFlatNodeKind.RecordRow -> {
                    val t = k.title.trim()
                    if (t.isNotEmpty()) {
                        val sub = k.subtitle?.trim()?.takeIf { it.isNotEmpty() }
                        val isAggregateShare = sub?.contains("占比") == true ||
                            sub?.lowercase()?.contains("share") == true ||
                            (k.trailing?.contains("%") == true && sub == null)
                        if (isAggregateShare) {
                            if (fallback == null) fallback = t to sub
                        } else {
                            return t to sub
                        }
                    }
                }
                is FfiFlatNodeKind.Timeline -> {
                    val first = k.entries.firstOrNull { it.title.isNotBlank() }
                    if (first != null) return first.title.trim() to first.subtitle?.trim()?.takeIf { it.isNotEmpty() }
                }
                is FfiFlatNodeKind.KanbanBoard -> {
                    val first = k.items.firstOrNull { it.title.isNotBlank() }
                    if (first != null) return first.title.trim() to first.subtitle?.trim()?.takeIf { it.isNotEmpty() }
                }
                is FfiFlatNodeKind.CoverShelf -> {
                    val first = k.items.firstOrNull { it.title.isNotBlank() }
                    if (first != null) return first.title.trim() to first.subtitle?.trim()?.takeIf { it.isNotEmpty() }
                }
                else -> Unit
            }
        }
        return fallback ?: (null to null)
    }

    fun formatShortDate(epochMs: Long): String? {
        if (epochMs <= 0L) return null
        return runCatching {
            SimpleDateFormat("MM/dd", Locale.getDefault()).format(Date(epochMs))
        }.getOrNull()
    }
}
