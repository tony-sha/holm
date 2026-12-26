package app.holm.core

import android.content.Context
import android.content.SharedPreferences
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import app.holm.network.ModelReasoningCapability
import app.holm.network.ReasoningCapabilitySupport
import org.json.JSONObject
import java.util.Base64
import java.util.UUID

/**
 * Abstraction for storing sensitive keys (BYOK API keys, E2EE sync master key, WebDAV password).
 * Backed by Android Keystore + EncryptedSharedPreferences in production, and a map in JVM tests.
 */
interface SecretStore {
    fun getString(key: String): String?
    fun putString(key: String, value: String?)
    fun remove(key: String)
}

class InMemorySecretStore : SecretStore {
    private val map = mutableMapOf<String, String>()

    override fun getString(key: String): String? = map[key]

    override fun putString(key: String, value: String?) {
        if (value == null) map.remove(key) else map[key] = value
    }

    override fun remove(key: String) {
        map.remove(key)
    }
}

class AndroidEncryptedSecretStore(context: Context) : SecretStore {
    private val prefs: SharedPreferences = run {
        val masterKey = MasterKey.Builder(context.applicationContext)
            .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
            .build()
        EncryptedSharedPreferences.create(
            context.applicationContext,
            PREFS_FILE,
            masterKey,
            EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
            EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM,
        )
    }

    override fun getString(key: String): String? = prefs.getString(key, null)

    override fun putString(key: String, value: String?) {
        prefs.edit().apply {
            if (value == null) remove(key) else putString(key, value)
        }.apply()
    }

    override fun remove(key: String) {
        prefs.edit().remove(key).apply()
    }

    companion object {
        private const val PREFS_FILE = "holm_encrypted_secrets"
    }
}

data class LlmConfig(
    val providerId: String = "openai",
    val baseUrl: String = "https://api.openai.com/v1",
    val modelId: String = "gpt-4o-mini",
    val protocolFamily: String = "OpenAiCompatible",
    val apiKey: String = "",
    val requiresApiKey: Boolean = true,
    val reasoningEffort: String? = null,
    val reasoningStyle: String? = null,
    val manualReasoningEffortOverride: String? = null,
    val reasoningBudgetMin: Int? = null,
    val reasoningBudgetMax: Int? = null,
) {
    val isConfigured: Boolean
        get() = baseUrl.isNotBlank() && modelId.isNotBlank() && (!requiresApiKey || apiKey.isNotBlank())

    /** Effective wire reasoning token sent on agent turns (`null` = provider default, omit field). */
    val effectiveReasoningEffort: String?
        get() = reasoningEffort?.trim()?.takeIf { it.isNotEmpty() }
            ?: manualReasoningEffortOverride?.trim()?.takeIf { it.isNotEmpty() }
}

data class WebDavConfig(
    val url: String = "",
    val username: String = "",
    val password: String = "",
    val includeGlobalPrefsV2: Boolean = false,
)

/**
 * Local-only client web search preferences (stored outside SQLite, never synced).
 * Enabled by default with keyless public search and strict query sanitization.
 */
data class WebSearchConfig(
    val enabled: Boolean = true,
    val provider: String = "public", // "public" | "tavily" | "brave"
    val customApiKey: String = "",
    val preferNativeModelSearch: Boolean = false,
)

class SecureKeyStore(private val store: SecretStore) {
    fun getOrCreateDeviceId(): String {
        val existing = store.getString(KEY_DEVICE_ID)
        if (!existing.isNullOrBlank()) return existing
        val generated = "android-" + UUID.randomUUID().toString().replace("-", "").take(16)
        store.putString(KEY_DEVICE_ID, generated)
        return generated
    }

