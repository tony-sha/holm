package app.holm.quickcapture

import uniffi.holm_ffi.FfiHolmValue
import uniffi.holm_ffi.FfiIntentConfidence
import uniffi.holm_ffi.FfiLocalQaAnswer
import uniffi.holm_ffi.FfiQaBreakdownItem
import uniffi.holm_ffi.FfiTalkIntentResult
import uniffi.holm_ffi.FfiTalkMode

/**
 * Shared QuickCapture / Talk constants enforcing v0.4.0 & v0.5.0 UX invariants on Android.
 */
object QuickCaptureConstants {
    /** Unified undo toast / snackbar duration for quick-capture saves (4,000 ms). */
    const val UNDO_DURATION_MS: Long = 4_000L

    /** Unified undo toast / snackbar duration for deterministic layout tweaks (5,000 ms). */
    const val LAYOUT_UNDO_DURATION_MS: Long = 5_000L

    /** Live preview debounce interval while typing (IME-safe). */
    const val PREVIEW_DEBOUNCE_MS: Long = 120L

    /** Maximum characters accepted for quick-capture parsing. */
    const val MAX_INPUT_CHARS: Int = 1024

    /** Confidence threshold below which users are gently advised to review fields. */
    const val LOW_CONFIDENCE_THRESHOLD: Double = 0.65

    /** Talk intent confidence threshold below which dual-choice capsules appear instead of direct submit. */
    const val AMBIGUOUS_INTENT_THRESHOLD: Double = 0.62
}

enum class QuickCaptureSource {
    DETERMINISTIC,
    ON_DEVICE_AI,
    ;

    fun badgeTitle(isChinese: Boolean): String = when (this) {
        DETERMINISTIC -> if (isChinese) "离线秒析" else "Instant Offline"
        ON_DEVICE_AI -> if (isChinese) "本机智能" else "On-Device AI"
    }
}

data class QuickCaptureTokenMatch(
    val field: String,
    val matchedText: String,
    val unitHint: String? = null,
    val confidence: Double,
)

data class QuickCaptureDraft(
    val entity: String,
    val rawInput: String,
    val fields: Map<String, FfiHolmValue>,
    val fieldLabels: Map<String, String> = emptyMap(),
    val fieldLabelsEn: Map<String, String> = emptyMap(),
    val matchedTokens: List<QuickCaptureTokenMatch> = emptyList(),
    val confidence: Double,
    val missingRequired: List<String> = emptyList(),
    val warnings: List<String> = emptyList(),
    val source: QuickCaptureSource = QuickCaptureSource.DETERMINISTIC,
    val latencyUs: Long = 0L,
) {
    val isReadyToSave: Boolean
        get() = missingRequired.isEmpty() && fields.isNotEmpty()

    val isLowConfidence: Boolean
        get() = confidence < QuickCaptureConstants.LOW_CONFIDENCE_THRESHOLD
}

data class QuickCaptureValidationResult(
    val entity: String,
    val valid: Boolean,
    val sanitizedFields: Map<String, FfiHolmValue>,
    val fieldErrors: Map<String, String> = emptyMap(),
    val missingRequired: List<String> = emptyList(),
    val defaultedFields: List<String> = emptyList(),
)

data class QuickCaptureUndoRequest(
    val message: String,
    val actionLabel: String,
    val durationMs: Long = QuickCaptureConstants.UNDO_DURATION_MS,
) {
    companion object {
        fun saved(summary: String, isChinese: Boolean): QuickCaptureUndoRequest =
            QuickCaptureUndoRequest(
                message = if (isChinese) "已记录 · $summary" else "Saved · $summary",
                actionLabel = if (isChinese) "撤回" else "Undo",
                durationMs = QuickCaptureConstants.UNDO_DURATION_MS,
            )
    }
}

/**
 * Seam decoupling QuickCapture UI from UniFFI `HolmEngine` until Integrator regenerates
 * `holm_ffi.kt` with `parseQuickCapture` / `validateQuickCaptureDraft`.
 */
