package app.holm.core

import java.net.URI
import java.net.URLDecoder
import java.nio.charset.StandardCharsets

/**
 * Tiered blueprint distribution ceiling per docs/v0.3.0-design.md §7.2:
 * - Tier 1: `holm://gallery/<slug>?theme=<style>&accent=<accent>` (~60 B)
 * - Tier 2: `holm://blueprint?v=1&z=<base64url>` (<= 1,400 B)
 * - Tier 3: > 1,400 B must NOT be encoded as an unreadable dense QR code
 */
const val MAX_QR_BLUEPRINT_URI_BYTES = 1400

sealed interface HolmDeepLink {
    data class GalleryTemplate(
        val slug: String,
        val themeStyle: String?,
        val accent: String?,
    ) : HolmDeepLink

    data class BlueprintPayload(
        val version: String,
        val compressedBase64Url: String,
        val rawByteLength: Int,
        val exceedsQrLimit: Boolean,
    ) : HolmDeepLink

    data class OpenIsland(
        val islandId: String,
        val viewId: String?,
        val isQuickLog: Boolean = false,
        val quickNote: String? = null,
    ) : HolmDeepLink

    data class SyncPairing(
        val rawUri: String,
    ) : HolmDeepLink

    data class Unknown(val raw: String) : HolmDeepLink
}

object DeepLinkParser {
    private const val BLUEPRINT_CLIPBOARD_PREFIX = "holm-blueprint:"

    fun parse(rawInput: String): HolmDeepLink {
        val trimmed = rawInput.trim()
        if (trimmed.isEmpty()) return HolmDeepLink.Unknown(trimmed)

        if (trimmed.startsWith(BLUEPRINT_CLIPBOARD_PREFIX)) {
            val payload = trimmed.removePrefix(BLUEPRINT_CLIPBOARD_PREFIX).trim()
            return HolmDeepLink.BlueprintPayload(
                version = "1",
                compressedBase64Url = payload,
                rawByteLength = trimmed.toByteArray(StandardCharsets.UTF_8).size,
                exceedsQrLimit = trimmed.toByteArray(StandardCharsets.UTF_8).size > MAX_QR_BLUEPRINT_URI_BYTES,
            )
        }

        val uri = runCatching { URI(trimmed) }.getOrNull() ?: return HolmDeepLink.Unknown(trimmed)
        if (!"holm".equals(uri.scheme, ignoreCase = true)) {
            return HolmDeepLink.Unknown(trimmed)
        }

        val host = (uri.host ?: "").lowercase()
        val path = (uri.path ?: "").trim('/')
        val query = parseQuery(uri.rawQuery)

        return when (host) {
            "gallery" -> {
                if (path.isBlank() || path.contains('/')) {
                    HolmDeepLink.Unknown(trimmed)
                } else {
                    HolmDeepLink.GalleryTemplate(
                        slug = path,
                        themeStyle = query["theme"]?.takeIf { it.isNotBlank() },
                        accent = query["accent"]?.takeIf { it.isNotBlank() },
                    )
                }
            }
            "blueprint" -> {
                val z = query["z"].orEmpty()
                if (z.isBlank()) {
                    HolmDeepLink.Unknown(trimmed)
                } else {
                    val bytes = trimmed.toByteArray(StandardCharsets.UTF_8).size
                    HolmDeepLink.BlueprintPayload(
                        version = query["v"] ?: "1",
                        compressedBase64Url = z,
                        rawByteLength = bytes,
                        exceedsQrLimit = bytes > MAX_QR_BLUEPRINT_URI_BYTES,
                    )
                }
            }
            "island" -> {
                val segments = path.split('/').filter { it.isNotBlank() }
                when {
                    segments.size == 1 -> {
                        HolmDeepLink.OpenIsland(
                            islandId = segments[0],
                            viewId = query["view"]?.takeIf { it.isNotBlank() },
                        )
                    }
                    segments.size == 2 && segments[1] == "quick-log" -> {
                        HolmDeepLink.OpenIsland(
                            islandId = segments[0],
                            viewId = query["view"]?.takeIf { it.isNotBlank() },
                            isQuickLog = true,
                            quickNote = query["note"]?.takeIf { it.isNotBlank() },
                        )
                    }
                    else -> HolmDeepLink.Unknown(trimmed)
                }
            }
            "pair" -> {
                if (query["k"].isNullOrBlank()) {
                    HolmDeepLink.Unknown(trimmed)
                } else {
                    HolmDeepLink.SyncPairing(rawUri = trimmed)
                }
            }
            else -> HolmDeepLink.Unknown(trimmed)
        }
    }

    fun isQrEncodableBlueprint(uri: String): Boolean {
        val bytes = uri.toByteArray(StandardCharsets.UTF_8).size
        return bytes in 1..MAX_QR_BLUEPRINT_URI_BYTES
    }

    private fun parseQuery(rawQuery: String?): Map<String, String> {
        if (rawQuery.isNullOrBlank()) return emptyMap()
        val out = LinkedHashMap<String, String>()
        for (pair in rawQuery.split('&')) {
            if (pair.isBlank()) continue
            val eqIdx = pair.indexOf('=')
            val key = if (eqIdx >= 0) pair.substring(0, eqIdx) else pair
            val value = if (eqIdx >= 0) pair.substring(eqIdx + 1) else ""
            val decodedKey = URLDecoder.decode(key, StandardCharsets.UTF_8.name())
            val decodedVal = URLDecoder.decode(value, StandardCharsets.UTF_8.name())
            out[decodedKey] = decodedVal
        }
        return out
    }
}