    fun getLlmConfig(): LlmConfig {
        val providerId = store.getString(KEY_LLM_PROVIDER) ?: "openai"
        val baseUrl = store.getString(KEY_LLM_BASE_URL) ?: "https://api.openai.com/v1"
        val modelId = store.getString(KEY_LLM_MODEL_ID) ?: "gpt-4o-mini"
        val modelKey = reasoningModelKey(providerId, baseUrl, modelId)
        val effortMap = readStringMap(KEY_LLM_REASONING_MAP)
        val styleMap = readStringMap(KEY_LLM_REASONING_STYLE_MAP)
        val cachedCap = ModelReasoningCapability.fromJson(readStringMap(KEY_LLM_REASONING_CAPABILITY_CACHE)[modelKey])
        val storedEffort = effortMap[modelKey]?.takeIf { it.isNotBlank() }
        val storedStyle = styleMap[modelKey]?.takeIf { it.isNotBlank() }
        val capabilityConfigurable = cachedCap != null &&
            cachedCap.support != ReasoningCapabilitySupport.UNSUPPORTED_OR_OMITTED
        val resolvedEffort = when {
            cachedCap == null -> storedEffort
            capabilityConfigurable -> storedEffort?.takeIf { cachedCap.isSelectionValid(it) }
            else -> storedEffort?.takeIf { cachedCap.isSelectionValid(it) }
        }
        val resolvedStyle = when {
            resolvedEffort == null -> if (capabilityConfigurable) cachedCap!!.parameterStyle.wireName else storedStyle
            capabilityConfigurable -> cachedCap!!.parameterStyle.wireName
            else -> storedStyle
        }
        val manual = store.getString(KEY_LLM_MANUAL_REASONING_OVERRIDE)?.takeIf { it.isNotBlank() }
        val resolvedManual = if (capabilityConfigurable) null else manual
        return LlmConfig(
            providerId = providerId,
            baseUrl = baseUrl,
            modelId = modelId,
            protocolFamily = store.getString(KEY_LLM_PROTOCOL) ?: "OpenAiCompatible",
            apiKey = store.getString(KEY_LLM_API_KEY) ?: "",
            requiresApiKey = (store.getString(KEY_LLM_REQUIRES_KEY) ?: "true").toBoolean(),
            reasoningEffort = resolvedEffort,
            reasoningStyle = resolvedStyle,
            manualReasoningEffortOverride = resolvedManual,
            reasoningBudgetMin = cachedCap?.budgetMin,
            reasoningBudgetMax = cachedCap?.budgetMax,
        )
    }

    fun saveLlmConfig(config: LlmConfig) {
        val prevProvider = store.getString(KEY_LLM_PROVIDER)
        val prevBaseUrl = store.getString(KEY_LLM_BASE_URL)
        val prevModelId = store.getString(KEY_LLM_MODEL_ID)

        val nextProvider = config.providerId.trim()
        val nextBaseUrl = config.baseUrl.trim()
        val nextModelId = config.modelId.trim()
        val modelChanged = prevProvider != null && (
            prevProvider != nextProvider ||
                prevBaseUrl != nextBaseUrl ||
                prevModelId != nextModelId
            )

        store.putString(KEY_LLM_PROVIDER, nextProvider)
        store.putString(KEY_LLM_BASE_URL, nextBaseUrl)
        store.putString(KEY_LLM_MODEL_ID, nextModelId)
        store.putString(KEY_LLM_PROTOCOL, config.protocolFamily)
        store.putString(KEY_LLM_API_KEY, config.apiKey.trim())
        store.putString(KEY_LLM_REQUIRES_KEY, config.requiresApiKey.toString())

        val nextCap = ModelReasoningCapability.fromJson(
            getCachedReasoningCapabilityJson(nextProvider, nextBaseUrl, nextModelId),
        )
        val nextCapConfigurable = nextCap != null &&
            nextCap.support != ReasoningCapabilitySupport.UNSUPPORTED_OR_OMITTED
        val requestedEffort = config.reasoningEffort?.trim()?.takeIf { it.isNotEmpty() }
        val effectiveEffort = if (nextCap != null && requestedEffort != null && !nextCap.isSelectionValid(requestedEffort)) {
            null
        } else {
            requestedEffort
        }
        val effectiveStyle = if (effectiveEffort == null) {
            null
        } else if (nextCapConfigurable) {
            nextCap!!.parameterStyle.wireName
        } else {
            config.reasoningStyle
        }
        val effectiveManual = if (modelChanged || nextCapConfigurable) {
            null
        } else {
            config.manualReasoningEffortOverride?.trim()?.takeIf { it.isNotEmpty() }
        }
        store.putString(KEY_LLM_MANUAL_REASONING_OVERRIDE, effectiveManual)

        setReasoningEffortForModel(
            providerId = nextProvider,
            baseUrl = nextBaseUrl,
            modelId = nextModelId,
            effort = effectiveEffort,
            style = effectiveStyle,
        )
    }