interface QuickCaptureEngine {
    fun parseQuickCapture(
        islandId: String,
        entity: String,
        inputText: String,
        nowMs: Long,
        tzOffsetSecs: Int,
    ): QuickCaptureDraft

    fun validateQuickCaptureDraft(
        islandId: String,
        entity: String,
        draftFields: Map<String, FfiHolmValue>,
        nowMs: Long,
        tzOffsetSecs: Int,
    ): QuickCaptureValidationResult
}

/**
 * Bilingual plain-language copy helper (zero forbidden engineering jargon).
 */
object QuickCaptureCopy {
    fun placeholder(isChinese: Boolean): String =
        if (isChinese) "快速记一笔，如：冰美式 32 元 或 跑步 5 公里"
        else "Quick log, e.g. Iced latte 120mg or Lunch $12"

    fun placeholder(
        islandName: String?,
        fieldKeys: Set<String>,
        isChinese: Boolean,
    ): String {
        val lowerKeys = fieldKeys.map { it.lowercase() }.toSet()
        val title = (islandName ?: "").lowercase()
        if ("mg" in lowerKeys || "caffeine_mg" in lowerKeys || "drink" in lowerKeys || "咖啡" in title || "caffeine" in title) {
            return if (isChinese) "快速记一笔，如：冰美式 120mg" else "Quick log, e.g. Iced latte 120mg"
        }
        if ("amount" in lowerKeys || "price" in lowerKeys || "cost" in lowerKeys || "记账" in title || "budget" in title || "ledger" in title) {
            return if (isChinese) "快速记一笔，如：午餐 38 元 餐饮" else "Quick log, e.g. Lunch $12 food"
        }
        if ("habit" in lowerKeys || "duration_min" in lowerKeys || "distance_km" in lowerKeys || "健身" in title || "习惯" in title || "habit" in title) {
            return if (isChinese) "快速记一笔，如：力量训练 30 分钟" else "Quick log, e.g. Strength training 30 min"
        }
        if ("pages" in lowerKeys || "book" in lowerKeys || "读书" in title || "reading" in title) {
            return if (isChinese) "快速记一笔，如：三体 40 页 5 分" else "Quick log, e.g. Dune 40 pages 5 stars"
        }
        val dynamicLabels = fieldKeys
            .filter { k ->
                val l = k.lowercase()
                !l.endsWith("_at") && l != "date" && l != "photo" && l != "cover" && l != "image"
            }
            .sorted()
            .take(3)
            .map { friendlyFieldLabel(it, isChinese) }
        if (dynamicLabels.isNotEmpty()) {
            val joined = dynamicLabels.joinToString(if (isChinese) "、" else ", ")
            return if (isChinese) "快速记一笔，如：$joined" else "Quick log, e.g. $joined"
        }
        return placeholder(isChinese)
    }

    fun friendlyFieldLabel(key: String, isChinese: Boolean): String = when (key.lowercase()) {
        "checked_at", "checkin_at" -> if (isChinese) "打卡时间" else "Check-in Time"
        "spent_at", "paid_at" -> if (isChinese) "消费时间" else "Spent At"
        "taken_at", "drank_at" -> if (isChinese) "饮用时间" else "Time"
        "logged_at", "recorded_at", "created_at", "updated_at", "date", "day" -> if (isChinese) "时间" else "Time"
        "duration_min", "duration_minutes", "minutes", "duration" -> if (isChinese) "时长(分钟)" else "Duration (min)"
        "amount", "price", "cost", "fee", "money", "total" -> if (isChinese) "金额" else "Amount"
        "mg", "caffeine_mg" -> if (isChinese) "咖啡因(mg)" else "Caffeine (mg)"
        "ml", "volume_ml", "size_ml" -> if (isChinese) "容量(ml)" else "Volume (ml)"
        "habit" -> if (isChinese) "习惯" else "Habit"
        "drink" -> if (isChinese) "饮品" else "Drink"
        "title", "item", "activity" -> if (isChinese) "标题" else "Title"
        "name" -> if (isChinese) "名称" else "Name"
        "category" -> if (isChinese) "分类" else "Category"
        "kind", "type" -> if (isChinese) "类型" else "Type"
        "status", "state" -> if (isChinese) "状态" else "Status"
        "rating", "stars" -> if (isChinese) "评分" else "Rating"
        "mood_score" -> if (isChinese) "心情分" else "Mood"
        "progress" -> if (isChinese) "进度" else "Progress"
        "pages", "page" -> if (isChinese) "页数" else "Pages"
        "distance_km", "km" -> if (isChinese) "距离(km)" else "Distance (km)"
        "note", "notes", "memo", "remark" -> if (isChinese) "备注" else "Note"
        else -> key.replace('_', ' ')
    }

