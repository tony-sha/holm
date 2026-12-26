package app.holm.primitives

import org.json.JSONObject
import uniffi.holm_ffi.FfiFieldInputRole
import uniffi.holm_ffi.FfiFieldInputStyle
import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFormMode
import uniffi.holm_ffi.FfiHolmValue
import java.util.Calendar
import java.util.Locale
import java.util.TimeZone

enum class FormFieldProvenance {
    DEFAULT,
    MANUAL,
    EXTRACTED,
    ESTIMATED;

    companion object {
        fun fromWire(value: String?): FormFieldProvenance = when (value?.lowercase()) {
            "default" -> DEFAULT
            "estimated" -> ESTIMATED
            "extracted" -> EXTRACTED
            else -> MANUAL
        }
    }
}

data class SmartFormQuickAdjustment(
    val field: String,
    val label: String,
    val value: FfiHolmValue,
)

data class SmartFormFillOutcome(
    val fields: Map<String, FfiHolmValue>,
    val sources: Map<String, FormFieldProvenance>,
    val estimationNotes: Map<String, String>,
    val quickAdjustments: List<SmartFormQuickAdjustment>,
    val diagnostics: List<String>,
    val isOfflineFallback: Boolean,
)

data class SmartFormUndoSnapshot(
    val previousDraft: Map<String, FfiHolmValue>,
    val previousSources: Map<String, FormFieldProvenance>,
    val previousNotes: Map<String, String>,
    val previousAdjustments: List<SmartFormQuickAdjustment>,
)

data class FormFieldSpec(
    val field: String,
    val fieldType: FfiFieldType?,
    val label: String,
    val required: Boolean,
    val min: Double?,
    val max: Double?,
    val enumValues: List<String>?,
)

sealed interface FormValidationResult {
    data class Valid(val payload: Map<String, FfiHolmValue>) : FormValidationResult
    data class Invalid(val errors: Map<String, String>) : FormValidationResult
}

/**
 * Pure Kotlin form draft & validation helpers:
 * - Backfills initial values and defaults for untouched Enum / Timestamp / Bool fields.
 * - Rejects missing required fields and invalid numbers with explicit non-silent field errors.
 */
object HolmFormHelpers {
    private val MEDIA_FIELD_HINTS: Set<String> = setOf(
        "attachment_id", "attachment", "photo_id", "photo",
        "image_id", "image", "cover_id", "cover",
        "media_id", "media", "picture", "picture_id",
        "图片", "照片", "附件", "封面",
    )

    fun stripSystemFields(
        payload: Map<String, FfiHolmValue>,
        systemFields: Collection<String>,
    ): Map<String, FfiHolmValue> {
        if (systemFields.isEmpty()) return payload
        val sysSet = systemFields.toSet()
        val filtered = LinkedHashMap<String, FfiHolmValue>(payload.size)
        for ((k, v) in payload) {
            if (k !in sysSet) {
                filtered[k] = v
            }
        }
        return filtered
    }

    /**
     * Builds initial form draft together with field provenance tags (`FormFieldProvenance.DEFAULT`
     * for schema defaults and implicit Enum / Timestamp / Bool fallbacks; `FormFieldProvenance.MANUAL`
     * for pre-populated edit-mode record values). Never includes `form.systemFields`.
     */
    fun buildInitialFormDraftWithSources(
        form: FfiFlatNodeKind.Form,
        fields: List<FormFieldSpec>,
        nowMs: Long,
    ): Pair<Map<String, FfiHolmValue>, Map<String, FormFieldProvenance>> {
        val sysSet = form.systemFields.toSet()
        val draft = LinkedHashMap<String, FfiHolmValue>()
        val sources = LinkedHashMap<String, FormFieldProvenance>()

        for ((k, v) in form.fieldDefaults) {
            if (k in sysSet) continue
            draft[k] = v
            if (v != FfiHolmValue.Null) {
                sources[k] = FormFieldProvenance.DEFAULT
            }
        }
        for ((k, v) in form.initialValues) {
            if (k in sysSet) continue
            draft[k] = v
            if (isNonEmptyValue(v)) {
                sources[k] = if (form.mode == FfiFormMode.EDIT) {
                    FormFieldProvenance.MANUAL
                } else {
                    FormFieldProvenance.DEFAULT
                }
            }
        }

        for (spec in fields) {
            if (spec.field in sysSet) continue
            val current = draft[spec.field]
            if (current != null && current != FfiHolmValue.Null) continue
            when (spec.fieldType) {
                FfiFieldType.ENUM -> {
                    val first = spec.enumValues?.firstOrNull()
                    if (first != null && spec.required) {
                        draft[spec.field] = FfiHolmValue.Text(first)
                        sources[spec.field] = FormFieldProvenance.DEFAULT
                    }
                }
                FfiFieldType.TIMESTAMP -> {
                    draft[spec.field] = FfiHolmValue.TimestampMs(nowMs)
                    sources[spec.field] = FormFieldProvenance.DEFAULT
                }
                FfiFieldType.BOOL -> {
                    draft[spec.field] = FfiHolmValue.Bool(false)
                    sources[spec.field] = FormFieldProvenance.DEFAULT
                }
                else -> Unit
            }
        }
        return draft to sources
    }