    fun getReasoningEffortForModel(
        providerId: String,
        baseUrl: String,
        modelId: String,
    ): String? {
        val key = reasoningModelKey(providerId, baseUrl, modelId)
        return readStringMap(KEY_LLM_REASONING_MAP)[key]?.takeIf { it.isNotBlank() }
    }

    fun getReasoningStyleForModel(
        providerId: String,
        baseUrl: String,
        modelId: String,
    ): String? {
        val key = reasoningModelKey(providerId, baseUrl, modelId)
        return readStringMap(KEY_LLM_REASONING_STYLE_MAP)[key]?.takeIf { it.isNotBlank() }
    }

    fun setReasoningEffortForModel(
        providerId: String,
        baseUrl: String,
        modelId: String,
        effort: String?,
        style: String? = null,
    ) {
        val key = reasoningModelKey(providerId, baseUrl, modelId)
        val effortMap = readStringMap(KEY_LLM_REASONING_MAP).toMutableMap()
        val cleanEffort = effort?.trim()?.takeIf { it.isNotEmpty() }
        if (cleanEffort == null) {
            effortMap.remove(key)
        } else {
            effortMap[key] = cleanEffort
        }
        writeStringMap(KEY_LLM_REASONING_MAP, effortMap)

        val styleMap = readStringMap(KEY_LLM_REASONING_STYLE_MAP).toMutableMap()
        val cleanStyle = style?.trim()?.takeIf { it.isNotEmpty() }
        if (cleanEffort == null || cleanStyle == null) {
            if (cleanEffort == null) styleMap.remove(key)
        } else {
            styleMap[key] = cleanStyle
        }
        writeStringMap(KEY_LLM_REASONING_STYLE_MAP, styleMap)
    }

    fun resetActiveReasoningEffortToDefault() {
        val current = getLlmConfig()
        setReasoningEffortForModel(
            providerId = current.providerId,
            baseUrl = current.baseUrl,
            modelId = current.modelId,
            effort = null,
            style = null,
        )
        store.remove(KEY_LLM_MANUAL_REASONING_OVERRIDE)
    }

    fun getCachedReasoningCapabilityJson(
        providerId: String,
        baseUrl: String,
        modelId: String,
    ): String? {
        val key = reasoningModelKey(providerId, baseUrl, modelId)
        return readStringMap(KEY_LLM_REASONING_CAPABILITY_CACHE)[key]?.takeIf { it.isNotBlank() }
    }

    fun saveCachedReasoningCapabilityJson(
        providerId: String,
        baseUrl: String,
        modelId: String,
        capabilityJson: String?,
    ) {
        val key = reasoningModelKey(providerId, baseUrl, modelId)
        val map = readStringMap(KEY_LLM_REASONING_CAPABILITY_CACHE).toMutableMap()
        if (capabilityJson.isNullOrBlank()) {
            map.remove(key)
        } else {
            map[key] = capabilityJson
        }
        writeStringMap(KEY_LLM_REASONING_CAPABILITY_CACHE, map)
    }

    private fun readStringMap(prefKey: String): Map<String, String> {
        val raw = store.getString(prefKey).orEmpty()
        if (raw.isBlank()) return emptyMap()
        val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return emptyMap()
        val out = LinkedHashMap<String, String>()
        val keys = obj.keys()
        while (keys.hasNext()) {
            val k = keys.next()
            val v = obj.optString(k)
            if (v.isNotBlank()) out[k] = v
        }
        return out
    }

