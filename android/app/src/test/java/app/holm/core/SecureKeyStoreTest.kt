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
}