    fun buildInitialFormDraft(
        form: FfiFlatNodeKind.Form,
        fields: List<FormFieldSpec>,
        nowMs: Long,
    ): Map<String, FfiHolmValue> = buildInitialFormDraftWithSources(form, fields, nowMs).first

    /**
     * Filters a form draft down to user-edited / AI-filled non-empty values, excluding
     * `FormFieldProvenance.DEFAULT` and `systemFields` so Rust `smart_form` can overwrite
     * untouched default enums (e.g. `"餐饮"` -> `"交通"`, `"rhythm"` -> `"communication"`).
     */
    fun visibleNonDefaultValues(
        draft: Map<String, FfiHolmValue>,
        sources: Map<String, FormFieldProvenance>,
        systemFields: Collection<String> = emptyList(),
    ): Map<String, FfiHolmValue> {
        val sysSet = systemFields.toSet()
        val out = LinkedHashMap<String, FfiHolmValue>()
        for ((k, v) in draft) {
            if (k in sysSet) continue
            if (!isNonEmptyValue(v)) continue
            if (sources[k] == FormFieldProvenance.DEFAULT) continue
            out[k] = v
        }
        return out
    }

    private fun isAmountLikeField(spec: FormFieldSpec): Boolean {
        val f = spec.field.lowercase(Locale.ROOT)
        val l = spec.label.lowercase(Locale.ROOT)
        return f.contains("amount") || f.contains("price") || f.contains("cost") || f.contains("money") ||
            l.contains("金额") || l.contains("价格") || l.contains("花费") || l.contains("amount")
    }

    private fun requiredMessage(spec: FormFieldSpec, isChinese: Boolean): String =
        if (isChinese) "请填写${spec.label}" else "${spec.label} is required"

    private fun invalidNumberMessage(spec: FormFieldSpec, isChinese: Boolean): String =
        if (isAmountLikeField(spec)) {
            if (isChinese) "请输入有效数字金额，例如 28.5" else "Enter a valid amount, e.g. 28.5"
        } else {
            if (isChinese) "${spec.label}需要填写有效数字" else "${spec.label} must be a valid number"
        }

    fun validateNumericTextLive(
        spec: FormFieldSpec,
        rawText: String,
        isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
    ): String? {
        val trimmed = rawText.trim()
        if (trimmed.isEmpty()) return null
        val parsed = trimmed.toDoubleOrNull()
        if (parsed == null || !parsed.isFinite()) {
            return invalidNumberMessage(spec, isChinese)
        }
        if (isAmountLikeField(spec) && parsed <= 0.0) {
            return if (isChinese) "金额需要大于 0，例如 28.5" else "Amount must be greater than 0, e.g. 28.5"
        }
        if (spec.min != null && parsed < spec.min) {
            return if (isChinese) "${spec.label}不能小于 ${formatBound(spec.min)}" else "${spec.label} must be >= ${formatBound(spec.min)}"
        }
        if (spec.max != null && parsed > spec.max) {
            return if (isChinese) "${spec.label}不能大于 ${formatBound(spec.max)}" else "${spec.label} must be <= ${formatBound(spec.max)}"
        }
        return null
    }

