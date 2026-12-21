package app.holm.primitives

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFormMode
import uniffi.holm_ffi.FfiHolmValue

class HolmFormHelpersTest {
    private val sampleForm = FfiFlatNodeKind.Form(
        entity = "entry",
        mode = FfiFormMode.CREATE,
        recordId = null,
        submitAction = "add_entry",
        submitLabel = "Add",
        initialValues = emptyMap(),
        fieldDefaults = mapOf("size_ml" to FfiHolmValue.Int(240L)),
    )

    private val fields = listOf(
        FormFieldSpec("drink", FfiFieldType.TEXT, "Drink", required = true, min = null, max = null, enumValues = null),
        FormFieldSpec("mg", FfiFieldType.NUMBER, "Caffeine (mg)", required = true, min = 1.0, max = 1000.0, enumValues = null),
        FormFieldSpec("kind", FfiFieldType.ENUM, "Kind", required = true, min = null, max = null, enumValues = listOf("espresso", "tea")),
        FormFieldSpec("taken_at", FfiFieldType.TIMESTAMP, "Taken At", required = true, min = null, max = null, enumValues = null),
        FormFieldSpec("iced", FfiFieldType.BOOL, "Iced", required = false, min = null, max = null, enumValues = null),
    )

    @Test
    fun backfillsUntouchedEnumDateAndBoolDefaults() {
        val now = 1_700_000_000_000L
        val draft = HolmFormHelpers.buildInitialFormDraft(sampleForm, fields, now)

        assertEquals(FfiHolmValue.Int(240L), draft["size_ml"])
        assertEquals(FfiHolmValue.Text("espresso"), draft["kind"])
        assertEquals(FfiHolmValue.TimestampMs(now), draft["taken_at"])
        assertEquals(FfiHolmValue.Bool(false), draft["iced"])
    }

    @Test
    fun rejectsMissingRequiredAndInvalidNumbersExplicitly() {
        val now = 1_700_000_000_000L
        val draft = mapOf(
            "drink" to FfiHolmValue.Text("   "),
            "mg" to FfiHolmValue.Text("not-a-number"),
        )
        val result = HolmFormHelpers.validateFormDraft(draft, sampleForm, fields, now)
        assertTrue(result is FormValidationResult.Invalid)
        val errors = (result as FormValidationResult.Invalid).errors
        assertTrue(errors.containsKey("drink"))
        assertTrue(errors.containsKey("mg"))
    }

    @Test
    fun rejectsOutOfBoundsNumber() {
        val now = 1_700_000_000_000L
        val draft = mapOf(
            "drink" to FfiHolmValue.Text("Matcha"),
            "mg" to FfiHolmValue.Text("1500"),
        )
        val result = HolmFormHelpers.validateFormDraft(draft, sampleForm, fields, now)
        assertTrue(result is FormValidationResult.Invalid)
        assertTrue((result as FormValidationResult.Invalid).errors.containsKey("mg"))
    }

    @Test
    fun validatesCleanDraftAndPreservesUntouchedDefaults() {
        val now = 1_700_000_000_000L
        val draft = mapOf(
            "drink" to FfiHolmValue.Text("Americano"),
            "mg" to FfiHolmValue.Text("150"),
        )
        val result = HolmFormHelpers.validateFormDraft(draft, sampleForm, fields, now)
        assertTrue(result is FormValidationResult.Valid)
        val payload = (result as FormValidationResult.Valid).payload
        assertEquals(FfiHolmValue.Text("Americano"), payload["drink"])
        assertEquals(FfiHolmValue.Int(150L), payload["mg"])
        assertEquals(FfiHolmValue.Int(240L), payload["size_ml"])
        assertEquals(FfiHolmValue.Text("espresso"), payload["kind"])
        assertEquals(FfiHolmValue.TimestampMs(now), payload["taken_at"])
        assertEquals(FfiHolmValue.Bool(false), payload["iced"])
    }
}
