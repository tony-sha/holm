package app.holm.widget

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

/**
 * Lightweight widget data model persisted as JSON (<= 64 KiB).
 * Zero SQLite / Rust initialization is required to render Glance home screen widgets.
 */
data class WidgetMetricItem(
    val label: String,
    val value: String,
    val subtitle: String? = null,
)

data class WidgetQuickAction(
    val id: String,
    val label: String,
    val actionId: String? = null,
)

data class WidgetIslandSummary(
    val id: String,
    val name: String,
    val pillText: String,
    val metrics: List<WidgetMetricItem> = emptyList(),
    val progressRatio: Float? = null,
    val quickActions: List<WidgetQuickAction> = emptyList(),
)

data class WidgetSnapshot(
    val schemaVersion: Int = CURRENT_SCHEMA_VERSION,
    val updatedAtMs: Long,
    val pinnedIsland: WidgetIslandSummary?,
    val recentIslands: List<WidgetIslandSummary> = emptyList(),
) {
    fun toJsonString(): String {
        val root = JSONObject()
        root.put("schemaVersion", schemaVersion)
        root.put("updatedAtMs", updatedAtMs)
        if (pinnedIsland != null) {
            root.put("pinnedIsland", encodeIsland(pinnedIsland))
        }
        val recents = JSONArray()
        recentIslands.take(MAX_RECENT_ISLANDS).forEach { island ->
            recents.put(encodeIsland(island))
        }
        root.put("recentIslands", recents)
        return root.toString()
    }

    fun toBoundedJsonString(): String {
        var current = this
        var json = current.toJsonString()
        while (json.toByteArray(Charsets.UTF_8).size > MAX_ENCODED_BYTES && current.recentIslands.isNotEmpty()) {
            current = current.copy(recentIslands = current.recentIslands.dropLast(1))
            json = current.toJsonString()
        }
        return json
    }

    companion object {
        const val CURRENT_SCHEMA_VERSION = 1
        const val MAX_ENCODED_BYTES = 64 * 1024
        const val MAX_RECENT_ISLANDS = 3
        const val MAX_METRICS_PER_ISLAND = 2
        const val MAX_QUICK_ACTIONS = 2

        fun fromJsonString(raw: String?): WidgetSnapshot? {
            if (raw.isNullOrBlank()) return null
            if (raw.toByteArray(Charsets.UTF_8).size > MAX_ENCODED_BYTES) return null
            return runCatching {
                val root = JSONObject(raw)
                val pinned = if (root.has("pinnedIsland") && !root.isNull("pinnedIsland")) {
                    decodeIsland(root.getJSONObject("pinnedIsland"))
                } else {
                    null
                }
                val recents = mutableListOf<WidgetIslandSummary>()
                val recentsJson = root.optJSONArray("recentIslands")
                if (recentsJson != null) {
                    for (i in 0 until minOf(recentsJson.length(), MAX_RECENT_ISLANDS)) {
                        recents.add(decodeIsland(recentsJson.getJSONObject(i)))
                    }
                }
                WidgetSnapshot(
                    schemaVersion = root.optInt("schemaVersion", CURRENT_SCHEMA_VERSION),
                    updatedAtMs = root.optLong("updatedAtMs", 0L),
                    pinnedIsland = pinned,
                    recentIslands = recents,
                )
            }.getOrNull()
        }

        private fun encodeIsland(item: WidgetIslandSummary): JSONObject {
            val obj = JSONObject()
            obj.put("id", item.id)
            obj.put("name", item.name)
            obj.put("pillText", item.pillText)
            val metricsArr = JSONArray()
            item.metrics.take(MAX_METRICS_PER_ISLAND).forEach { m ->
                metricsArr.put(
                    JSONObject().apply {
                        put("label", m.label)
                        put("value", m.value)
                        if (!m.subtitle.isNullOrBlank()) put("subtitle", m.subtitle)
                    },
                )
            }
            obj.put("metrics", metricsArr)
            item.progressRatio?.let { ratio ->
                val clamped = if (ratio.isFinite()) ratio.coerceIn(0f, 1f) else 0f
                obj.put("progressRatio", clamped.toDouble())
            }
            val actionsArr = JSONArray()
            item.quickActions.take(MAX_QUICK_ACTIONS).forEach { act ->
                actionsArr.put(
                    JSONObject().apply {
                        put("id", act.id)
                        put("label", act.label)
                        if (!act.actionId.isNullOrBlank()) put("actionId", act.actionId)
                    },
                )
            }
            obj.put("quickActions", actionsArr)
            return obj
        }

        private fun decodeIsland(obj: JSONObject): WidgetIslandSummary {
            val metrics = mutableListOf<WidgetMetricItem>()
            val metricsArr = obj.optJSONArray("metrics")
            if (metricsArr != null) {
                for (i in 0 until minOf(metricsArr.length(), MAX_METRICS_PER_ISLAND)) {
                    val m = metricsArr.getJSONObject(i)
                    metrics.add(
                        WidgetMetricItem(
                            label = m.optString("label"),
                            value = m.optString("value"),
                            subtitle = m.optString("subtitle").takeIf { it.isNotBlank() },
                        ),
                    )
                }
            }
            val actions = mutableListOf<WidgetQuickAction>()
            val actionsArr = obj.optJSONArray("quickActions")
            if (actionsArr != null) {
                for (i in 0 until minOf(actionsArr.length(), MAX_QUICK_ACTIONS)) {
                    val a = actionsArr.getJSONObject(i)
                    actions.add(
                        WidgetQuickAction(
                            id = a.optString("id"),
                            label = a.optString("label"),
                            actionId = a.optString("actionId").takeIf { it.isNotBlank() },
                        ),
                    )
                }
            }
            val progress = if (obj.has("progressRatio") && !obj.isNull("progressRatio")) {
                val raw = obj.optDouble("progressRatio", 0.0).toFloat()
                if (raw.isFinite()) raw.coerceIn(0f, 1f) else 0f
            } else {
                null
            }
            return WidgetIslandSummary(
                id = obj.optString("id"),
                name = obj.optString("name"),
                pillText = obj.optString("pillText"),
                metrics = metrics,
                progressRatio = progress,
                quickActions = actions,
            )
        }
    }
}

