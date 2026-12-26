package app.holm.core

/**
 * Pure JVM-testable once-only lossless 9-island starter migration (Design v2 §1.3):
 * - Runs at most once per local install (`v1_starter_islands_seeded`).
 * - Never overwrites existing islands or user records.
 * - Skips any island already present OR previously deleted (tombstoned), so deleted
 *   starter islands never resurrect on upgrade or restart.
 * - Explicit user recovery (`restoreStarterIslands`) restores missing starter islands
 *   from 0-island empty state without overwriting existing data.
 */
object StarterIslandMigrator {
    const val SEEDED_META_KEY = "v1_starter_islands_seeded"

    data class MigrationResult(
        val installedIslandIds: List<String>,
        val skippedExistingIds: List<String>,
        val skippedDeletedIds: List<String>,
        val alreadySeeded: Boolean,
    )

    fun seedMissingStarterIslandsOnce(
        alreadySeeded: Boolean,
        existingIslandIds: Set<String>,
        deletedTombstoneIds: Set<String>,
        starterSeeds: List<Pair<String, String>>,
        installSeed: (seedJson: String) -> Unit,
        markSeeded: () -> Unit,
    ): MigrationResult {
        if (alreadySeeded) {
            return MigrationResult(
                installedIslandIds = emptyList(),
                skippedExistingIds = emptyList(),
                skippedDeletedIds = emptyList(),
                alreadySeeded = true,
            )
        }
        val installed = mutableListOf<String>()
        val skippedExisting = mutableListOf<String>()
        val skippedDeleted = mutableListOf<String>()

        for ((islandId, json) in starterSeeds) {
            when {
                islandId in existingIslandIds -> skippedExisting.add(islandId)
                islandId in deletedTombstoneIds -> skippedDeleted.add(islandId)
                else -> {
                    installSeed(json)
                    installed.add(islandId)
                }
            }
        }
        markSeeded()
        return MigrationResult(
            installedIslandIds = installed,
            skippedExistingIds = skippedExisting,
            skippedDeletedIds = skippedDeleted,
            alreadySeeded = false,
        )
    }

    /**
     * Explicit user-initiated recovery (e.g., tapping "恢复初始小岛" in 0-island empty state).
     * Restores every missing starter island without touching any existing island's data.
     */
    fun restoreStarterIslands(
        existingIslandIds: Set<String>,
        starterSeeds: List<Pair<String, String>>,
        installSeed: (seedJson: String) -> Unit,
        markSeeded: () -> Unit,
    ): List<String> {
        val installed = mutableListOf<String>()
        for ((islandId, json) in starterSeeds) {
            if (islandId !in existingIslandIds) {
                installSeed(json)
                installed.add(islandId)
            }
        }
        markSeeded()
        return installed
    }
}
