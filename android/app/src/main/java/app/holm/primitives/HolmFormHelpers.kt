package app.holm.primitives

import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiHolmValue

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

    private fun formatBound(v: Double): String =
        if (v % 1.0 == 0.0) v.toLong().toString() else v.toString()
}
