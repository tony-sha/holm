package app.holm.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class StarterIslandMigrationTest {

    private val starterPairs: List<Pair<String, String>> = SeedAssets.STARTER_ISLAND_IDS.map { id ->
        id to """{"id":"$id"}"""
    }

    @Test
    fun starterSeedCatalogHasExactNineIslandsInDesignOrder() {
        assertEquals(9, SeedAssets.STARTER_SEEDS.size)
        assertEquals(
            listOf(
                "decision_journal",
                "life_lab",
                "temp_rule_lab",
                "weekend_handoff",
                "object_afterlife",
                "user_manual",
                "caffeine_tracker",
                "daily_ledger",
                "habit_pulse",
            ),
            SeedAssets.STARTER_ISLAND_IDS,
        )
    }

    @Test
    fun freshInstallSeedsAllNineAndMarksSeeded() {
        val installed = mutableListOf<String>()
        var marked = false
        val result = StarterIslandMigrator.seedMissingStarterIslandsOnce(
            alreadySeeded = false,
            existingIslandIds = emptySet(),
            deletedTombstoneIds = emptySet(),
            starterSeeds = starterPairs,
            installSeed = { installed.add(it) },
            markSeeded = { marked = true },
        )
        assertTrue(marked)
        assertFalse(result.alreadySeeded)
        assertEquals(9, result.installedIslandIds.size)
        assertEquals(9, installed.size)
        assertTrue(result.skippedExistingIds.isEmpty())
        assertTrue(result.skippedDeletedIds.isEmpty())
    }

    @Test
    fun legacyThreeIslandUserKeepsExistingDataAndGetsMissingSix() {
        val installed = mutableListOf<String>()
        val legacyExisting = setOf("caffeine_tracker", "daily_ledger", "habit_pulse")
        val result = StarterIslandMigrator.seedMissingStarterIslandsOnce(
            alreadySeeded = false,
            existingIslandIds = legacyExisting,
            deletedTombstoneIds = emptySet(),
            starterSeeds = starterPairs,
            installSeed = { installed.add(it) },
            markSeeded = {},
        )
        assertEquals(6, result.installedIslandIds.size)
        assertEquals(3, result.skippedExistingIds.size)
        assertTrue(result.skippedExistingIds.containsAll(legacyExisting))
        assertFalse(result.installedIslandIds.any { it in legacyExisting })
    }

    @Test
    fun deletedStarterIslandNeverResurrectsOnUpgradeOrRestart() {
        val installedOnFirstRun = mutableListOf<String>()
        var seededMarker = false

        // Scenario A: deleted before v1.0.0 upgrade (tombstoned)
        val firstRun = StarterIslandMigrator.seedMissingStarterIslandsOnce(
            alreadySeeded = seededMarker,
            existingIslandIds = setOf("caffeine_tracker"),
            deletedTombstoneIds = setOf("habit_pulse"),
            starterSeeds = starterPairs,
            installSeed = { installedOnFirstRun.add(it) },
            markSeeded = { seededMarker = true },
        )
        assertTrue(seededMarker)
        assertEquals(listOf("habit_pulse"), firstRun.skippedDeletedIds)
        assertFalse(firstRun.installedIslandIds.contains("habit_pulse"))

        // Scenario B: user deletes "life_lab" later and restarts the app -> 0 resurrections
        val installedOnRestart = mutableListOf<String>()
        val restartRun = StarterIslandMigrator.seedMissingStarterIslandsOnce(
            alreadySeeded = seededMarker,
            existingIslandIds = setOf("caffeine_tracker"),
            deletedTombstoneIds = setOf("habit_pulse", "life_lab"),
            starterSeeds = starterPairs,
            installSeed = { installedOnRestart.add(it) },
            markSeeded = {},
        )
        assertTrue(restartRun.alreadySeeded)
        assertTrue(restartRun.installedIslandIds.isEmpty())
        assertTrue(installedOnRestart.isEmpty())
    }

    @Test
    fun secureKeyStorePersistsMigrationFlagsTombstonesAndLastActiveIsland() {
        val store = SecureKeyStore(InMemorySecretStore())
        assertFalse(store.isStarterIslandsSeeded())
        assertTrue(store.getDeletedStarterIslands().isEmpty())
        assertEquals(null, store.getLastActiveIslandId())

        store.markStarterIslandsSeeded()
        store.recordDeletedStarterIsland("habit_pulse")
        store.setLastActiveIslandId("decision_journal")

        assertTrue(store.isStarterIslandsSeeded())
        assertEquals(setOf("habit_pulse"), store.getDeletedStarterIslands())
        assertEquals("decision_journal", store.getLastActiveIslandId())

        val wsDefault = store.getWebSearchConfig()
        assertTrue("Web search defaults to enabled", wsDefault.enabled)
        assertEquals("public", wsDefault.provider)

        store.saveWebSearchConfig(WebSearchConfig(enabled = false, provider = "brave", customApiKey = "brv-123"))
        val wsReloaded = store.getWebSearchConfig()
        assertFalse(wsReloaded.enabled)
        assertEquals("brave", wsReloaded.provider)
        assertEquals("brv-123", wsReloaded.customApiKey)
    }

    @Test
    fun explicitRestoreRestoresOnlyMissingIslandsWithoutOverwritingExisting() {
        val installed = mutableListOf<String>()
        val restored = StarterIslandMigrator.restoreStarterIslands(
            existingIslandIds = setOf("decision_journal", "user_manual"),
            starterSeeds = starterPairs,
            installSeed = { installed.add(it) },
            markSeeded = {},
        )
        assertEquals(7, restored.size)
        assertFalse(restored.contains("decision_journal"))
        assertFalse(restored.contains("user_manual"))
    }
}
