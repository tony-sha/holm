package app.holm.core

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SecureKeyStoreTest {
    @Test
    fun persistsDeviceIdAndSecrets() {
        val store = SecureKeyStore(InMemorySecretStore())
        val id1 = store.getOrCreateDeviceId()
        val id2 = store.getOrCreateDeviceId()
        assertEquals(id1, id2)
        assertTrue(id1.startsWith("android-"))

        val llm = LlmConfig(
            providerId = "ollama",
            baseUrl = "http://127.0.0.1:11434/v1",
            modelId = "qwen2.5:7b",
            protocolFamily = "OpenAiCompatible",
            apiKey = "",
            requiresApiKey = false,
        )
        store.saveLlmConfig(llm)
        assertEquals(llm, store.getLlmConfig())
        assertTrue(store.getLlmConfig().isConfigured)

        val keyBytes = ByteArray(32) { it.toByte() }
        store.saveSyncMasterKey(keyBytes)
        assertArrayEquals(keyBytes, store.getSyncMasterKey())

        store.saveIslandThemeJson("caffeine", """{"style":"bento_glass"}""")
        assertEquals("""{"style":"bento_glass"}""", store.getIslandThemeJson("caffeine"))
        store.saveIslandThemeJson("caffeine", null)
        assertNull(store.getIslandThemeJson("caffeine"))

        val dav = WebDavConfig("https://dav.example.com/holm/", "alice", "secret", includeGlobalPrefsV2 = true)
        store.saveWebDavConfig(dav)
        assertEquals(dav, store.getWebDavConfig())
    }

    @Test
    fun reasoningEffortIsStoredPerModelAndResetsWhenModelChanges() {
        val store = SecureKeyStore(InMemorySecretStore())
        val modelA = LlmConfig(
            providerId = "openai",
            baseUrl = "https://api.example.com/v1",
            modelId = "model-a",
            protocolFamily = "OpenAiCompatible",
            apiKey = "sk-test",
            requiresApiKey = true,
            reasoningEffort = "high",
            reasoningStyle = "openai_reasoning_effort",
            manualReasoningEffortOverride = "high",
        )
        store.saveLlmConfig(modelA)
        assertEquals("high", store.getLlmConfig().reasoningEffort)
        assertEquals("openai_reasoning_effort", store.getLlmConfig().reasoningStyle)
        assertEquals("high", store.getLlmConfig().manualReasoningEffortOverride)

        // Per-model isolation: another model's selection must not leak across keys.
        store.setReasoningEffortForModel(
            providerId = "openai",
            baseUrl = "https://api.example.com/v1",
            modelId = "model-b",
            effort = "low",
            style = "openai_reasoning_effort",
        )
        assertEquals(
            "low",
            store.getReasoningEffortForModel("openai", "https://api.example.com/v1", "model-b"),
        )
        assertEquals(
            "high",
            store.getReasoningEffortForModel("openai", "https://api.example.com/v1", "model-a"),
        )

        // Switching active model drops the manual override and reads that model's own entry.
        store.saveLlmConfig(modelA.copy(modelId = "model-b", reasoningEffort = "low"))
        val switched = store.getLlmConfig()
        assertEquals("model-b", switched.modelId)
        assertEquals("low", switched.reasoningEffort)
        assertNull(switched.manualReasoningEffortOverride)

        // HTTP 400/422 fallback reset clears only the active model and preserves the other model.
        store.resetActiveReasoningEffortToDefault()
        assertNull(store.getLlmConfig().reasoningEffort)
        assertNull(store.getLlmConfig().manualReasoningEffortOverride)
        assertEquals(
            "high",
            store.getReasoningEffortForModel("openai", "https://api.example.com/v1", "model-a"),
        )
    }

    @Test
    fun discoveredReasoningCapabilityCacheIsPerModelAndRemovable() {
        val store = SecureKeyStore(InMemorySecretStore())
        val capJson = """{"support":"explicit_levels","available_levels":["low","high"],"default_level":"high","parameter_style":"openai_reasoning_effort"}"""
        store.saveCachedReasoningCapabilityJson("openai", "https://api.example.com/v1", "model-a", capJson)
        store.saveCachedReasoningCapabilityJson("gemini", "https://generativelanguage.googleapis.com/v1beta", "model-g", """{"support":"boolean_toggle","parameter_style":"gemini_thinking_budget"}""")

        assertEquals(capJson, store.getCachedReasoningCapabilityJson("openai", "https://api.example.com/v1", "model-a"))
        assertTrue(
            store.getCachedReasoningCapabilityJson("gemini", "https://generativelanguage.googleapis.com/v1beta", "model-g")
                ?.contains("boolean_toggle") == true,
        )
        assertNull(store.getCachedReasoningCapabilityJson("openai", "https://api.example.com/v1", "model-b"))

        store.saveCachedReasoningCapabilityJson("openai", "https://api.example.com/v1", "model-a", null)
        assertNull(store.getCachedReasoningCapabilityJson("openai", "https://api.example.com/v1", "model-a"))
    }
}
