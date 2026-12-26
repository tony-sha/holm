package app.holm.agent

import app.holm.core.WebSearchConfig
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.net.URLEncoder
import java.nio.charset.StandardCharsets
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume

data class WebSearchSnippet(
    val title: String,
    val snippet: String,
    val url: String,
    val domain: String,
)

data class WebSearchOutcome(
    val ok: Boolean,
    val query: String,
    val snippets: List<WebSearchSnippet> = emptyList(),
    val offline: Boolean = false,
    val message: String? = null,
) {
    fun toToolPayloadJson(isChinese: Boolean): String {
        val root = JSONObject()
        root.put("ok", ok)
        root.put("query", query)
        if (offline) {
            root.put("offline", true)
            root.put(
                "message",
                message ?: if (isChinese) {
                    "当前无法联网，请基于已有信息回答或提示用户确认。"
                } else {
                    "Unable to reach the web right now. Answer from existing info or ask the user to confirm."
                },
            )
            return root.toString()
        }
        if (!ok) {
            root.put(
                "message",
                message ?: if (isChinese) {
                    "暂未查到相关公开结果，请基于已有信息回答。"
                } else {
                    "No public web results found. Answer from existing info."
                },
            )
            return root.toString()
        }
        val arr = JSONArray()
        var budget = AgentWebSearchClient.MAX_TOTAL_SNIPPET_CHARS
        for (item in snippets.take(AgentWebSearchClient.MAX_RESULTS)) {
            if (budget <= 0) break
            val cleanSnippet = item.snippet.take(budget.coerceAtMost(480))
            budget -= cleanSnippet.length
            arr.put(
                JSONObject()
                    .put("title", item.title.take(120))
                    .put("snippet", cleanSnippet)
                    .put("domain", item.domain.take(80))
                    .put("url", item.url.take(240)),
            )
        }
        root.put("results", arr)
        root.put("result_count", arr.length())
        return root.toString()
    }
}

/**
 * Abstraction for JVM-testable client-side web search execution.
 */
interface AgentWebSearchExecutor {
    suspend fun search(
        rawQuery: String,
        maxResults: Int = AgentWebSearchClient.MAX_RESULTS,
        config: WebSearchConfig = WebSearchConfig(),
        isChinese: Boolean = true,
    ): WebSearchOutcome
}

/**
 * Privacy-first on-device web search client (Design v2 §5):
 * - Runs strictly on Android via OkHttp (all 11 Rust core crates remain 0-network).
 * - Sanitizes every query before transmission (<= 120 chars, strips 64-hex IDs,
 *   emails, phone numbers, card-like digits; never attaches island data or memories).
 * - Defaults to keyless public DuckDuckGo HTML / Instant Answer with 6s timeout,
 *   plus optional Tavily or Brave API keys stored encrypted in `SecureKeyStore`.
 * - Degrades silently offline with structured JSON and zero red error boxes.
 */