    fun coerceDraftEntry(
        spec: FormFieldSpec,
        raw: FfiHolmValue?,
        nowMs: Long,
        isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
    ): Pair<FfiHolmValue?, String?> {
        if (raw == null || raw == FfiHolmValue.Null) {
            return when (spec.fieldType) {
                FfiFieldType.BOOL -> FfiHolmValue.Bool(false) to null
                FfiFieldType.TIMESTAMP -> if (spec.required) FfiHolmValue.TimestampMs(nowMs) to null else null to null
                FfiFieldType.ENUM -> {
                    val fallback = spec.enumValues?.firstOrNull()
                    if (spec.required && fallback != null) FfiHolmValue.Text(fallback) to null
                    else if (spec.required) null to requiredMessage(spec, isChinese)
                    else null to null
                }
                else -> if (spec.required) null to requiredMessage(spec, isChinese) else null to null
            }
        }

        return when (spec.fieldType) {
            FfiFieldType.NUMBER -> {
                val number = when (raw) {
                    is FfiHolmValue.Int -> raw.value.toDouble()
                    is FfiHolmValue.Float -> raw.value
                    is FfiHolmValue.Text -> {
                        val trimmed = raw.value.trim()
                        if (trimmed.isEmpty()) {
                            return if (spec.required) null to requiredMessage(spec, isChinese) else null to null
                        }
                        trimmed.toDoubleOrNull()
                            ?: return null to invalidNumberMessage(spec, isChinese)
                    }
                    else -> return null to invalidNumberMessage(spec, isChinese)
                }
                if (!number.isFinite()) {
                    return null to invalidNumberMessage(spec, isChinese)
                }
                if (isAmountLikeField(spec) && number <= 0.0) {
                    return null to if (isChinese) "金额需要大于 0，例如 28.5" else "Amount must be greater than 0, e.g. 28.5"
                }
                if (spec.min != null && number < spec.min) {
                    return null to if (isChinese) {
                        "${spec.label}不能小于 ${formatBound(spec.min)}"
                    } else {
                        "${spec.label} must be >= ${formatBound(spec.min)}"
                    }
                }
                if (spec.max != null && number > spec.max) {
                    return null to if (isChinese) {
                        "${spec.label}不能大于 ${formatBound(spec.max)}"
                    } else {
                        "${spec.label} must be <= ${formatBound(spec.max)}"
                    }
                }
                val value = if (number % 1.0 == 0.0 && number in Long.MIN_VALUE.toDouble()..Long.MAX_VALUE.toDouble()) {
                    FfiHolmValue.Int(number.toLong())
                } else {
                    FfiHolmValue.Float(number)
                }
                value to null
            }
            FfiFieldType.TEXT -> {
                val text = valueAsText(raw).trim()
                if (spec.required && text.isEmpty()) {
                    null to requiredMessage(spec, isChinese)
                } else {
                    FfiHolmValue.Text(text) to null
                }
            }
            FfiFieldType.ENUM -> {
                val text = valueAsText(raw).trim()
                if (text.isEmpty()) {
                    val fallback = spec.enumValues?.firstOrNull()
                    if (spec.required && fallback != null) FfiHolmValue.Text(fallback) to null
                    else if (spec.required) null to requiredMessage(spec, isChinese)
                    else null to null
                } else if (spec.enumValues != null && spec.enumValues.isNotEmpty() && text !in spec.enumValues) {
                    null to if (isChinese) "${spec.label}选项无效" else "${spec.label} has invalid option '$text'"
                } else {
                    FfiHolmValue.Text(text) to null
                }
            }
            FfiFieldType.BOOL -> {
                val boolVal = when (raw) {
                    is FfiHolmValue.Bool -> raw.value
                    is FfiHolmValue.Text -> raw.value.equals("true", ignoreCase = true)
                    else -> false
                }
                FfiHolmValue.Bool(boolVal) to null
            }
            FfiFieldType.TIMESTAMP -> {
                val ts = when (raw) {
                    is FfiHolmValue.TimestampMs -> raw.value
                    is FfiHolmValue.Int -> raw.value
                    else -> nowMs
                }
                FfiHolmValue.TimestampMs(ts) to null
            }
            null -> raw to null
        }
    }

    fun validateFormDraft(
        draft: Map<String, FfiHolmValue>,
        form: FfiFlatNodeKind.Form,
        fields: List<FormFieldSpec>,
        nowMs: Long,
        isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
    ): FormValidationResult {
        val sysSet = form.systemFields.toSet()
        val payload = LinkedHashMap<String, FfiHolmValue>()
        val errors = LinkedHashMap<String, String>()

        // Start from defaults + initial values so untouched fields never vanish,
        // while strictly stripping engine-managed system fields (Item 99 A10.3).
        for ((k, v) in form.fieldDefaults) {
            if (k !in sysSet) payload[k] = v
        }
        for ((k, v) in form.initialValues) {
            if (k !in sysSet) payload[k] = v
        }
        for ((k, v) in draft) {
            if (k !in sysSet) payload[k] = v
        }

        for (spec in fields) {
            if (spec.field in sysSet) continue
            val (coerced, error) = coerceDraftEntry(spec, draft[spec.field] ?: payload[spec.field], nowMs, isChinese)
            if (error != null) {
                errors[spec.field] = error
            } else if (coerced != null) {
                payload[spec.field] = coerced
            }
        }

        return if (errors.isNotEmpty()) {
            FormValidationResult.Invalid(errors)
        } else {
            FormValidationResult.Valid(stripSystemFields(payload, form.systemFields))
        }
    }

