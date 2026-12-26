package app.holm.core

import android.content.Context

object SeedAssets {
    /**
     * All 9 built-in starter islands in default `sort_order` (0..8) matching Design v2 §1.3.
     */
    val STARTER_SEEDS: List<String> = listOf(
        "decision_journal.json",
        "life_lab.json",
        "temp_rule_lab.json",
        "weekend_handoff.json",
        "object_afterlife.json",
        "user_manual.json",
        "caffeine_tracker.json",
        "daily_ledger.json",
        "habit_pulse.json",
    )

    val STARTER_ISLAND_IDS: List<String> = STARTER_SEEDS.map { it.removeSuffix(".json") }

    val CLASSIC_SEEDS: List<String> = listOf(
        "caffeine_tracker.json",
        "daily_ledger.json",
        "habit_pulse.json",
    )

    @Deprecated("Use STARTER_SEEDS instead", ReplaceWith("STARTER_SEEDS"))
    val FLAGSHIP_SEEDS: List<String> = listOf(
        "life_lab.json",
        "weekend_handoff.json",
        "decision_journal.json",
        "object_afterlife.json",
        "temp_rule_lab.json",
        "user_manual.json",
    )

    /** Kept as the 3 classic seeds to preserve backward compatibility with legacy 3-island tests. */
    val DEFAULT_SEEDS: List<String> = CLASSIC_SEEDS

    val ALL_SEEDS: List<String> = STARTER_SEEDS

    /** Loads all 9 starter islands as `(islandId, rawJson)` pairs in canonical order. */
    fun loadStarterSeeds(context: Context): List<Pair<String, String>> {
        return STARTER_SEEDS.mapNotNull { fileName ->
            val id = fileName.removeSuffix(".json")
            runCatching {
                context.assets.open("seeds/$fileName").bufferedReader().use { it.readText() }
            }.getOrNull()?.let { id to it }
        }
    }

    fun loadStarterSeedJsons(context: Context): List<String> =
        loadStarterSeeds(context).map { it.second }

    @Deprecated("Use loadStarterSeedJsons instead", ReplaceWith("loadStarterSeedJsons(context)"))
    fun loadFlagshipSeeds(context: Context): List<String> = loadSeeds(context, STARTER_SEEDS)

    fun loadAllSeeds(context: Context): List<String> = loadSeeds(context, DEFAULT_SEEDS)

    private fun loadSeeds(context: Context, names: List<String>): List<String> {
        return names.mapNotNull { fileName ->
            runCatching {
                context.assets.open("seeds/$fileName").bufferedReader().use { it.readText() }
            }.getOrNull()
        }
    }
}
