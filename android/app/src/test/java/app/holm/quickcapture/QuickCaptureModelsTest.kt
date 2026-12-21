package app.holm.quickcapture

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiHolmValue

class QuickCaptureModelsTest {
    @Test
    fun undoRequestUsesFourSecondDurationAndBilingualCopy() {
        assertEquals(4_000L, QuickCaptureConstants.UNDO_DURATION_MS)

        val zh = QuickCaptureUndoRequest.saved("冰美式 32 元", isChinese = true)
        assertEquals(4_000L, zh.durationMs)
        assertEquals("撤回", zh.actionLabel)
        assertTrue(zh.message.contains("冰美式"))

        val en = QuickCaptureUndoRequest.saved("Iced latte", isChinese = false)
        assertEquals(4_000L, en.durationMs)
        assertEquals("Undo", en.actionLabel)
        assertTrue(en.message.contains("Iced latte"))
    }

    @Test
    fun draftReadinessAndConfidenceThresholdsWork() {
        val ready = QuickCaptureDraft(
            entity = "entry",
            rawInput = "Iced latte 120mg",
            fields = mapOf("drink" to FfiHolmValue.Text("Iced latte"), "mg" to FfiHolmValue.Int(120L)),
            confidence = 0.9,
            missingRequired = emptyList(),
        )
        assertTrue(ready.isReadyToSave)
        assertFalse(ready.isLowConfidence)

        val missing = QuickCaptureDraft(
            entity = "entry",
            rawInput = "coffee",
            fields = mapOf("drink" to FfiHolmValue.Text("coffee")),
            confidence = 0.4,
            missingRequired = listOf("mg"),
        )
        assertFalse(missing.isReadyToSave)
        assertTrue(missing.isLowConfidence)
    }

    @Test
    fun formatValueCoversAllScalarTypes() {
        assertEquals("", QuickCaptureCopy.formatValue(FfiHolmValue.Null, isChinese = true))
        assertEquals("是", QuickCaptureCopy.formatValue(FfiHolmValue.Bool(true), isChinese = true))
        assertEquals("No", QuickCaptureCopy.formatValue(FfiHolmValue.Bool(false), isChinese = false))
        assertEquals("120", QuickCaptureCopy.formatValue(FfiHolmValue.Int(120L), isChinese = true))
        assertEquals("5.2", QuickCaptureCopy.formatValue(FfiHolmValue.Float(5.2), isChinese = true))
        assertEquals("冰美式", QuickCaptureCopy.formatValue(FfiHolmValue.Text("冰美式"), isChinese = true))
    }

    @Test
    fun bilingualCopyContainsZeroEngineeringJargon() {
        val forbidden = listOf("IR", "Schema", "SQLite", "WAL", "HLC", "UniFFI", "SHA-256")
        val samples = listOf(
            QuickCaptureCopy.placeholder(true),
            QuickCaptureCopy.placeholder(false),
            QuickCaptureCopy.saveButton(true),
            QuickCaptureCopy.saveButton(false),
            QuickCaptureCopy.lowConfidenceHint(true),
            QuickCaptureCopy.lowConfidenceHint(false),
            QuickCaptureCopy.missingHint(listOf("金额"), true),
            QuickCaptureCopy.missingHint(listOf("amount"), false),
        )
        for (text in samples) {
            for (word in forbidden) {
                assertFalse("Forbidden term '$word' leaked in '$text'", text.contains(word))
            }
        }
    }

    @Test
    fun fakeQuickCaptureEngineValidationPipelineBlocksInvalidDrafts() {
        val engine = object : QuickCaptureEngine {
            override fun parseQuickCapture(
                islandId: String,
                entity: String,
                inputText: String,
                nowMs: Long,
                tzOffsetSecs: Int,
            ) = QuickCaptureDraft(
                entity = entity,
                rawInput = inputText,
                fields = mapOf("mg" to FfiHolmValue.Int(9999L)),
                confidence = 0.5,
            )

            override fun validateQuickCaptureDraft(
                islandId: String,
                entity: String,
                draftFields: Map<String, FfiHolmValue>,
                nowMs: Long,
                tzOffsetSecs: Int,
            ): QuickCaptureValidationResult {
                val mg = (draftFields["mg"] as? FfiHolmValue.Int)?.value ?: 0L
                return if (mg > 1200L) {
                    QuickCaptureValidationResult(
                        entity = entity,
                        valid = false,
                        sanitizedFields = draftFields,
                        fieldErrors = mapOf("mg" to "数值不能超过 1200"),
                    )
                } else {
                    QuickCaptureValidationResult(
                        entity = entity,
                        valid = true,
                        sanitizedFields = draftFields,
                    )
                }
            }
        }

        val draft = engine.parseQuickCapture("caffeine", "entry", "huge coffee 9999mg", 0L, 28800)
        val validation = engine.validateQuickCaptureDraft("caffeine", "entry", draft.fields, 0L, 28800)
        assertFalse(validation.valid)
        assertTrue(validation.fieldErrors.containsKey("mg"))
    }
}
