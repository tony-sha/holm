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