    /**
     * Validates an inline `ActionChips.custom_form` (`QuickActionBar`) draft:
     * - Strips `form.systemFields`
     * - Validates syntax & min/max bounds on non-blank numbers
     * - Omits blank fields so action-level deterministic expressions (e.g.
     *   `if(len(coalesce(form.drink, '')) > 0, form.drink, '自定义饮品')` or
     *   `coalesce(form.duration_min, 30)`) and `Validate` steps run accurately in Rust.
     */
    fun validateQuickCustomDraft(
        draft: Map<String, FfiHolmValue>,
        form: FfiFlatNodeKind.Form,
        fields: List<FormFieldSpec>,
        nowMs: Long,
        isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
    ): FormValidationResult {
        val sysSet = form.systemFields.toSet()
        val payload = LinkedHashMap<String, FfiHolmValue>()
        val errors = LinkedHashMap<String, String>()

        for (spec in fields) {
            if (spec.field in sysSet) continue
            val raw = draft[spec.field]
            val rawText = valueAsText(raw).trim()
            if (raw == null || raw == FfiHolmValue.Null || (raw is FfiHolmValue.Text && rawText.isEmpty())) {
                continue
            }
            val nonRequiredSpec = spec.copy(required = false)
            val (coerced, error) = coerceDraftEntry(nonRequiredSpec, raw, nowMs, isChinese)
            if (error != null) {
                errors[spec.field] = error
            } else if (coerced != null) {
                payload[spec.field] = coerced
            }
        }

        return if (errors.isNotEmpty()) {
            FormValidationResult.Invalid(errors)
        } else {
            FormValidationResult.Valid(stripSystemFields(payload, form.systemFields))
        }
    }

    fun valueAsText(value: FfiHolmValue?): String = when (value) {
        null, FfiHolmValue.Null -> ""
        is FfiHolmValue.Text -> value.value
        is FfiHolmValue.Int -> value.value.toString()
        is FfiHolmValue.Float -> if (value.value % 1.0 == 0.0) value.value.toLong().toString() else value.value.toString()
        is FfiHolmValue.Bool -> value.value.toString()
        is FfiHolmValue.TimestampMs -> value.value.toString()
    }

    fun isNonEmptyValue(value: FfiHolmValue?): Boolean = when (value) {
        null, FfiHolmValue.Null -> false
        is FfiHolmValue.Text -> value.value.isNotBlank()
        else -> true
    }

    fun draftToJson(draft: Map<String, FfiHolmValue>): String {
        val obj = JSONObject()
        for ((k, v) in draft) {
            when (v) {
                is FfiHolmValue.Text -> if (v.value.isNotBlank()) obj.put(k, v.value)
                is FfiHolmValue.Int -> obj.put(k, v.value)
                is FfiHolmValue.Float -> if (v.value.isFinite()) obj.put(k, v.value)
                is FfiHolmValue.Bool -> obj.put(k, v.value)
                is FfiHolmValue.TimestampMs -> obj.put(k, v.value)
                FfiHolmValue.Null -> Unit
            }
        }
        return obj.toString()
    }

    private fun jsonValueToHolm(raw: Any?): FfiHolmValue? = when (raw) {
        null, JSONObject.NULL -> null
        is Boolean -> FfiHolmValue.Bool(raw)
        is Int -> FfiHolmValue.Int(raw.toLong())
        is Long -> FfiHolmValue.Int(raw)
        is Double -> if (raw.isFinite()) {
            if (raw % 1.0 == 0.0) FfiHolmValue.Int(raw.toLong()) else FfiHolmValue.Float(raw)
        } else {
            null
        }
        is String -> FfiHolmValue.Text(raw)
        else -> null
    }