    private fun writeStringMap(prefKey: String, map: Map<String, String>) {
        if (map.isEmpty()) {
            store.remove(prefKey)
            return
        }
        val obj = JSONObject()
        for ((k, v) in map) {
            obj.put(k, v)
        }
        store.putString(prefKey, obj.toString())
    }

    fun getSyncMasterKey(): ByteArray? {
        val encoded = store.getString(KEY_SYNC_MASTER_KEY) ?: return null
        return runCatching { Base64.getDecoder().decode(encoded) }.getOrNull()
    }

    fun saveSyncMasterKey(keyBytes: ByteArray) {
        val encoded = Base64.getEncoder().encodeToString(keyBytes)
        store.putString(KEY_SYNC_MASTER_KEY, encoded)
    }

    fun clearSyncMasterKey() {
        store.remove(KEY_SYNC_MASTER_KEY)
    }

    fun getWebDavConfig(): WebDavConfig {
        return WebDavConfig(
            url = store.getString(KEY_WEBDAV_URL) ?: "",
            username = store.getString(KEY_WEBDAV_USER) ?: "",
            password = store.getString(KEY_WEBDAV_PASS) ?: "",
            includeGlobalPrefsV2 = (store.getString(KEY_SYNC_V2_PREFS) ?: "false").toBoolean(),
        )
    }

    fun saveWebDavConfig(config: WebDavConfig) {
        store.putString(KEY_WEBDAV_URL, config.url.trim())
        store.putString(KEY_WEBDAV_USER, config.username.trim())
        store.putString(KEY_WEBDAV_PASS, config.password)
        store.putString(KEY_SYNC_V2_PREFS, config.includeGlobalPrefsV2.toString())
    }

    fun getGlobalThemeJson(): String? = store.getString(KEY_GLOBAL_THEME)

    fun saveGlobalThemeJson(json: String) {
        store.putString(KEY_GLOBAL_THEME, json)
    }

    fun getIslandThemeJson(islandId: String): String? =
        store.getString("$KEY_ISLAND_THEME_PREFIX$islandId")

    fun saveIslandThemeJson(islandId: String, json: String?) {
        store.putString("$KEY_ISLAND_THEME_PREFIX$islandId", json)
    }

    fun getRemindersEnabled(): Boolean =
        (store.getString(KEY_REMINDERS_ENABLED) ?: "false").toBoolean()

    fun setRemindersEnabled(enabled: Boolean) {
        store.putString(KEY_REMINDERS_ENABLED, enabled.toString())
    }

    fun getQuietHours(): Pair<Int, Int> {
        val start = store.getString(KEY_QUIET_START_MIN)?.toIntOrNull() ?: (22 * 60)
        val end = store.getString(KEY_QUIET_END_MIN)?.toIntOrNull() ?: (8 * 60)
        return start to end
    }

    fun setQuietHours(startMin: Int, endMin: Int) {
        store.putString(KEY_QUIET_START_MIN, startMin.coerceIn(0, 1439).toString())
        store.putString(KEY_QUIET_END_MIN, endMin.coerceIn(0, 1439).toString())
    }

    fun getWebSearchConfig(): WebSearchConfig {
        return WebSearchConfig(
            enabled = (store.getString(KEY_WEB_SEARCH_ENABLED) ?: "true").toBoolean(),
            provider = store.getString(KEY_WEB_SEARCH_PROVIDER) ?: "public",
            customApiKey = store.getString(KEY_WEB_SEARCH_API_KEY) ?: "",
            preferNativeModelSearch = (store.getString(KEY_WEB_SEARCH_PREFER_NATIVE) ?: "false").toBoolean(),
        )
    }

    fun saveWebSearchConfig(config: WebSearchConfig) {
        store.putString(KEY_WEB_SEARCH_ENABLED, config.enabled.toString())
        store.putString(KEY_WEB_SEARCH_PROVIDER, config.provider.trim().ifBlank { "public" })
        store.putString(KEY_WEB_SEARCH_API_KEY, config.customApiKey.trim())
        store.putString(KEY_WEB_SEARCH_PREFER_NATIVE, config.preferNativeModelSearch.toString())
    }