    fun isDisplayableFieldValue(value: FfiHolmValue): Boolean = when (value) {
        is FfiHolmValue.Null -> false
        is FfiHolmValue.Text -> value.value.isNotBlank()
        else -> true
    }

    fun suggestAlternativeIslandId(
        input: String,
        currentIslandId: String,
        warnings: List<String>,
        islands: List<Pair<String, String>>,
    ): Pair<String, String>? {
        val lower = input.lowercase()
        val cues = listOf("火锅", "烧烤", "午饭", "午餐", "晚饭", "晚餐", "早饭", "早餐", "夜宵", "外卖", "元", "块", "¥", "$", "rmb", "cny", "usd", "lunch", "dinner", "hotpot", "spent", "paid")
        val isMoneyHint = cues.any { it in lower } || warnings.any { "餐饮" in it || "消费" in it }
        if (!isMoneyHint) return null
        return islands.firstOrNull { (id, name) ->
            id != currentIslandId && run {
                val hay = "$id $name".lowercase()
                "记账" in hay || "账本" in hay || "budget" in hay || "ledger" in hay || "expense" in hay
            }
        }
    }

    fun saveButton(isChinese: Boolean): String =
        if (isChinese) "记下" else "Save"

    fun clearDescription(isChinese: Boolean): String =
        if (isChinese) "清空输入" else "Clear input"

    fun missingHint(fields: List<String>, isChinese: Boolean): String {
        val joined = fields.joinToString(if (isChinese) "、" else ", ")
        return if (isChinese) "还差必填项：$joined" else "Still needs: $joined"
    }

    fun lowConfidenceHint(isChinese: Boolean): String =
        if (isChinese) "识别不太确定，建议确认后保存" else "Please double-check before saving"

    fun formatValue(value: FfiHolmValue, isChinese: Boolean): String = when (value) {
        is FfiHolmValue.Null -> ""
        is FfiHolmValue.Bool -> if (value.value) {
            if (isChinese) "是" else "Yes"
        } else {
            if (isChinese) "否" else "No"
        }
        is FfiHolmValue.Int -> value.value.toString()
        is FfiHolmValue.Float -> if (value.value % 1.0 == 0.0) {
            value.value.toLong().toString()
        } else {
            "%.1f".format(value.value)
        }
        is FfiHolmValue.Text -> value.value
        is FfiHolmValue.TimestampMs -> java.text.SimpleDateFormat(
            "MM-dd HH:mm",
            java.util.Locale.getDefault(),
        ).format(java.util.Date(value.value))
    }
}

/**
 * Refined engine seam exposing v0.5.0 Talk intent classification & local read-only QA
 * without breaking existing [QuickCaptureEngine] implementations.
 */
interface TalkEngine : QuickCaptureEngine {
    fun classifyTalkIntent(
        islandId: String,
        rawInput: String,
        lockedMode: FfiTalkMode?,
    ): FfiTalkIntentResult

    fun answerLocalDataQuestion(
        islandId: String,
        rawQuestion: String,
        nowMs: Long,
        tzOffsetSecs: Int,
    ): FfiLocalQaAnswer
}

/**
 * Strictly sanitized aggregate payload permitted to leave device only when the user
 * explicitly triggers "润色回答" / "Polish Answer".
 * Contains zero raw notes, record bodies, `_id`, or 64-hex attachment IDs.
 */
