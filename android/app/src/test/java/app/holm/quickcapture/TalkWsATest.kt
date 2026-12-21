package app.holm.quickcapture

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiIntentConfidence
import uniffi.holm_ffi.FfiLocalQaAnswer
import uniffi.holm_ffi.FfiQaBreakdownItem
import uniffi.holm_ffi.FfiTalkIntentResult
import uniffi.holm_ffi.FfiTalkMode

class TalkWsATest {
    @Test
    fun undoDurationsFollowContract() {
        assertEquals(4_000L, QuickCaptureConstants.UNDO_DURATION_MS)
        assertEquals(5_000L, QuickCaptureConstants.LAYOUT_UNDO_DURATION_MS)
        assertEquals(0.62, QuickCaptureConstants.AMBIGUOUS_INTENT_THRESHOLD, 1e-9)
    }

    @Test
    fun modeLockAndDirectWriteGuardsProtectStorage() {
        assertEquals(FfiTalkMode.ASK, TalkIntentGuards.toggledLock(null, FfiTalkMode.ASK))
        assertNull(TalkIntentGuards.toggledLock(FfiTalkMode.ASK, FfiTalkMode.ASK))
        assertEquals(FfiTalkMode.SHAPE, TalkIntentGuards.toggledLock(FfiTalkMode.ASK, FfiTalkMode.SHAPE))

        val logHigh = FfiTalkIntentResult(FfiTalkMode.LOG, FfiIntentConfidence.HIGH, 0.9, "记", "Log", false)
        assertFalse(TalkIntentGuards.blocksDirectWrite(logHigh))
        assertFalse(TalkIntentGuards.shouldShowAmbiguousChoices(logHigh))

        val askHigh = FfiTalkIntentResult(FfiTalkMode.ASK, FfiIntentConfidence.HIGH, 0.96, "问", "Ask", false)
        assertTrue(TalkIntentGuards.blocksDirectWrite(askHigh))
        assertFalse(TalkIntentGuards.shouldShowAmbiguousChoices(askHigh))

        val lockedAsk = FfiTalkIntentResult(FfiTalkMode.ASK, FfiIntentConfidence.HIGH, 1.0, "锁", "Locked", true)
        assertTrue(TalkIntentGuards.blocksDirectWrite(lockedAsk))
        assertFalse(TalkIntentGuards.shouldShowAmbiguousChoices(lockedAsk))

        val shapeHigh = FfiTalkIntentResult(FfiTalkMode.SHAPE, FfiIntentConfidence.HIGH, 0.92, "塑", "Shape", false)
        assertTrue(TalkIntentGuards.blocksDirectWrite(shapeHigh))

        val ambiguous = FfiTalkIntentResult(FfiTalkMode.ASK, FfiIntentConfidence.AMBIGUOUS, 0.50, "歧义", "Ambiguous", false)
        assertTrue(TalkIntentGuards.blocksDirectWrite(ambiguous))
        assertTrue(TalkIntentGuards.shouldShowAmbiguousChoices(ambiguous))
    }

    @Test
    fun polishPayloadStripsNotesAttachmentIdsAndRecordIds() {
        val fakeAtt = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        val answer = FfiLocalQaAnswer(
            headlineZh = "本月「餐饮」共 2 笔，合计 66 元",
            headlineEn = "This month: 66 total",
            primaryValue = 66.0,
            unit = "元",
            matchedCount = 2u,
            timeWindowLabel = "本月",
            breakdown = listOf(
                FfiQaBreakdownItem("餐饮", 66.0, 2u),
                FfiQaBreakdownItem(fakeAtt, 10.0, 1u),
                FfiQaBreakdownItem("item_id=12", 5.0, 1u),
            ),
            sourceQuerySummary = "合计 · 本月 · 餐饮",
        )
        val payload = TalkPolishPayload.sanitized(answer, isChinese = true)
        val json = payload.toJsonString()
        assertTrue(json.contains("66"))
        assertFalse(json.contains(fakeAtt))
        assertFalse(json.contains("_id"))
        assertEquals(1, payload.breakdown.size)
        assertEquals("餐饮", payload.breakdown.first().label)
    }

    @Test
    fun talkCopyContainsZeroTechnicalJargon() {
        val forbidden = listOf("IR", "SQLite", "WAL", "HLC", "UniFFI", "_id", "Gate", "Fork", "ASMR", "Lightbox", "Ghost")
        val samples = listOf(
            TalkCopy.chipTitle(FfiTalkMode.LOG, true),
            TalkCopy.chipTitle(FfiTalkMode.ASK, true),
            TalkCopy.chipTitle(FfiTalkMode.SHAPE, true),
            TalkCopy.placeholder(null, null, emptySet(), true),
            TalkCopy.placeholder(null, null, emptySet(), false),
            TalkCopy.saveAsRecordChoice(true),
            TalkCopy.queryOnlyChoice(true),
            TalkCopy.polishAnswerButton(true),
            TalkCopy.localOnlyBadge(true),
            TalkCopy.instantPreviewBadge(true),
        )
        for (text in samples) {
            for (word in forbidden) {
                assertFalse("Forbidden term '$word' leaked in '$text'", text.contains(word))
            }
        }
    }

    @Test
    fun staleLogDraftIsBlockedWhenInputSwitchesToQuestion() {
        val questionIntent = FfiTalkIntentResult(
            mode = FfiTalkMode.ASK,
            confidence = FfiIntentConfidence.HIGH,
            score = 0.95,
            reasonZh = "检测为统计提问",
            reasonEn = "Detected as local question",
            locked = false,
        )
        // Old draft ("咖啡 28") must NEVER commit when submitted text is now a question or differs.
        assertFalse(
            TalkIntentGuards.canCommitLogDraft(
                draftRawInput = "咖啡 28",
                submittedText = "本月咖啡花了多少？",
                latestIntent = questionIntent,
            ),
        )
        assertFalse(
            TalkIntentGuards.canCommitLogDraft(
                draftRawInput = "咖啡 28",
                submittedText = "拿铁 32",
                latestIntent = null,
            ),
        )
        assertTrue(
            TalkIntentGuards.canCommitLogDraft(
                draftRawInput = "咖啡 28",
                submittedText = "咖啡 28",
                latestIntent = FfiTalkIntentResult(
                    mode = FfiTalkMode.LOG,
                    confidence = FfiIntentConfidence.HIGH,
                    score = 0.92,
                    reasonZh = "记录",
                    reasonEn = "Log",
                    locked = false,
                ),
            ),
        )
    }

    @Test
    fun classifyFailureFallbackFailsClosedAndNeverWrites() {
        val fallback = TalkIntentGuards.safeFallbackIntentOnError()
        assertNotEquals(FfiTalkMode.LOG, fallback.mode)
        assertEquals(FfiIntentConfidence.AMBIGUOUS, fallback.confidence)
        assertTrue(TalkIntentGuards.blocksDirectWrite(fallback))
        assertTrue(TalkIntentGuards.shouldShowAmbiguousChoices(fallback))
        assertFalse(
            TalkIntentGuards.canCommitLogDraft(
                draftRawInput = "咖啡 28",
                submittedText = "咖啡 28",
                latestIntent = fallback,
            ),
        )
    }
}