class AgentWebSearchClient(
    private val baseClient: OkHttpClient = OkHttpClient(),
) : AgentWebSearchExecutor {

    override suspend fun search(
        rawQuery: String,
        maxResults: Int,
        config: WebSearchConfig,
        isChinese: Boolean,
    ): WebSearchOutcome = withContext(Dispatchers.IO) {
        val sanitized = sanitizeQuery(rawQuery)
        if (!config.enabled) {
            return@withContext WebSearchOutcome(
                ok = false,
                query = sanitized,
                offline = true,
                message = if (isChinese) {
                    "联网搜索已关闭，请基于已有信息回答或提示用户确认。"
                } else {
                    "Web search is turned off. Answer from existing info or ask the user to confirm."
                },
            )
        }
        if (sanitized.isBlank()) {
            return@withContext WebSearchOutcome(
                ok = false,
                query = "",
                offline = false,
                message = if (isChinese) "缺少可查询的关键词。" else "No searchable query terms.",
            )
        }
        val cappedMax = maxResults.coerceIn(1, MAX_RESULTS)
        val client = baseClient.newBuilder()
            .connectTimeout(TIMEOUT_SECONDS, TimeUnit.SECONDS)
            .readTimeout(TIMEOUT_SECONDS, TimeUnit.SECONDS)
            .writeTimeout(TIMEOUT_SECONDS, TimeUnit.SECONDS)
            .callTimeout(TIMEOUT_SECONDS + 2L, TimeUnit.SECONDS)
            .build()

        val provider = config.provider.lowercase()
        val apiKey = config.customApiKey.trim()
        try {
            val snippets = when {
                provider == "tavily" && apiKey.isNotEmpty() ->
                    searchTavily(client, sanitized, cappedMax, apiKey)
                provider == "brave" && apiKey.isNotEmpty() ->
                    searchBrave(client, sanitized, cappedMax, apiKey)
                else ->
                    searchDuckDuckGo(client, sanitized, cappedMax)
            }
            if (snippets.isEmpty()) {
                WebSearchOutcome(
                    ok = false,
                    query = sanitized,
                    snippets = emptyList(),
                    offline = false,
                    message = if (isChinese) "暂未找到相关公开结果。" else "No matching public results found.",
                )
            } else {
                WebSearchOutcome(
                    ok = true,
                    query = sanitized,
                    snippets = trimSnippetsToBudget(snippets, cappedMax, MAX_TOTAL_SNIPPET_CHARS),
                )
            }
        } catch (ce: CancellationException) {
            throw ce
        } catch (_: IOException) {
            WebSearchOutcome(
                ok = false,
                query = sanitized,
                offline = true,
                message = if (isChinese) {
                    "当前无法联网，请基于已有信息回答或提示用户确认。"
                } else {
                    "Unable to reach the web right now. Answer from existing info or ask the user to confirm."
                },
            )
        } catch (_: Throwable) {
            WebSearchOutcome(
                ok = false,
                query = sanitized,
                offline = true,
                message = if (isChinese) {
                    "当前无法联网，请基于已有信息回答或提示用户确认。"
                } else {
                    "Unable to reach the web right now. Answer from existing info or ask the user to confirm."
                },
            )
        }
    }

    private suspend fun searchDuckDuckGo(
        client: OkHttpClient,
        query: String,
        maxResults: Int,
    ): List<WebSearchSnippet> {
        val encoded = URLEncoder.encode(query, StandardCharsets.UTF_8.name())
        val htmlReq = Request.Builder()
            .url("https://html.duckduckgo.com/html/?q=$encoded")
            .header("User-Agent", "Mozilla/5.0 (Linux; Android 14) Holm/1.0")
            .header("Accept", "text/html")
            .get()
            .build()
        val htmlBody = try {
            executeCancellable(client, htmlReq)
        } catch (ce: CancellationException) {
            throw ce
        } catch (_: Throwable) {
            null
        }
        val htmlSnippets = if (!htmlBody.isNullOrBlank()) {
            parseDuckDuckGoHtml(htmlBody, maxResults)
        } else {
            emptyList()
        }
        if (htmlSnippets.isNotEmpty()) return htmlSnippets

        val apiReq = Request.Builder()
            .url("https://api.duckduckgo.com/?q=$encoded&format=json&no_html=1&skip_disambig=1")
            .header("User-Agent", "Holm/1.0")
            .header("Accept", "application/json")
            .get()
            .build()
        val jsonBody = executeCancellable(client, apiReq)
        return parseDuckDuckGoInstantAnswer(jsonBody, maxResults)
    }

    private suspend fun searchTavily(
        client: OkHttpClient,
        query: String,
        maxResults: Int,
        apiKey: String,
    ): List<WebSearchSnippet> {
        val payload = JSONObject()
            .put("api_key", apiKey)
            .put("query", query)
            .put("max_results", maxResults)
            .put("search_depth", "basic")
            .put("include_answer", true)
            .toString()
        val req = Request.Builder()
            .url("https://api.tavily.com/search")
            .post(payload.toRequestBody(JSON_MEDIA_TYPE))
            .build()
        val body = executeCancellable(client, req)
        return parseTavilyJson(body, maxResults)
    }

    private suspend fun searchBrave(
        client: OkHttpClient,
        query: String,
        maxResults: Int,
        apiKey: String,
    ): List<WebSearchSnippet> {
        val encoded = URLEncoder.encode(query, StandardCharsets.UTF_8.name())
        val req = Request.Builder()
            .url("https://api.search.brave.com/res/v1/web/search?q=$encoded&count=$maxResults")
            .header("Accept", "application/json")
            .header("X-Subscription-Token", apiKey)
            .get()
            .build()
        val body = executeCancellable(client, req)
        return parseBraveJson(body, maxResults)
    }

    private suspend fun executeCancellable(client: OkHttpClient, request: Request): String {
        val call = client.newCall(request)
        return suspendCancellableCoroutine { cont ->
            cont.invokeOnCancellation { call.cancel() }
            call.enqueue(object : okhttp3.Callback {
                override fun onFailure(call: okhttp3.Call, e: IOException) {
                    if (cont.isActive) {
                        cont.resumeWith(Result.failure(e))
                    }
                }

                override fun onResponse(call: okhttp3.Call, response: okhttp3.Response) {
                    response.use { resp ->
                        if (!resp.isSuccessful) {
                            if (cont.isActive) {
                                cont.resumeWith(Result.failure(IOException("HTTP ${resp.code}")))
                            }
                            return
                        }
                        val text = try {
                            resp.body?.string().orEmpty()
                        } catch (e: IOException) {
                            if (cont.isActive) cont.resumeWith(Result.failure(e))
                            return
                        }
                        if (cont.isActive) cont.resume(text)
                    }
                }
            })
        }
    }

    companion object {
        const val MAX_QUERY_CHARS = 120
        const val MAX_RESULTS = 5
        const val MAX_TOTAL_SNIPPET_CHARS = 2_400
        const val TIMEOUT_SECONDS = 6L

        private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()
        private val BEARER_TOKEN_REGEX = Regex("(?i)\\bBearer\\s+[A-Za-z0-9._\\-]+\\b")
        private val SK_KEY_REGEX = Regex("\\bsk-(?:proj-)?[A-Za-z0-9_\\-]{10,}\\b")
        private val PROVIDER_KEY_REGEX = Regex("\\b(?:tvly|BSA|AIza)[A-Za-z0-9_\\-]{10,}\\b")
        private val HEX_64_REGEX = Regex("\\b[a-fA-F0-9]{32,}\\b")
        private val EMAIL_REGEX = Regex("[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\\.[A-Za-z]{2,}")
        private val INTL_PHONE_REGEX = Regex("\\+\\d{1,3}[\\s\\-]?(?:\\d[\\s\\-]?){7,14}\\d")
        private val CARD_OR_LONG_NUM_REGEX = Regex("(?<!\\d)(?:\\d[\\s\\-]?){13,19}(?!\\d)")
        private val CN_PHONE_REGEX = Regex("(?<!\\d)1[3-9]\\d{9}(?!\\d)")
        private val PHONE_REGEX = Regex("(?:\\+?\\d{1,3}[\\s-]?)?(?:\\(?\\d{3,4}\\)?[\\s-]?){2}\\d{3,4}")
        private val SCRIPT_STYLE_REGEX = Regex("<(script|style|noscript)[^>]*>[\\s\\S]*?</\\1>", RegexOption.IGNORE_CASE)
        private val HTML_TAG_REGEX = Regex("<[^>]+>")
        private val WHITESPACE_REGEX = Regex("\\s+")
        private val DDG_RESULT_LINK_REGEX = Regex(
            "<a[^>]*class=\"[^\"]*result__a[^\"]*\"[^>]*href=\"([^\"]+)\"[^>]*>([\\s\\S]*?)</a>",
            RegexOption.IGNORE_CASE,
        )
        private val DDG_SNIPPET_REGEX = Regex(
            "<(?:a|div)[^>]*class=\"[^\"]*result__snippet[^\"]*\"[^>]*>([\\s\\S]*?)</(?:a|div)>",
            RegexOption.IGNORE_CASE,
        )

        /**
         * Compact OpenAI-compatible schema matching Design v2 §5.3 (+56 tokens, <= 212 chars).
         */
        const val WEB_SEARCH_TOOL_SCHEMA_JSON: String =
            """{"type":"function","function":{"name":"web_search","description":"Public web search","parameters":{"type":"object","properties":{"query":{"type":"string"},"max_results":{"type":"integer"}},"required":["query"]}}}"""

        const val WEB_SEARCH_COMPACT_SIG: String = "- web_search(query,max_results?)"

        /**
         * Keeps only the first line (dropping multi-line private notes), scrubs API keys/tokens,
         * 32+ hex hashes, emails, international phone numbers (before card numbers), card numbers,
         * and mainland phone numbers, then truncates to `<= 120` chars.
         */
        fun sanitizeQuery(raw: String): String {
            var s = raw.substringBefore('\n').substringBefore('\r').replace('\t', ' ')
            s = BEARER_TOKEN_REGEX.replace(s, " ")
            s = SK_KEY_REGEX.replace(s, " ")
            s = PROVIDER_KEY_REGEX.replace(s, " ")
            s = HEX_64_REGEX.replace(s, " ")
            s = EMAIL_REGEX.replace(s, " ")
            s = INTL_PHONE_REGEX.replace(s, " ")
            s = CARD_OR_LONG_NUM_REGEX.replace(s, " ")
            s = CN_PHONE_REGEX.replace(s, " ")
            s = PHONE_REGEX.replace(s, " ")
            s = WHITESPACE_REGEX.replace(s, " ").trim()
            return if (s.length > MAX_QUERY_CHARS) s.substring(0, MAX_QUERY_CHARS).trim() else s
        }

        /**
         * Injects the compact `web_search` schema into Rust's base tool array ONLY when enabled.
         * Never duplicates `web_search` if already present.
         */
        fun injectWebSearchToolSchema(baseToolsJson: String, enabled: Boolean): String {
            if (!enabled) return baseToolsJson
            val arr = runCatching { JSONArray(baseToolsJson) }.getOrNull() ?: return baseToolsJson
            for (i in 0 until arr.length()) {
                val fn = arr.optJSONObject(i)?.optJSONObject("function")
                if (fn?.optString("name") == "web_search") {
                    return baseToolsJson
                }
            }
            arr.put(JSONObject(WEB_SEARCH_TOOL_SCHEMA_JSON))
            return arr.toString()
        }

        fun appendCompactMenuIfEnabled(baseMenu: String, enabled: Boolean): String {
            if (!enabled || baseMenu.contains("web_search(")) return baseMenu
            return if (baseMenu.isBlank()) WEB_SEARCH_COMPACT_SIG else "$baseMenu\n$WEB_SEARCH_COMPACT_SIG"
        }

        /**
         * Heuristic determining whether a SmartFormFill user input likely mentions a new drink/food
         * nutrition fact or foreign currency exchange rate worth a sanitized lookup.
         */
        fun shouldEnrichSmartForm(userText: String): Boolean {
            val lower = userText.lowercase()
            if (lower.length < 3) return false
            val keywords = listOf(
                "咖啡因", "caffeine", "拿铁", "美式", "瑞幸", "星巴克", "霸王茶姬", "喜茶", "茶颜", "奶茶",
                "热量", "卡路里", "kcal", "calorie", "抹茶", "matcha", "latte", "americano", "cold brew",
                "usd", "eur", "jpy", "gbp", "hkd", "美元", "日元", "欧元", "英镑", "港币", "汇率", "$", "€", "£",
            )
            return keywords.any { lower.contains(it) }
        }

        fun buildSmartFormEnrichmentQuery(islandId: String, userText: String, isChinese: Boolean): String {
            val clean = sanitizeQuery(userText).take(60)
            if (clean.isBlank()) return ""
            return when (islandId) {
                "caffeine_tracker" -> sanitizeQuery(
                    if (isChinese) "$clean 咖啡因含量 mg" else "$clean caffeine mg",
                )
                "daily_ledger" -> sanitizeQuery(
                    if (isChinese) "$clean 汇率 人民币" else "$clean exchange rate",
                )
                else -> clean
            }
        }

        fun parseDuckDuckGoHtml(html: String, maxResults: Int = MAX_RESULTS): List<WebSearchSnippet> {
            val stripped = SCRIPT_STYLE_REGEX.replace(html, "")
            val links = DDG_RESULT_LINK_REGEX.findAll(stripped).toList()
            val snippets = DDG_SNIPPET_REGEX.findAll(stripped).toList()
            val out = mutableListOf<WebSearchSnippet>()
            for (i in links.indices) {
                if (out.size >= maxResults) break
                val rawHref = decodeHtmlEntities(links[i].groupValues[1])
                val url = unwrapDuckDuckGoRedirect(rawHref)
                val title = cleanHtmlText(links[i].groupValues[2])
                val snippet = snippets.getOrNull(i)?.let { cleanHtmlText(it.groupValues[1]) }.orEmpty()
                if (title.isBlank() && snippet.isBlank()) continue
                out.add(
                    WebSearchSnippet(
                        title = title.ifBlank { extractDomain(url) },
                        snippet = snippet.ifBlank { title },
                        url = url,
                        domain = extractDomain(url),
                    ),
                )
            }
            return trimSnippetsToBudget(out, maxResults, MAX_TOTAL_SNIPPET_CHARS)
        }

        fun parseDuckDuckGoInstantAnswer(rawJson: String, maxResults: Int = MAX_RESULTS): List<WebSearchSnippet> {
            val obj = runCatching { JSONObject(rawJson) }.getOrNull() ?: return emptyList()
            val out = mutableListOf<WebSearchSnippet>()
            val abstractText = obj.optString("AbstractText").trim()
            val abstractUrl = obj.optString("AbstractURL").trim()
            val heading = obj.optString("Heading").trim()
            if (abstractText.isNotBlank()) {
                out.add(
                    WebSearchSnippet(
                        title = heading.ifBlank { extractDomain(abstractUrl).ifBlank { "Summary" } },
                        snippet = abstractText,
                        url = abstractUrl,
                        domain = extractDomain(abstractUrl),
                    ),
                )
            }
            val answer = obj.optString("Answer").trim()
            if (answer.isNotBlank() && out.size < maxResults) {
                out.add(
                    WebSearchSnippet(
                        title = heading.ifBlank { "Instant Answer" },
                        snippet = answer,
                        url = abstractUrl,
                        domain = extractDomain(abstractUrl).ifBlank { "duckduckgo.com" },
                    ),
                )
            }
            val related = obj.optJSONArray("RelatedTopics")
            if (related != null) {
                for (i in 0 until related.length()) {
                    if (out.size >= maxResults) break
                    val item = related.optJSONObject(i) ?: continue
                    val text = item.optString("Text").trim()
                    val firstUrl = item.optString("FirstURL").trim()
                    if (text.isNotBlank()) {
                        out.add(
                            WebSearchSnippet(
                                title = text.substringBefore(" - ").take(80),
                                snippet = text,
                                url = firstUrl,
                                domain = extractDomain(firstUrl),
                            ),
                        )
                    }
                }
            }
            return trimSnippetsToBudget(out, maxResults, MAX_TOTAL_SNIPPET_CHARS)
        }

        fun parseTavilyJson(rawJson: String, maxResults: Int = MAX_RESULTS): List<WebSearchSnippet> {
            val obj = runCatching { JSONObject(rawJson) }.getOrNull() ?: return emptyList()
            val out = mutableListOf<WebSearchSnippet>()
            val answer = obj.optString("answer").trim()
            if (answer.isNotBlank()) {
                out.add(
                    WebSearchSnippet(
                        title = "Summary",
                        snippet = answer,
                        url = "",
                        domain = "tavily.com",
                    ),
                )
            }
            val arr = obj.optJSONArray("results") ?: return trimSnippetsToBudget(out, maxResults, MAX_TOTAL_SNIPPET_CHARS)
            for (i in 0 until arr.length()) {
                if (out.size >= maxResults) break
                val item = arr.optJSONObject(i) ?: continue
                val title = item.optString("title").trim()
                val content = item.optString("content").trim()
                val url = item.optString("url").trim()
                if (title.isBlank() && content.isBlank()) continue
                out.add(
                    WebSearchSnippet(
                        title = title.ifBlank { extractDomain(url) },
                        snippet = content.ifBlank { title },
                        url = url,
                        domain = extractDomain(url),
                    ),
                )
            }
            return trimSnippetsToBudget(out, maxResults, MAX_TOTAL_SNIPPET_CHARS)
        }

        fun parseBraveJson(rawJson: String, maxResults: Int = MAX_RESULTS): List<WebSearchSnippet> {
            val obj = runCatching { JSONObject(rawJson) }.getOrNull() ?: return emptyList()
            val arr = obj.optJSONObject("web")?.optJSONArray("results") ?: return emptyList()
            val out = mutableListOf<WebSearchSnippet>()
            for (i in 0 until arr.length()) {
                if (out.size >= maxResults) break
                val item = arr.optJSONObject(i) ?: continue
                val title = item.optString("title").trim()
                val desc = item.optString("description").trim()
                val url = item.optString("url").trim()
                if (title.isBlank() && desc.isBlank()) continue
                out.add(
                    WebSearchSnippet(
                        title = title.ifBlank { extractDomain(url) },
                        snippet = desc.ifBlank { title },
                        url = url,
                        domain = extractDomain(url),
                    ),
                )
            }
            return trimSnippetsToBudget(out, maxResults, MAX_TOTAL_SNIPPET_CHARS)
        }

        fun trimSnippetsToBudget(
            snippets: List<WebSearchSnippet>,
            maxResults: Int = MAX_RESULTS,
            maxTotalChars: Int = MAX_TOTAL_SNIPPET_CHARS,
        ): List<WebSearchSnippet> {
            val out = mutableListOf<WebSearchSnippet>()
            var remaining = maxTotalChars
            for (item in snippets.take(maxResults)) {
                if (remaining <= 0) break
                val trimmedSnippet = item.snippet.take(remaining.coerceAtMost(480))
                remaining -= trimmedSnippet.length
                out.add(item.copy(snippet = trimmedSnippet))
            }
            return out
        }

        fun extractDomain(url: String): String {
            val cleaned = url.trim()
            if (cleaned.isEmpty()) return ""
            val afterScheme = cleaned.substringAfter("://", cleaned)
            val host = afterScheme.substringBefore('/').substringBefore('?').removePrefix("www.")
            return host.lowercase()
        }

        private fun unwrapDuckDuckGoRedirect(href: String): String {
            val idx = href.indexOf("uddg=")
            if (idx < 0) {
                return if (href.startsWith("//")) "https:$href" else href
            }
            val encoded = href.substring(idx + 5).substringBefore('&')
            return runCatching {
                java.net.URLDecoder.decode(encoded, StandardCharsets.UTF_8.name())
            }.getOrDefault(href)
        }

        private fun cleanHtmlText(raw: String): String {
            val withoutTags = HTML_TAG_REGEX.replace(raw, " ")
            return WHITESPACE_REGEX.replace(decodeHtmlEntities(withoutTags), " ").trim()
        }

        private fun decodeHtmlEntities(raw: String): String = raw
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&apos;", "'")
            .replace("&nbsp;", " ")
    }
}

/** Alias supporting both `AgentWebSearchClient` (Design v2 §6.1) and `AgentWebSearchService`. */
typealias AgentWebSearchService = AgentWebSearchClient
