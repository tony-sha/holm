package app.holm.network

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okhttp3.Credentials
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.util.concurrent.TimeUnit

data class RemoteBlobDescriptor(
    val name: String,
    val etag: String?,
)

/**
 * Minimal client-side WebDAV transport for encrypted `.holmblob` sync batches.
 * Supports listing, downloading, and uploading blobs without touching Rust network boundaries.
 */
class WebDavSyncClient(
    private val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(20, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .build(),
) {
    private fun authHeader(username: String, password: String): String? {
        if (username.isBlank() && password.isBlank()) return null
        return Credentials.basic(username, password)
    }

    private fun normalizedBaseUrl(baseUrl: String): String =
        if (baseUrl.endsWith('/')) baseUrl else "$baseUrl/"

    suspend fun listBlobs(
        baseUrl: String,
        username: String,
        password: String,
    ): List<RemoteBlobDescriptor> = withContext(Dispatchers.IO) {
        val url = normalizedBaseUrl(baseUrl)
        val reqBuilder = Request.Builder()
            .url(url)
            .method("PROPFIND", PROPFIND_BODY.toRequestBody(XML_MEDIA_TYPE))
            .header("Depth", "1")
        authHeader(username, password)?.let { reqBuilder.header("Authorization", it) }

        client.newCall(reqBuilder.build()).execute().use { resp ->
            if (!resp.isSuccessful && resp.code != 207) {
                throw IOException("WebDAV PROPFIND failed: HTTP ${resp.code}")
            }
            val xml = resp.body?.string().orEmpty()
            parseBlobNamesFromPropfind(xml)
        }
    }

    suspend fun downloadBlob(
        baseUrl: String,
        username: String,
        password: String,
        blobName: String,
    ): Pair<ByteArray, String?> = withContext(Dispatchers.IO) {
        val url = normalizedBaseUrl(baseUrl) + blobName
        val reqBuilder = Request.Builder().url(url).get()
        authHeader(username, password)?.let { reqBuilder.header("Authorization", it) }

        client.newCall(reqBuilder.build()).execute().use { resp ->
            if (!resp.isSuccessful) {
                throw IOException("WebDAV GET $blobName failed: HTTP ${resp.code}")
            }
            val bytes = resp.body?.bytes() ?: ByteArray(0)
            bytes to resp.header("ETag")
        }
    }

    suspend fun uploadBlob(
        baseUrl: String,
        username: String,
        password: String,
        blobName: String,
        bytes: ByteArray,
    ): Unit = withContext(Dispatchers.IO) {
        val url = normalizedBaseUrl(baseUrl) + blobName
        val reqBuilder = Request.Builder()
            .url(url)
            .put(bytes.toRequestBody(OCTET_STREAM))
        authHeader(username, password)?.let { reqBuilder.header("Authorization", it) }

        client.newCall(reqBuilder.build()).execute().use { resp ->
            if (!resp.isSuccessful) {
                throw IOException("WebDAV PUT $blobName failed: HTTP ${resp.code}")
            }
        }
    }

    companion object {
        private val XML_MEDIA_TYPE = "application/xml; charset=utf-8".toMediaType()
        private val OCTET_STREAM = "application/octet-stream".toMediaType()
        private const val PROPFIND_BODY = """<?xml version="1.0" encoding="utf-8" ?>
<d:propfind xmlns:d="DAV:"><d:prop><d:getetag/></d:prop></d:propfind>"""

        private val HREF_REGEX = Regex("""<[^:>]*:?href[^>]*>([^<]+)</[^:>]*:?href>""", RegexOption.IGNORE_CASE)

        fun parseBlobNamesFromPropfind(xml: String): List<RemoteBlobDescriptor> {
            val found = linkedSetOf<String>()
            HREF_REGEX.findAll(xml).forEach { match ->
                val raw = match.groupValues[1].trim()
                val name = raw.substringAfterLast('/').substringBefore('?')
                if (name.endsWith(".holmblob", ignoreCase = true)) {
                    found.add(name)
                }
            }
            return found.map { RemoteBlobDescriptor(name = it, etag = null) }
        }
    }
}