data class TalkPolishPayload(
    val metricSummary: String,
    val timeWindowLabel: String,
    val matchedCount: Int,
    val primaryValue: Double?,
    val unit: String?,
    val breakdown: List<FfiQaBreakdownItem>,
    val locale: String,
) {
    fun toJsonString(): String {
        val sb = StringBuilder("{")
        sb.append("\"breakdown\":[")
        breakdown.forEachIndexed { idx, item ->
            if (idx > 0) sb.append(',')
            sb.append("{\"count\":").append(item.count)
            sb.append(",\"label\":\"").append(escapeJson(item.label)).append('"')
            sb.append(",\"value\":").append(item.value).append('}')
        }
        sb.append("],\"locale\":\"").append(escapeJson(locale)).append('"')
        sb.append(",\"matched_count\":").append(matchedCount)
        sb.append(",\"metric_summary\":\"").append(escapeJson(metricSummary)).append('"')
        sb.append(",\"primary_value\":").append(primaryValue?.toString() ?: "null")
        sb.append(",\"time_window_label\":\"").append(escapeJson(timeWindowLabel)).append('"')
        if (unit != null) {
            sb.append(",\"unit\":\"").append(escapeJson(unit)).append('"')
        } else {
            sb.append(",\"unit\":null")
        }
        sb.append('}')
        return sb.toString()
    }

    companion object {
        fun sanitized(answer: FfiLocalQaAnswer, isChinese: Boolean): TalkPolishPayload {
            val safePrimary = answer.primaryValue?.takeIf { it.isFinite() }
            val safeUnit = answer.unit?.let { sanitizeToken(it) }
            val safeBreakdown = answer.breakdown.take(5).mapNotNull { item ->
                if (!item.value.isFinite()) return@mapNotNull null
                val label = sanitizeToken(item.label) ?: return@mapNotNull null
                FfiQaBreakdownItem(label = label, value = item.value, count = item.count)
            }
            return TalkPolishPayload(
                metricSummary = sanitizeToken(answer.sourceQuerySummary)
                    ?: if (isChinese) "本机统计" else "Local summary",
                timeWindowLabel = sanitizeToken(answer.timeWindowLabel)
                    ?: if (isChinese) "全部时间" else "All time",
                matchedCount = answer.matchedCount.toInt().coerceAtLeast(0),
                primaryValue = safePrimary,
                unit = safeUnit,
                breakdown = safeBreakdown,
                locale = if (isChinese) "zh-Hans" else "en",
            )
        }

        internal fun sanitizeToken(raw: String): String? {
            val cleaned = raw.replace('\n', ' ').replace('\r', ' ').trim()
            if (cleaned.isEmpty()) return null
            if ("_id" in cleaned || contains64HexToken(cleaned)) return null
            return cleaned.take(24)
        }

        private fun contains64HexToken(text: String): Boolean {
            var run = 0
            for (ch in text) {
                val isHex = (ch in '0'..'9') || (ch in 'a'..'f') || (ch in 'A'..'F')
                if (isHex) {
                    run += 1
                    if (run >= 64) return true
                } else {
                    run = 0
                }
            }
            return false
        }

        private fun escapeJson(s: String): String = buildString(s.length) {
            for (ch in s) {
                when (ch) {
                    '\\' -> append("\\\\")
                    '"' -> append("\\\"")
                    '\n' -> append("\\n")
                    '\r' -> append("\\r")
                    '\t' -> append("\\t")
                    else -> append(ch)
                }
            }
        }
    }
}

/** Pure guards for Talk mode locking and write safety (unit-testable). */
object TalkIntentGuards {
    fun blocksDirectWrite(result: FfiTalkIntentResult): Boolean {
        if (result.mode != FfiTalkMode.LOG) return true
        return !result.locked && result.confidence == FfiIntentConfidence.AMBIGUOUS
    }

    fun shouldShowAmbiguousChoices(result: FfiTalkIntentResult): Boolean =
        !result.locked && (
            result.confidence == FfiIntentConfidence.AMBIGUOUS ||
                result.score < QuickCaptureConstants.AMBIGUOUS_INTENT_THRESHOLD
            )

