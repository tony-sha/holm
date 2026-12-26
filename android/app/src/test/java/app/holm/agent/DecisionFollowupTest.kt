package app.holm.agent

import app.holm.ui.IslandExportHelper
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiKanbanColumnMeta
import uniffi.holm_ffi.FfiKanbanItem
import uniffi.holm_ffi.FfiRefreshPolicy
import uniffi.holm_ffi.FfiResolvedArena

class DecisionFollowupTest {

    @Test
    fun routineCategoryTagsMapAllFourBucketsDeterministically() {
        val checkinJson = """{"kind":"decision_checkin","due_at_ms":1700000000000,"record_id":"r1"}"""
        assertEquals(
            RoutineCategoryTag.NEEDS_YOUR_TAKE,
            RoutineCategoryTag.resolve("schedule", checkinJson, "once", "decision_journal"),
        )
        assertEquals("待你确认", RoutineCategoryTag.NEEDS_YOUR_TAKE.label(isChinese = true))
        assertEquals(
            RoutineCategoryTag.WORTH_A_LOOK,
            RoutineCategoryTag.resolve("threshold", """{"threshold":300}""", "day", "caffeine_tracker"),
        )
        assertEquals("串门看看", RoutineCategoryTag.WORTH_A_LOOK.label(isChinese = true))
        assertEquals(
            RoutineCategoryTag.WEEKLY_RECAP,
            RoutineCategoryTag.resolve("schedule", """{"hour":20}""", "week", "daily_ledger"),
        )
        assertEquals("每周小结", RoutineCategoryTag.WEEKLY_RECAP.label(isChinese = true))
        assertEquals(
            RoutineCategoryTag.REMINDER,
            RoutineCategoryTag.resolve("schedule", """{"hour":9}""", "day", "habit_pulse"),
        )
        assertEquals("提醒", RoutineCategoryTag.REMINDER.label(isChinese = true))
    }

    @Test
    fun decisionCheckinScheduleTriggersOnceAndRotatesCleanlyOnSnooze() {
        val decidedAt = 1_700_000_000_000L
        val input = DecisionFollowupLogic.buildRoutineInput(
            recordId = "rec_abc123",
            decisionTitle = "换工作去小团队",
            originalThesis = "想要更多产品自主权，接受短期不确定性",
            decidedAtMs = decidedAt,
            horizonDays = 14,
            isChinese = true,
        )
        assertEquals("once", input.cooldownBucket)
        assertEquals("decision_journal", input.islandId)

        val spec = DecisionFollowupLogic.parseTriggerSpec(input.triggerJson)
        assertNotNull(spec)
        assertEquals("rec_abc123", spec!!.recordId)
        assertEquals("换工作去小团队", spec.decisionTitle)
        assertEquals("once", spec.expectedFireKey())

        val routine = AgentRoutineItem(
            routineId = input.routineId!!,
            islandId = input.islandId,
            title = input.title,
            promptText = input.promptText,
            triggerKind = input.triggerKind,
            triggerJson = input.triggerJson,
            cooldownBucket = input.cooldownBucket,
            lastFiredKey = null,
            enabled = true,
            createdAt = decidedAt,
            updatedAt = decidedAt,
        )

        // Before due time: 0 cards
        val beforeDue = DecisionFollowupLogic.collectActiveCheckinCards(
            routines = listOf(routine),
            runs = emptyList(),
            nowMs = spec.dueAtMs - 1_000L,
        )
        assertTrue(beforeDue.isEmpty())

        // At due time: 1 unread interactive card
        val atDue = DecisionFollowupLogic.collectActiveCheckinCards(
            routines = listOf(routine),
            runs = emptyList(),
            nowMs = spec.dueAtMs + 1_000L,
        )
        assertEquals(1, atDue.size)
        assertEquals("rec_abc123", atDue[0].spec.recordId)
        assertTrue(atDue[0].isUnread)

        // Already fired for key "once" without unread run: idempotent, 0 duplicates
        val alreadyFired = DecisionFollowupLogic.collectActiveCheckinCards(
            routines = listOf(routine.copy(lastFiredKey = "once")),
            runs = emptyList(),
            nowMs = spec.dueAtMs + 5_000L,
        )
        assertTrue(alreadyFired.isEmpty())

        // Snooze rotates snoozeCount 0 -> 1 and expectedFireKey "once" -> "once:s1" (+7 days)
        val snoozedInput = DecisionFollowupLogic.buildSnoozedRoutineInput(
            existing = routine.copy(lastFiredKey = "once"),
            nowMs = spec.dueAtMs,
        )
        assertNotNull(snoozedInput)
        val snoozedSpec = DecisionFollowupLogic.parseTriggerSpec(snoozedInput!!.triggerJson)!!
        assertEquals(1, snoozedSpec.snoozeCount)
        assertEquals("once:s1", snoozedSpec.expectedFireKey())
        assertEquals(spec.dueAtMs + 7 * DecisionFollowupLogic.DAY_MS, snoozedSpec.dueAtMs)

        val snoozedRoutine = routine.copy(triggerJson = snoozedInput.triggerJson, lastFiredKey = "once")
        val afterSnoozeDue = DecisionFollowupLogic.collectActiveCheckinCards(
            routines = listOf(snoozedRoutine),
            runs = emptyList(),
            nowMs = snoozedSpec.dueAtMs + 1_000L,
        )
        assertEquals(1, afterSnoozeDue.size)
        assertEquals("routine:${routine.routineId}:once:s1", afterSnoozeDue[0].dedupKey)
    }

    @Test
    fun legacyFallbackArgsJsonAndPlainTextExportStripInternalTokens() {
        val args = DecisionFollowupLogic.buildLegacyUpdateRecordArgsJson(
            recordId = "rec_99",
            actualOutcome = "节奏很舒服",
            reflection = "沟通成本低了很多",
        )
        assertTrue(args.contains("\"actual_outcome\":\"节奏很舒服\""))
        assertTrue(args.contains("\"status\":\"reviewed\""))

        val fakeHash = "b".repeat(64)
        val arena = FfiResolvedArena(
            snapshotSeq = 1uL,
            refreshPolicy = FfiRefreshPolicy.ON_MUTATION_ONLY,
            rootIndex = 0u,
            nodes = listOf(
                FfiFlatResolvedNode(
                    irNodeId = "kb",
                    renderId = "r_kb",
                    desktopColumn = null,
                    kind = FfiFlatNodeKind.KanbanBoard(
                        groupField = "bucket",
                        tone = null,
                        columns = listOf(FfiKanbanColumnMeta("today", "今日必处理", 1u)),
                        items = listOf(
                            FfiKanbanItem(
                                columnKey = "today",
                                recordId = "rec_secret123",
                                title = "早晚喂猫 rec_secret123 $fakeHash",
                                subtitle = "半勺冻干",
                                trailing = "务必完成",
                                onTap = null,
                            ),
                        ),
                        onMove = FfiActionBinding(action = "move_task", params = emptyMap(), confirm = null),
                    ),
                    childrenIndices = emptyList(),
                    diffStatus = null,
                    nodeStyle = null,
                ),
            ),
            theme = null,
        )
        val summary = IslandExportHelper.buildPlainTextSummary("交接岛", arena, isChinese = true)
        assertTrue(summary.contains("早晚喂猫"))
        assertTrue(summary.contains("半勺冻干"))
        assertFalse("Must strip 64-hex hashes", summary.contains(fakeHash))
        assertFalse("Must strip internal rec_ IDs", summary.contains("rec_secret123"))
    }
}
