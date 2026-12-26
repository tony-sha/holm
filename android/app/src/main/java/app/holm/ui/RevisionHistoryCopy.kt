package app.holm.ui

import java.text.DateFormat
import java.util.Date
import java.util.Locale

/**
 * Display-only presenter for immutable revision summaries and timestamps.
 *
 * Android parity mirror of `RevisionHistoryCopy` in HolmKit. Stored summaries
 * may be machine-oriented (`agent_loop`, `init`, `Rollback to <ULID> (...)`,
 * `更新主题为 cyber_telemetry`); this mapper only produces localized,
 * human-facing copy for the timeline. It never rewrites stored history or
 * migrates the database. Unknown raw tokens collapse to a safe generic label
 * so ids, ULIDs and English engineering jargon never reach the UI.
 *
 * Pure JVM/Kotlin (no Android framework dependencies) so the rules are covered
 * by plain unit tests.
 */
object RevisionHistoryCopy {
    /** Coarse classification of a stored `createdAt` value. */
    enum class TimestampKind { BUILT_IN, VALID }

    fun timestampKind(createdAtMs: Long): TimestampKind =
        if (createdAtMs > 0L) TimestampKind.VALID else TimestampKind.BUILT_IN

    /** Safe label for a non-positive / invalid timestamp (never a 1970 date). */
    fun builtInTimestampLabel(isEnglish: Boolean): String =
        if (isEnglish) "Built-in version" else "内置版本"

    /** Human-facing timestamp text; zero/invalid epochs become a safe label. */
    fun timestampText(
        createdAtMs: Long,
        isEnglish: Boolean,
        locale: Locale = Locale.getDefault(),
    ): String {
        if (timestampKind(createdAtMs) != TimestampKind.VALID) {
            return builtInTimestampLabel(isEnglish)
        }
        val format = DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT, locale)
        return format.format(Date(createdAtMs))
    }

    /** Generic fallback for empty or unrecognized engineering summaries. */
    fun genericSummary(isEnglish: Boolean): String =
        if (isEnglish) "Version update" else "版本更新"

    /** Localized rollback action label for a schema revision number. */
    fun rollbackActionLabel(schemaRev: Long, isEnglish: Boolean): String =
        if (isEnglish) "Roll back to v$schemaRev" else "回滚至 v$schemaRev"

    /** Accessibility label built from mapped copy so raw summaries never leak. */
    fun rollbackAccessibilityLabel(
        summary: String?,
        schemaRev: Long,
        isEnglish: Boolean,
    ): String {
        val mapped = summarize(summary, isEnglish)
        return if (isEnglish) {
            "Roll back to version $schemaRev: $mapped"
        } else {
            "回滚到版本 v$schemaRev：$mapped"
        }
    }

    /** Maps a stored `revisions.summary` value to localized user-facing copy. */
    fun summarize(raw: String?, isEnglish: Boolean): String {
        val trimmed = raw?.trim()?.trim('\u3000') ?: ""
        if (trimmed.isEmpty()) return genericSummary(isEnglish)

        // 1. Rollback producer: "Rollback to <ULID> (<original summary>)".
        if (trimmed.lowercase(Locale.ROOT).startsWith("rollback to ")) {
            return if (isEnglish) "Rolled back to an earlier version" else "已回滚至历史版本"
        }

        // 2. Raw source tags used directly as initial revision summaries.
        when (trimmed.lowercase(Locale.ROOT)) {
            "agent_loop" -> return if (isEnglish) "Created by the assistant" else "AI 助手创建"
            "init" -> return if (isEnglish) "Initial version" else "初始版本"
            "seed" -> return if (isEnglish) "Starter version" else "内置种子版本"
        }

        // 3. Explicit theme-change sentence carrying a raw style id.
        themeChangeSentence(trimmed, isEnglish)?.let { return it }

        // 4. Localize known snake_case theme ids embedded in natural copy.
        val localized = localizeKnownThemeTokens(trimmed, isEnglish)

        // 5. Pure engineering identifier / bare ULID with no natural copy.
        if (isRawEngineeringText(localized)) return genericSummary(isEnglish)

        return localized
    }

    // MARK: - Private

    private data class ThemeName(val raw: String, val zh: String, val en: String)

    // Mirrors HolmThemeStyle in the Apple design system (12 shipped themes).
    private val themes: List<ThemeName> = listOf(
        ThemeName("native", "原生极简", "Native Minimal"),
        ThemeName("editorial_paper", "纸墨志", "Editorial Paper"),
        ThemeName("swiss_brutal", "波普野兽派", "Swiss Brutal"),
        ThemeName("cyber_telemetry", "暗夜遥测", "Cyber Telemetry"),
        ThemeName("bento_glass", "柔光玻璃", "Bento Glass"),
        ThemeName("eink_mono", "墨水屏", "E-Ink Mono"),
        ThemeName("washi_journal", "和纸手账", "Washi Journal"),
        ThemeName("retro_arcade", "复古掌机", "Retro Arcade"),
        ThemeName("film_studio", "胶片暗房", "Film Studio"),
        ThemeName("botanical_zen", "森系茶室", "Botanical Zen"),
        ThemeName("blueprint_arch", "建筑蓝图", "Blueprint Arch"),
        ThemeName("warm_clay", "温润陶瓷", "Warm Clay"),
    )

    private val themeSentenceRegex = Regex(
        """^(?:更新主题为|切换主题为|Updated theme to|Switched theme to)\s*([A-Za-z0-9_]+)\s*[。.]?$""",
    )
    private val ulidRegex = Regex("[0-9A-HJKMNP-TV-Z]{26}")
    private val snakeRegex = Regex("^[A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)+$")
    private val punctuatedSnakeRegex = Regex(
        """^[A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)+(?:\s*[vV]?\d+)?$""",
    )

    private fun themeChangeSentence(text: String, isEnglish: Boolean): String? {
        val match = themeSentenceRegex.find(text) ?: return null
        val token = match.groupValues[1]
        val style = themes.firstOrNull { it.raw == token }
        if (style == null) {
            // Unknown style id: do not leak the raw token.
            return if (isEnglish) "Theme updated" else "更新主题"
        }
        val name = if (isEnglish) style.en else style.zh
        return if (isEnglish) "Switched theme to “$name”" else "更新主题为「$name」"
    }

    /// Replaces known snake_case theme ids anywhere in natural copy with the
    /// localized display name. The bare `native` id is only replaced inside the
    /// explicit theme sentence (handled above) to avoid hitting English prose.
    private fun localizeKnownThemeTokens(text: String, isEnglish: Boolean): String {
        var result = text
        themes.filter { it.raw.contains("_") }.forEach { style ->
            val name = if (isEnglish) style.en else style.zh
            result = result.replace(style.raw, name)
        }
        return result
    }

    /** True when [text] is dominated by machine tokens and has no CJK chars. */
    private fun isRawEngineeringText(text: String): Boolean {
        if (containsCjk(text)) return false
        if (ulidRegex.containsMatchIn(text)) return true
        if (snakeRegex.matches(text)) return true
        val stripped = text.trim(*"()[]{}（）【】 \t\r\n。.,;:".toCharArray())
        if (punctuatedSnakeRegex.matches(stripped)) return true
        return false
    }

    private fun containsCjk(text: String): Boolean =
        text.any { ch ->
            val cp = ch.code
            (cp in 0x4E00..0x9FFF) || (cp in 0x3400..0x4DBF)
        }
}