    fun toggledLock(current: FfiTalkMode?, tapped: FfiTalkMode): FfiTalkMode? =
        if (current == tapped) null else tapped

    /** Guards against committing a stale debounced LOG draft after input changed (e.g., to a question). */
    fun canCommitLogDraft(
        draftRawInput: String?,
        submittedText: String,
        latestIntent: FfiTalkIntentResult?,
    ): Boolean {
        val trimmed = submittedText.trim()
        if (trimmed.isEmpty() || draftRawInput?.trim() != trimmed) return false
        if (latestIntent != null && blocksDirectWrite(latestIntent)) return false
        return true
    }

    /** Fail-closed fallback when `classifyTalkIntent` throws: never returns `LOG` (P1-2). */
    fun safeFallbackIntentOnError(): FfiTalkIntentResult = FfiTalkIntentResult(
        mode = FfiTalkMode.ASK,
        confidence = FfiIntentConfidence.AMBIGUOUS,
        score = 0.0,
        reasonZh = "暂时无法识别意图，已安全暂停写入，请手动选择「记一笔」或「仅统计查询」。",
        reasonEn = "Could not confirm your intent right now — nothing was saved. Please pick Log or Ask.",
        locked = false,
    )
}

/** Plain-language bilingual UI copy for the unified Talk entry bar (zero technical jargon). */
object TalkCopy {
    fun chipTitle(mode: FfiTalkMode, isChinese: Boolean): String = when (mode) {
        FfiTalkMode.LOG -> if (isChinese) "记" else "Log"
        FfiTalkMode.ASK -> if (isChinese) "问" else "Ask"
        FfiTalkMode.SHAPE -> if (isChinese) "塑" else "Shape"
    }

    fun placeholder(
        lockedMode: FfiTalkMode?,
        islandName: String?,
        fieldKeys: Set<String>,
        isChinese: Boolean,
    ): String = when (lockedMode) {
        FfiTalkMode.ASK -> if (isChinese) "问问小岛，如：这个月餐饮花了多少？" else "Ask your island, e.g. Total food spending this month"
        FfiTalkMode.SHAPE -> if (isChinese) "调整小岛，如：加一个饼图或换成复古掌机主题" else "Shape this island, e.g. Add a pie chart"
        FfiTalkMode.LOG -> QuickCaptureCopy.placeholder(islandName, fieldKeys, isChinese)
        null -> if (isChinese) {
            "输入一句话：如“午饭牛肉面 38” / “本月餐饮花了多少” / “加一个饼图”"
        } else {
            "Say anything: \"Lunch 38\" / \"How much this month?\" / \"Add a pie chart\""
        }
    }

    fun submitTitle(mode: FfiTalkMode, isChinese: Boolean): String = when (mode) {
        FfiTalkMode.LOG -> QuickCaptureCopy.saveButton(isChinese)
        FfiTalkMode.ASK -> if (isChinese) "查统计" else "Ask"
        FfiTalkMode.SHAPE -> if (isChinese) "实时预览" else "Preview"
    }

    fun saveAsRecordChoice(isChinese: Boolean): String =
        if (isChinese) "作为记录保存" else "Save as Entry"

    fun queryOnlyChoice(isChinese: Boolean): String =
        if (isChinese) "仅查询统计" else "Query Only"

    fun localOnlyBadge(isChinese: Boolean): String =
        if (isChinese) "本机统计" else "Local Only"

    fun polishAnswerButton(isChinese: Boolean): String =
        if (isChinese) "润色回答" else "Polish Answer"

    fun instantPreviewBadge(isChinese: Boolean): String =
        if (isChinese) "0秒预览" else "Instant Preview"

    fun formatCleanNumber(value: Double): String {
        if (!value.isFinite()) return "0"
        return if (value % 1.0 == 0.0) {
            value.toLong().toString()
        } else {
            "%.1f".format(value)
        }
    }
}