    fun getLastActiveIslandId(): String? =
        store.getString(KEY_LAST_ACTIVE_ISLAND_ID)?.takeIf { it.isNotBlank() }

    fun setLastActiveIslandId(islandId: String?) {
        store.putString(KEY_LAST_ACTIVE_ISLAND_ID, islandId?.takeIf { it.isNotBlank() })
    }

    fun isStarterIslandsSeeded(): Boolean =
        store.getString(KEY_STARTER_ISLANDS_SEEDED) == "1"

    fun markStarterIslandsSeeded() {
        store.putString(KEY_STARTER_ISLANDS_SEEDED, "1")
    }

    fun getDeletedStarterIslands(): Set<String> {
        val raw = store.getString(KEY_DELETED_STARTER_ISLANDS).orEmpty()
        if (raw.isBlank()) return emptySet()
        return raw.split(',').map { it.trim() }.filter { it.isNotEmpty() }.toSet()
    }

    fun recordDeletedStarterIsland(islandId: String) {
        val trimmed = islandId.trim()
        if (trimmed.isEmpty()) return
        val next = getDeletedStarterIslands() + trimmed
        store.putString(KEY_DELETED_STARTER_ISLANDS, next.sorted().joinToString(","))
    }

    companion object {
        private const val KEY_DEVICE_ID = "device_id"
        private const val KEY_LLM_PROVIDER = "llm_provider_id"
        private const val KEY_LLM_BASE_URL = "llm_base_url"
        private const val KEY_LLM_MODEL_ID = "llm_model_id"
        private const val KEY_LLM_PROTOCOL = "llm_protocol_family"
        private const val KEY_LLM_API_KEY = "llm_api_key"
        private const val KEY_LLM_REQUIRES_KEY = "llm_requires_api_key"
        private const val KEY_LLM_REASONING_MAP = "llm_reasoning_effort_by_model_json"
        private const val KEY_LLM_REASONING_STYLE_MAP = "llm_reasoning_style_by_model_json"
        private const val KEY_LLM_MANUAL_REASONING_OVERRIDE = "llm_manual_reasoning_effort_override"
        private const val KEY_LLM_REASONING_CAPABILITY_CACHE = "llm_reasoning_capability_cache_json"
        private const val KEY_SYNC_MASTER_KEY = "sync_master_key_b64"

        fun reasoningModelKey(providerId: String, baseUrl: String, modelId: String): String =
            "${providerId.trim()}|${baseUrl.trim().trimEnd('/')}|${modelId.trim()}"
        private const val KEY_WEBDAV_URL = "sync_webdav_url"
        private const val KEY_WEBDAV_USER = "sync_webdav_user"
        private const val KEY_WEBDAV_PASS = "sync_webdav_pass"
        private const val KEY_SYNC_V2_PREFS = "sync_include_global_prefs_v2"
        private const val KEY_GLOBAL_THEME = "global_theme_spec"
        private const val KEY_ISLAND_THEME_PREFIX = "island_theme_spec_"
        private const val KEY_REMINDERS_ENABLED = "reminders_enabled"
        private const val KEY_QUIET_START_MIN = "reminders_quiet_start_min"
        private const val KEY_QUIET_END_MIN = "reminders_quiet_end_min"
        private const val KEY_WEB_SEARCH_ENABLED = "web_search_enabled"
        private const val KEY_WEB_SEARCH_PROVIDER = "web_search_provider"
        private const val KEY_WEB_SEARCH_API_KEY = "web_search_api_key"
        private const val KEY_WEB_SEARCH_PREFER_NATIVE = "web_search_prefer_native"
        private const val KEY_LAST_ACTIVE_ISLAND_ID = "last_active_island_id"
        private const val KEY_STARTER_ISLANDS_SEEDED = "v1_starter_islands_seeded"
        private const val KEY_DELETED_STARTER_ISLANDS = "deleted_starter_islands"
    }
}
