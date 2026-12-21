package app.holm.primitives

import org.json.JSONObject
import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiHolmValue

enum class FormFieldProvenance {
    MANUAL,
    EXTRACTED,
    ESTIMATED;

    companion object {
        fun fromWire(value: String?): FormFieldProvenance = when (value?.lowercase()) {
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
    fun buildInitialFormDraft(
        form: FfiFlatNodeKind.Form,
        fields: List<FormFieldSpec>,
        nowMs: Long,
    ): Map<String, FfiHolmValue> {
        val draft = LinkedHashMap<String, FfiHolmValue>()
        draft.putAll(form.fieldDefaults)
        draft.putAll(form.initialValues)

        for (spec in fields) {
            val current = draft[spec.field]
            if (current != null && current != FfiHolmValue.Null) continue
            when (spec.fieldType) {
                FfiFieldType.ENUM -> {
                    val first = spec.enumValues?.firstOrNull()
                    if (first != null && spec.required) {
                        draft[spec.field] = FfiHolmValue.Text(first)
                    }
                }
                FfiFieldType.TIMESTAMP -> {
                    draft[spec.field] = FfiHolmValue.TimestampMs(nowMs)
                }
                FfiFieldType.BOOL -> {
                    draft[spec.field] = FfiHolmValue.Bool(false)
                }
                else -> Unit
            }
        }
        return draft
    }

    fun coerceDraftEntry(
        spec: FormFieldSpec,
        raw: FfiHolmValue?,
        nowMs: Long,
    ): Pair<FfiHolmValue?, String?> {
        if (raw == null || raw == FfiHolmValue.Null) {
            return when (spec.fieldType) {
                FfiFieldType.BOOL -> FfiHolmValue.Bool(false) to null
                FfiFieldType.TIMESTAMP -> if (spec.required) FfiHolmValue.TimestampMs(nowMs) to null else null to null
                FfiFieldType.ENUM -> {
                    val fallback = spec.enumValues?.firstOrNull()
                    if (spec.required && fallback != null) FfiHolmValue.Text(fallback) to null
                    else if (spec.required) null to "${spec.label} is required"
                    else null to null
                }
                else -> if (spec.required) null to "${spec.label} is required" else null to null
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
                            return if (spec.required) null to "${spec.label} is required" else null to null
                        }
                        trimmed.toDoubleOrNull()
                            ?: return null to "${spec.label} must be a valid number"
                    }
                    else -> return null to "${spec.label} must be a valid number"
                }
                if (spec.min != null && number < spec.min) {
                    return null to "${spec.label} must be >= ${formatBound(spec.min)}"
                }
                if (spec.max != null && number > spec.max) {
                    return null to "${spec.label} must be <= ${formatBound(spec.max)}"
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
                    null to "${spec.label} is required"
                } else {
                    FfiHolmValue.Text(text) to null
                }
            }
            FfiFieldType.ENUM -> {
                val text = valueAsText(raw).trim()
                if (text.isEmpty()) {
                    val fallback = spec.enumValues?.firstOrNull()
                    if (spec.required && fallback != null) FfiHolmValue.Text(fallback) to null
                    else if (spec.required) null to "${spec.label} is required"
                    else null to null
                } else if (spec.enumValues != null && spec.enumValues.isNotEmpty() && text !in spec.enumValues) {
                    null to "${spec.label} has invalid option '$text'"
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
    ): FormValidationResult {
        val payload = LinkedHashMap<String, FfiHolmValue>()
        val errors = LinkedHashMap<String, String>()

        // Start from defaults + initial values so untouched fields never vanish.
        payload.putAll(form.fieldDefaults)
        payload.putAll(form.initialValues)
        payload.putAll(draft)

        for (spec in fields) {
            val (coerced, error) = coerceDraftEntry(spec, draft[spec.field] ?: payload[spec.field], nowMs)
            if (error != null) {
                errors[spec.field] = error
            } else if (coerced != null) {
                payload[spec.field] = coerced
            }
        }

        return if (errors.isNotEmpty()) {
            FormValidationResult.Invalid(errors)
        } else {
            FormValidationResult.Valid(payload)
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
     * non-empty manual field (Design v3 §1.3 UE-5 & §3.6). Never overwrites `MANUAL` values.
     * Returns `(mergedDraft, mergedSources, newlyFilledFields, undoSnapshot)`.
     */
    fun applySmartFormFill(
        currentDraft: Map<String, FfiHolmValue>,
        currentSources: Map<String, FormFieldProvenance>,
        currentNotes: Map<String, String>,
        currentAdjustments: List<SmartFormQuickAdjustment>,
        outcome: SmartFormFillOutcome,
    ): Quad<Map<String, FfiHolmValue>, Map<String, FormFieldProvenance>, Set<String>, SmartFormUndoSnapshot> {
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
            val existing = currentDraft[field]
            val existingSource = currentSources[field]
            // Silently protect any non-empty manual entry (zero overwrite, zero blue badge).
            if (isNonEmptyValue(existing) && (existingSource == null || existingSource == FormFieldProvenance.MANUAL)) {
                nextSources[field] = FormFieldProvenance.MANUAL
                continue
            }
            nextDraft[field] = value
            val incomingSource = outcome.sources[field] ?: FormFieldProvenance.EXTRACTED
            nextSources[field] = incomingSource
            if (incomingSource != FormFieldProvenance.MANUAL) {
                newlyFilled.add(field)
            }
        }

        return Quad(nextDraft, nextSources, newlyFilled, snapshot)
    }

    data class Quad<A, B, C, D>(val first: A, val second: B, val third: C, val fourth: D)

    private fun formatBound(v: Double): String =
        if (v % 1.0 == 0.0) v.toLong().toString() else v.toString()
}