/**
 * Pure helper implementing the exact island reorder semantics of Rust `reorder_islands`:
 * requested existing IDs first, remaining items kept in their prior order.
 */
object IslandOrderHelper {
    fun <T> applyOrder(
        items: List<T>,
        orderedIds: List<String>,
        idSelector: (T) -> String,
    ): List<T> {
        val remaining = LinkedHashMap<String, T>(items.size)
        for (item in items) {
            remaining[idSelector(item)] = item
        }
        val result = ArrayList<T>(items.size)
        for (id in orderedIds) {
            val matched = remaining.remove(id)
            if (matched != null) {
                result.add(matched)
            }
        }
        for (item in items) {
            if (remaining.containsKey(idSelector(item))) {
                result.add(item)
            }
        }
        return result
    }

    fun moveToTop(orderedIds: List<String>, islandId: String): List<String> {
        val idx = orderedIds.indexOf(islandId)
        if (idx <= 0) return orderedIds
        return buildList(orderedIds.size) {
            add(islandId)
            orderedIds.forEachIndexed { i, id -> if (i != idx) add(id) }
        }
    }

    fun moveBy(orderedIds: List<String>, islandId: String, delta: Int): List<String> {
        val idx = orderedIds.indexOf(islandId)
        if (idx < 0) return orderedIds
        val target = (idx + delta).coerceIn(0, orderedIds.lastIndex)
        if (target == idx) return orderedIds
        val mutable = orderedIds.toMutableList()
        val moving = mutable.removeAt(idx)
        mutable.add(target, moving)
        return mutable
    }
}

object WidgetSnapshotStore {
    private const val PREFS_NAME = "holm_widget_snapshot"
    private const val KEY_SNAPSHOT_JSON = "snapshot_json"

    fun write(context: Context, snapshot: WidgetSnapshot) {
        val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        prefs.edit().putString(KEY_SNAPSHOT_JSON, snapshot.toBoundedJsonString()).apply()
    }

    fun read(context: Context): WidgetSnapshot? {
        val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        return WidgetSnapshot.fromJsonString(prefs.getString(KEY_SNAPSHOT_JSON, null))
    }
}
