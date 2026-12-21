package app.holm.core

import android.content.Context

object SeedAssets {
    val DEFAULT_SEEDS = listOf(
        "caffeine_tracker.json",
        "daily_ledger.json",
        "habit_pulse.json",
    )

    fun loadAllSeeds(context: Context): List<String> {
        return DEFAULT_SEEDS.mapNotNull { fileName ->
            runCatching {
                context.assets.open("seeds/$fileName").bufferedReader().use { it.readText() }
            }.getOrNull()
        }
    }
}