    /**
     * Parses Rust `FfiSmartFormFillResult.resultJson` into strongly typed provenance maps.
     */
    fun parseSmartFormFillResult(
        resultJson: String,
        diagnostics: List<String> = emptyList(),
        isOfflineFallback: Boolean = false,
    ): SmartFormFillOutcome {
        val obj = runCatching { JSONObject(resultJson) }.getOrNull() ?: return SmartFormFillOutcome(
            fields = emptyMap(),
            sources = emptyMap(),
            estimationNotes = emptyMap(),
            quickAdjustments = emptyList(),
            diagnostics = diagnostics,
            isOfflineFallback = isOfflineFallback,
        )
        val fields = LinkedHashMap<String, FfiHolmValue>()
        obj.optJSONObject("fields")?.let { fObj ->
            fObj.keys().forEach { key ->
                jsonValueToHolm(fObj.opt(key))?.let { fields[key] = it }
            }
        }
        val sources = LinkedHashMap<String, FormFieldProvenance>()
        obj.optJSONObject("sources")?.let { sObj ->
            sObj.keys().forEach { key ->
                sources[key] = FormFieldProvenance.fromWire(sObj.optString(key))
            }
        }
        val notes = LinkedHashMap<String, String>()
        obj.optJSONObject("estimation_notes")?.let { nObj ->
            nObj.keys().forEach { key ->
                val text = nObj.optString(key).trim()
                if (text.isNotEmpty()) notes[key] = text
            }
        }
        val adjustments = mutableListOf<SmartFormQuickAdjustment>()
        obj.optJSONArray("quick_adjustments")?.let { arr ->
            for (i in 0 until arr.length()) {
                val item = arr.optJSONObject(i) ?: continue
                val field = item.optString("field").trim()
                val label = item.optString("label").trim()
                val value = jsonValueToHolm(item.opt("value")) ?: continue
                if (field.isNotEmpty() && label.isNotEmpty()) {
                    adjustments.add(SmartFormQuickAdjustment(field = field, label = label, value = value))
                }
            }
        }
        return SmartFormFillOutcome(
            fields = fields,
            sources = sources,
            estimationNotes = notes,
            quickAdjustments = adjustments,
            diagnostics = diagnostics,
            isOfflineFallback = isOfflineFallback,
        )
    }

    /**
     * Merges a [SmartFormFillOutcome] onto the live draft while SILENTLY protecting every
     * non-empty user-edited (`MANUAL`) field (Design v3 §1.3 UE-5 & Item 99 A10.2).
     * `FormFieldProvenance.DEFAULT` values are NOT manual edits and MAY be overwritten by AI/offline fill.
     * Returns `(mergedDraft, mergedSources, newlyFilledFields, undoSnapshot)`.
     */
    fun applySmartFormFill(
        currentDraft: Map<String, FfiHolmValue>,
        currentSources: Map<String, FormFieldProvenance>,
        currentNotes: Map<String, String>,
        currentAdjustments: List<SmartFormQuickAdjustment>,
        outcome: SmartFormFillOutcome,
        systemFields: Collection<String> = emptyList(),
    ): Quad<Map<String, FfiHolmValue>, Map<String, FormFieldProvenance>, Set<String>, SmartFormUndoSnapshot> {
        val sysSet = systemFields.toSet()
        val snapshot = SmartFormUndoSnapshot(
            previousDraft = LinkedHashMap(currentDraft),
            previousSources = LinkedHashMap(currentSources),
            previousNotes = LinkedHashMap(currentNotes),
            previousAdjustments = currentAdjustments.toList(),
        )
        val nextDraft = LinkedHashMap(currentDraft)
        val nextSources = LinkedHashMap(currentSources)
        val newlyFilled = LinkedHashSet<String>()

        for ((field, value) in outcome.fields) {
            if (field in sysSet) continue
            val existing = currentDraft[field]
            val existingSource = currentSources[field]
            // Silently protect any non-empty manual entry (zero overwrite, zero blue badge).
            // Note: FormFieldProvenance.DEFAULT is explicitly overwritable by AI/offline fill!
            if (isNonEmptyValue(existing) && (existingSource == null || existingSource == FormFieldProvenance.MANUAL)) {
                nextSources[field] = FormFieldProvenance.MANUAL
                continue
            }
            val changed = existing != value
            nextDraft[field] = value
            val incomingSource = outcome.sources[field] ?: FormFieldProvenance.EXTRACTED
            nextSources[field] = incomingSource
            if (incomingSource != FormFieldProvenance.MANUAL && changed) {
                newlyFilled.add(field)
            }
        }

        return Quad(nextDraft, nextSources, newlyFilled, snapshot)
    }

    /**
     * Resolves `FfiFieldInputStyle.AUTO` on `ENUM` fields to match Apple 1:1 (Item 99 A10.8):
     * - 2..3 options -> `SEGMENTED`
     * - 4..7 options -> `PILLS`
     * - >= 8 (or <= 1) -> `DROPDOWN`
     */
    fun resolveEffectiveEnumStyle(
        inputStyle: FfiFieldInputStyle,
        optionCount: Int,
    ): FfiFieldInputStyle = when (inputStyle) {
        FfiFieldInputStyle.SEGMENTED,
        FfiFieldInputStyle.PILLS,
        FfiFieldInputStyle.DROPDOWN,
        -> inputStyle
        FfiFieldInputStyle.AUTO,
        FfiFieldInputStyle.TEXT,
        FfiFieldInputStyle.MULTILINE,
        -> when {
            optionCount in 2..3 -> FfiFieldInputStyle.SEGMENTED
            optionCount in 4..7 -> FfiFieldInputStyle.PILLS
            else -> FfiFieldInputStyle.DROPDOWN
        }
    }

