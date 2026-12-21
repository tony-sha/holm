package app.holm.quickcapture

import uniffi.holm_ffi.FfiHolmValue

/**
 * Shared WS-E constants enforcing v0.4.0 UX invariants on Android.
 */
object QuickCaptureConstants {
    /** Unified undo toast / snackbar duration for quick-capture saves (4,000 ms). */
    const val UNDO_DURATION_MS: Long = 4_000L

    /** Live preview debounce interval while typing (IME-safe). */
    const val PREVIEW_DEBOUNCE_MS: Long = 120L

    /** Maximum characters accepted for quick-capture parsing. */
    const val MAX_INPUT_CHARS: Int = 1024

    /** Confidence threshold below which users are gently advised to review fields. */
    const val LOW_CONFIDENCE_THRESHOLD: Double = 0.65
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
