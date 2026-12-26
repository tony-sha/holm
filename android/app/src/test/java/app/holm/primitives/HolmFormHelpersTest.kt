package app.holm.primitives

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiFieldType
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFormMode
import uniffi.holm_ffi.FfiFormPresentation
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
        presentation = FfiFormPresentation.COMPACT,
        collapsible = false,
        triggerLabel = null,
        aiAssistLabel = null,
        samplePrompts = emptyList(),
        systemFields = emptyList(),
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

    @Test
    fun rejectsInvalidDailyLedgerAmountsWithoutSilentlyGuessingDefault() {
        val now = 1_700_000_000_000L
        val ledgerForm = FfiFlatNodeKind.Form(
            entity = "ledger_entry",
            mode = FfiFormMode.CREATE,
            recordId = null,
            submitAction = "add_ledger",
            submitLabel = "记一笔",
            initialValues = emptyMap(),
            fieldDefaults = emptyMap(),
            presentation = FfiFormPresentation.COMPACT,
            collapsible = false,
            triggerLabel = null,
            aiAssistLabel = null,
            samplePrompts = emptyList(),
            systemFields = emptyList(),
        )
        val ledgerFields = listOf(
            FormFieldSpec("title", FfiFieldType.TEXT, "项目", required = true, min = null, max = null, enumValues = null),
            FormFieldSpec("amount", FfiFieldType.NUMBER, "金额", required = true, min = null, max = null, enumValues = null),
        )
        for (badAmount in listOf("abc", "NaN", "", "   ", "0", "-12.5")) {
            val draft = mapOf(
                "title" to FfiHolmValue.Text("午餐"),
                "amount" to FfiHolmValue.Text(badAmount),
            )
            val res = HolmFormHelpers.validateFormDraft(draft, ledgerForm, ledgerFields, now, isChinese = true)
            assertTrue("Expected amount='$badAmount' to be rejected", res is FormValidationResult.Invalid)
            val err = (res as FormValidationResult.Invalid).errors["amount"]
            assertTrue("Expected non-blank localized error for '$badAmount'", !err.isNullOrBlank())
        }
        assertTrue(
            HolmFormHelpers.validateNumericTextLive(
                rawText = "abc",
                spec = ledgerFields[1],
                isChinese = true,
            ) != null,
        )
        assertEquals(
            null,
            HolmFormHelpers.validateNumericTextLive(
                rawText = "28.5",
                spec = ledgerFields[1],
                isChinese = true,
            ),
        )
    }

    @Test
    fun detectsPositiveArabicAndChineseAmountLiteralsWithoutBlockingClassifiers() {
        // Arabic literals.
        assertTrue(HolmFormHelpers.textContainsPositiveAmountLiteral("午餐 28.5"))
        assertTrue(HolmFormHelpers.textContainsPositiveAmountLiteral("spent 1,200 on rent"))
        assertTrue(HolmFormHelpers.textContainsPositiveAmountLiteral("咖啡 ¥18"))

        // Chinese currency literals.
        assertTrue(HolmFormHelpers.textContainsPositiveAmountLiteral("午餐花了三十五块"))
        assertTrue(HolmFormHelpers.textContainsPositiveAmountLiteral("打车二十八块五"))
        assertTrue(HolmFormHelpers.textContainsPositiveAmountLiteral("花了半百"))
        assertTrue(HolmFormHelpers.textContainsPositiveAmountLiteral("午饭一点五"))

        // Non-currency classifiers and dates/times must not be treated as amounts.
        assertTrue(!HolmFormHelpers.textContainsPositiveAmountLiteral("两杯咖啡"))
        assertTrue(!HolmFormHelpers.textContainsPositiveAmountLiteral("五个人聚餐"))
        assertTrue(!HolmFormHelpers.textContainsPositiveAmountLiteral("吃了一顿饭"))
        assertTrue(!HolmFormHelpers.textContainsPositiveAmountLiteral("昨天 2026-12-21 12:30 喝了杯美式"))
        assertTrue(!HolmFormHelpers.textContainsPositiveAmountLiteral("2026/12/21 08:15 晨跑"))
        assertTrue(!HolmFormHelpers.textContainsPositiveAmountLiteral("花了 0 元"))
        assertTrue(!HolmFormHelpers.textContainsPositiveAmountLiteral(""))
    }

    @Test
    fun parsesPositiveAmountsFromChineseOrArabicText() {
        assertEquals(28.5, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("28.5")!!, 1e-6)
        assertEquals(1200.0, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("1,200")!!, 1e-6)
        assertEquals(35.0, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("三十五块")!!, 1e-6)
        assertEquals(28.5, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("二十八块五")!!, 1e-6)
        assertEquals(50.0, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("半百")!!, 1e-6)
        assertEquals(1.5, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("一点五")!!, 1e-6)
        assertEquals(0.5, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("五毛")!!, 1e-6)
        assertEquals(null, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("0"))
        assertEquals(null, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("-12"))
        assertEquals(null, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic("abc"))
        assertEquals(null, HolmFormHelpers.parsePositiveAmountFromChineseOrArabic(""))
    }
}