    fun isMultilineTextInput(
        inputStyle: FfiFieldInputStyle,
        role: FfiFieldInputRole,
    ): Boolean = inputStyle == FfiFieldInputStyle.MULTILINE || role == FfiFieldInputRole.BODY

    /**
     * Derives up to [maxCodePoints] (default 14) Unicode scalar characters from collapsed single-line
     * [bodyText] when an `InlineComposer` is submitted with an empty title (Item 99 A11.1 / E2E-3).
     */
    fun deriveTitleFromBody(bodyText: String, maxCodePoints: Int = 14): String {
        val collapsed = bodyText.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" ")
        if (collapsed.isEmpty() || maxCodePoints <= 0) return ""
        val totalCodePoints = collapsed.codePointCount(0, collapsed.length)
        if (totalCodePoints <= maxCodePoints) return collapsed
        val endOffset = collapsed.offsetByCodePoints(0, maxCodePoints)
        return collapsed.substring(0, endOffset)
    }

    /**
     * Parses `FfiPromptStarterItem.prefillJson` into `FfiHolmValue` entries (`String`/`Double`/`Bool`/`Long`).
     */
    fun parsePromptStarterPrefillJson(
        prefillJson: String,
        systemFields: Collection<String> = emptyList(),
    ): Map<String, FfiHolmValue> {
        if (prefillJson.isBlank()) return emptyMap()
        val obj = runCatching { JSONObject(prefillJson) }.getOrNull() ?: return emptyMap()
        val sysSet = systemFields.toSet()
        val out = LinkedHashMap<String, FfiHolmValue>()
        obj.keys().forEach { key ->
            if (key !in sysSet) {
                jsonValueToHolm(obj.opt(key))?.let { out[key] = it }
            }
        }
        return out
    }

    fun detectMediaField(fields: List<FormFieldSpec>): String? =
        fields.firstOrNull { spec ->
            spec.fieldType == FfiFieldType.TEXT &&
                spec.field.trim().lowercase(Locale.ROOT) in MEDIA_FIELD_HINTS
        }?.field

    fun resolveAttachmentBindField(fields: List<FormFieldSpec>): String =
        detectMediaField(fields)
            ?: fields.firstOrNull { it.fieldType == FfiFieldType.TEXT }?.field
            ?: "attachment"

    fun localTimestampToUtcMidnightMillis(
        timestampMs: Long,
        localTimeZone: TimeZone = TimeZone.getDefault(),
    ): Long {
        val localCal = Calendar.getInstance(localTimeZone).apply {
            timeInMillis = timestampMs
        }
        val utcCal = Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply {
            clear()
            set(
                localCal.get(Calendar.YEAR),
                localCal.get(Calendar.MONTH),
                localCal.get(Calendar.DAY_OF_MONTH),
                0,
                0,
                0,
            )
            set(Calendar.MILLISECOND, 0)
        }
        return utcCal.timeInMillis
    }

    fun combineUtcDateAndLocalTimeMillis(
        utcDateMillis: Long,
        hourOfDay: Int,
        minute: Int,
        localTimeZone: TimeZone = TimeZone.getDefault(),
    ): Long {
        val utcCal = Calendar.getInstance(TimeZone.getTimeZone("UTC")).apply {
            timeInMillis = utcDateMillis
        }
        val localCal = Calendar.getInstance(localTimeZone).apply {
            clear()
            set(Calendar.YEAR, utcCal.get(Calendar.YEAR))
            set(Calendar.MONTH, utcCal.get(Calendar.MONTH))
            set(Calendar.DAY_OF_MONTH, utcCal.get(Calendar.DAY_OF_MONTH))
            set(Calendar.HOUR_OF_DAY, hourOfDay.coerceIn(0, 23))
            set(Calendar.MINUTE, minute.coerceIn(0, 59))
            set(Calendar.SECOND, 0)
            set(Calendar.MILLISECOND, 0)
        }
        return localCal.timeInMillis
    }

    data class Quad<A, B, C, D>(val first: A, val second: B, val third: C, val fourth: D)

    private fun formatBound(v: Double): String =
        if (v % 1.0 == 0.0) v.toLong().toString() else v.toString()

    // --- A1 / A3: Deterministic Arabic + Chinese positive amount literal detection ---

    private val ISO_OR_SLASH_DATE_REGEX = Regex("\\b\\d{4}[-/]\\d{1,2}[-/]\\d{1,2}\\b|\\b\\d{1,2}/\\d{1,2}\\b")
    private val TIME_CLOCK_REGEX = Regex("\\b\\d{1,2}:\\d{2}(?::\\d{2})?\\b")
    private val ARABIC_NUMBER_REGEX = Regex("(?<![A-Za-z0-9_])(?:\\d{1,3}(?:,\\d{3})+(?:\\.\\d+)?|\\d+(?:\\.\\d+)?|\\.\\d+)(?![A-Za-z0-9_])")

    private val NON_CURRENCY_CLASSIFIERS: Set<Char> = setOf(
        '个', '杯', '顿', '份', '次', '张', '本', '件', '瓶', '盒', '袋', '碗', '盘',
        '人', '天', '周', '月', '年', '下', '会', '些', '起', '般', '直', '趟', '遍',
        '位', '名', '口', '支', '根', '条', '颗', '粒', '把', '台', '部', '辆', '只',
        '头', '匹', '家', '间', '层', '楼', '秒',
    )
    private val NON_CURRENCY_MULTI_CHAR_CLASSIFIERS = listOf("小时", "分钟", "会儿", "下子", "星期")

    private val CURRENCY_OR_SPEND_HINTS = listOf(
        "块", "元", "毛", "角", "分", "钱", "¥", "￥", "花了", "付了", "消费",
        "打车", "午饭", "午餐", "晚餐", "晚饭", "早餐", "早饭", "买单", "转", "收", "交", "充",
    )

    private val CHINESE_NUMERAL_SPAN_REGEX = Regex(
        "[零〇一二两俩三四五六七八九十百千万壹贰叁肆伍陆柒捌玖拾佰仟萬半点块元毛角]+",
    )

    /**
     * Returns `true` iff [text] explicitly contains a positive numeric amount (Arabic or Chinese numerals),
     * excluding ISO/slash dates, clock times, zero values, and Chinese numeral + non-currency classifier phrases
     * such as `"两杯咖啡"`, `"五个人聚餐"`, `"吃了一顿饭"` (Design v2 §2.3.1).
     */
    fun textContainsPositiveAmountLiteral(text: String): Boolean {
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return false

        // Strip dates and times first so "昨天 2026-12-21 12:30 喝了杯美式" does not count as an amount.
        val stripped = TIME_CLOCK_REGEX.replace(ISO_OR_SLASH_DATE_REGEX.replace(trimmed, " "), " ")

        // 1. Arabic numbers (> 0.0)
        for (match in ARABIC_NUMBER_REGEX.findAll(stripped)) {
            val cleaned = match.value.replace(",", "")
            val parsed = cleaned.toDoubleOrNull()
            if (parsed != null && parsed.isFinite() && parsed > 0.0) {
                return true
            }
        }

        // 2. Chinese numerals with generalized non-currency classifier exclusion
        val hasSpendContext = CURRENCY_OR_SPEND_HINTS.any { stripped.contains(it) }
        for (match in CHINESE_NUMERAL_SPAN_REGEX.findAll(stripped)) {
            val span = match.value
            val endIdx = match.range.last + 1
            val after = if (endIdx < stripped.length) stripped.substring(endIdx) else ""
            val hasCurrencyUnitInSpan = span.any { it == '块' || it == '元' || it == '毛' || it == '角' }
            if (!hasCurrencyUnitInSpan) {
                if (NON_CURRENCY_MULTI_CHAR_CLASSIFIERS.any { after.startsWith(it) }) continue
                val nextChar = after.firstOrNull()
                if (nextChar != null && nextChar in NON_CURRENCY_CLASSIFIERS) continue
            }
            val parsed = parseChinesePositiveAmount(span)
            if (parsed != null && parsed > 0.0) {
                val isStandaloneNumeric = span.length == stripped.trim().length
                if (hasCurrencyUnitInSpan || hasSpendContext || isStandaloneNumeric) {
                    return true
                }
            }
        }
        return false
    }

    /**
     * Parses a positive Chinese or Arabic amount phrase (e.g. `"28.5"`, `"三十五块"`, `"二十八块五"`, `"半百"`, `"一点五"`).
     */
    fun parsePositiveAmountFromChineseOrArabic(raw: String): Double? {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return null
        trimmed.replace(",", "").toDoubleOrNull()?.takeIf { it.isFinite() && it > 0.0 }?.let { return it }
        return parseChinesePositiveAmount(trimmed)?.takeIf { it.isFinite() && it > 0.0 }
    }

    private fun parseChinesePositiveAmount(raw: String): Double? {
        val s = raw.trim()
        if (s.isEmpty()) return null
        if (s == "半百") return 50.0
        if (s.all { it == '块' || it == '元' || it == '毛' || it == '角' || it == '点' }) return null

        // Spoken yuan + jiao form: "二十八块五", "五块五", "三块八毛", "十块零五毛", "八元"
        val yuanIdx = s.indexOfFirst { it == '块' || it == '元' }
        if (yuanIdx >= 0) {
            val leftPart = s.substring(0, yuanIdx)
            val rightPart = s.substring(yuanIdx + 1)
            val intVal = if (leftPart.isEmpty()) 0.0 else (parseChineseInteger(leftPart) ?: return null)
            if (rightPart.isEmpty()) return intVal.takeIf { it > 0.0 }
            val frac = parseChineseColloquialFraction(rightPart) ?: return null
            return (intVal + frac).takeIf { it > 0.0 }
        }

        // Pure jiao/mao form: "五毛", "八角"
        if (s.endsWith('毛') || s.endsWith('角')) {
            val left = s.dropLast(1)
            val n = parseChineseInteger(left) ?: return null
            return (n * 0.1).takeIf { it > 0.0 }
        }

        // Decimal "点" form: "一点五", "二十八点五"
        val dotIdx = s.indexOf('点')
        if (dotIdx > 0 && dotIdx < s.lastIndex) {
            val intPart = parseChineseInteger(s.substring(0, dotIdx)) ?: return null
            val fracDigits = s.substring(dotIdx + 1)
            var place = 0.1
            var frac = 0.0
            for (ch in fracDigits) {
                val d = chineseDigit(ch) ?: return null
                frac += d * place
                place *= 0.1
            }
            return (intPart + frac).takeIf { it > 0.0 }
        }

        return parseChineseInteger(s)?.takeIf { it > 0.0 }
    }

    private fun parseChineseColloquialFraction(raw: String): Double? {
        val cleaned = raw.trimStart('零', '〇')
        if (cleaned.isEmpty()) return 0.0
        if (cleaned == "半") return 0.5
        val noUnit = cleaned.replace("毛", "").replace("角", "")
        if (noUnit.isEmpty()) return null
        val hadLeadingZero = raw.startsWith('零') || raw.startsWith('〇')
        if (noUnit.length == 1) {
            val d = chineseDigit(noUnit[0]) ?: return null
            return if (hadLeadingZero && !raw.contains('毛') && !raw.contains('角')) d * 0.01 else d * 0.1
        }
        val d1 = chineseDigit(noUnit[0]) ?: return null
        val d2 = chineseDigit(noUnit[1]) ?: return null
        return d1 * 0.1 + d2 * 0.01
    }

    private fun parseChineseInteger(raw: String): Double? {
        if (raw.isEmpty()) return null
        if (raw == "半百") return 50.0
        var total = 0.0
        var section = 0.0
        var number = 0.0
        var hasDigit = false
        for (ch in raw) {
            val d = chineseDigit(ch)
            if (d != null) {
                number = d.toDouble()
                hasDigit = true
                continue
            }
            when (ch) {
                '十', '拾' -> {
                    section += (if (hasDigit) number else 1.0) * 10.0
                    number = 0.0
                    hasDigit = false
                }
                '百', '佰' -> {
                    if (!hasDigit) return null
                    section += number * 100.0
                    number = 0.0
                    hasDigit = false
                }
                '千', '仟' -> {
                    if (!hasDigit) return null
                    section += number * 1000.0
                    number = 0.0
                    hasDigit = false
                }
                '万', '萬' -> {
                    val sec = section + (if (hasDigit) number else 0.0)
                    total += (if (sec == 0.0) 1.0 else sec) * 10000.0
                    section = 0.0
                    number = 0.0
                    hasDigit = false
                }
                else -> return null
            }
        }
        return total + section + (if (hasDigit) number else 0.0)
    }

    private fun chineseDigit(ch: Char): Int? = when (ch) {
        '零', '〇' -> 0
        '一', '壹' -> 1
        '二', '两', '俩', '贰' -> 2
        '三', '叁' -> 3
        '四', '肆' -> 4
        '五', '伍' -> 5
        '六', '陆' -> 6
        '七', '柒' -> 7
        '八', '捌' -> 8
        '九', '玖' -> 9
        else -> null
    }
}
