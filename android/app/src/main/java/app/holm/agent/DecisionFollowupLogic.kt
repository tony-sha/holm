package app.holm.agent

import org.json.JSONArray
import org.json.JSONObject
import uniffi.holm_ffi.FfiUpsertAgentRoutineInput
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

/**
 * 4 human-readable routine category tags derived deterministically from existing SQLite v8
 * columns without altering schema (Design v2 §2.1).
 */
enum class RoutineCategoryTag {
    REMINDER,
    NEEDS_YOUR_TAKE,
    WORTH_A_LOOK,
    WEEKLY_RECAP,
    ;

    fun label(isChinese: Boolean): String = when (this) {
        REMINDER -> if (isChinese) "提醒" else "Reminder"
        NEEDS_YOUR_TAKE -> if (isChinese) "待你确认" else "Needs your take"
        WORTH_A_LOOK -> if (isChinese) "串门看看" else "Worth a look"
        WEEKLY_RECAP -> if (isChinese) "每周小结" else "Weekly recap"
    }

    companion object {
        fun resolve(
            triggerKind: String?,
            triggerJson: String?,
            cooldownBucket: String?,
            islandId: String? = null,
        ): RoutineCategoryTag {
            val obj = triggerJson?.let { runCatching { JSONObject(it) }.getOrNull() }
            val kind = obj?.optString("kind").orEmpty()
            return when {
                kind == DecisionFollowupLogic.CHECKIN_KIND -> NEEDS_YOUR_TAKE
                islandId == "user_manual" && kind == "preference_confirm" -> NEEDS_YOUR_TAKE
                triggerKind == "threshold" -> WORTH_A_LOOK
                cooldownBucket == "week" || cooldownBucket == "month" -> WEEKLY_RECAP
                else -> REMINDER
            }
        }
    }
}

/**
 * Structured payload stored inside `agent_routines.trigger_json` for one-shot
 * Decision Journal follow-up check-ins (`cooldown_bucket = "once"`, Design v2 §2.2.1).
 */
data class DecisionCheckinSpec(
    val hour: Int = 20,
    val minute: Int = 0,
    val dueAtMs: Long,
    val snoozeCount: Int = 0,
    val entity: String = "decision_entry",
    val recordId: String,
    val decisionTitle: String,
    val originalThesis: String,
    val decidedAtMs: Long,
    val horizonDays: Int = 14,
) {
    fun expectedFireKey(): String = DecisionFollowupLogic.expectedFireKey(snoozeCount)

    fun toTriggerJson(): String = JSONObject().apply {
        put("hour", hour)
        put("minute", minute)
        put("weekdays", JSONArray())
        put("kind", DecisionFollowupLogic.CHECKIN_KIND)
        put("due_at_ms", dueAtMs)
        put("snooze_count", snoozeCount)
        put("entity", entity)
        put("record_id", recordId)
        put("decision_title", decisionTitle)
        put("original_thesis", originalThesis)
        put("decided_at_ms", decidedAtMs)
        put("horizon_days", horizonDays)
    }.toString()
}

/**
 * Interactive inline check-in card displayed inside Routines → Recent ("刚刚发生").
 */
data class DecisionCheckinCard(
    val routineId: String,
    val runId: String?,
    val dedupKey: String,
    val spec: DecisionCheckinSpec,
    val createdAtMs: Long,
    val isUnread: Boolean = true,
) {
    fun promptQuestion(isChinese: Boolean): String =
        if (isChinese) "现在回头看，你还会这样选吗？" else "Looking back, would you make the same call?"

    fun title(isChinese: Boolean): String =
        if (isChinese) "回访选择：${spec.decisionTitle}" else "Check-in: ${spec.decisionTitle}"

    fun decidedDateLabel(): String {
        val fmt = SimpleDateFormat("yyyy-MM-dd", Locale.getDefault())
        return fmt.format(Date(spec.decidedAtMs))
    }
}

/**
 * Pure Kotlin logic for the `decision_journal` × Routines "Ask me in 2 weeks" closed loop
 * (Design v2 §2.2). Fully JVM-testable without native libraries.
 */
object DecisionFollowupLogic {
    const val CHECKIN_KIND = "decision_checkin"
    const val ISLAND_ID = "decision_journal"
    const val ENTITY_ID = "decision_entry"
    const val ACTION_RECORD_OUTCOME = "record_checkin_outcome"
    const val DAY_MS = 86_400_000L
    const val SNOOZE_DAYS = 7

    /** Follow-up chip presets shown above Submit in `decision_journal` forms. */
    val HORIZON_OPTIONS_DAYS: List<Int> = listOf(0, 7, 14, 30)

    fun routineIdForRecord(recordId: String): String {
        val clean = recordId.filter { it.isLetterOrDigit() || it == '_' || it == '-' }.take(12)
        return "followup_dj_${clean.ifBlank { "entry" }}"
    }

    fun expectedFireKey(snoozeCount: Int): String =
        if (snoozeCount <= 0) "once" else "once:s$snoozeCount"

    fun expectedDedupKey(routineId: String, snoozeCount: Int): String =
        "routine:$routineId:${expectedFireKey(snoozeCount)}"

    fun computeDueAtMs(decidedAtMs: Long, horizonDays: Int, hour: Int = 20, minute: Int = 0): Long {
        val cal = Calendar.getInstance().apply {
            timeInMillis = decidedAtMs + horizonDays.coerceAtLeast(1) * DAY_MS
            set(Calendar.HOUR_OF_DAY, hour.coerceIn(0, 23))
            set(Calendar.MINUTE, minute.coerceIn(0, 59))
            set(Calendar.SECOND, 0)
            set(Calendar.MILLISECOND, 0)
        }
        return cal.timeInMillis
    }

    fun buildRoutineInput(
        recordId: String,
        decisionTitle: String,
        originalThesis: String,
        decidedAtMs: Long,
        horizonDays: Int,
        isChinese: Boolean = true,
    ): FfiUpsertAgentRoutineInput {
        val routineId = routineIdForRecord(recordId)
        val cleanTitle = decisionTitle.trim().take(80)
        val cleanThesis = originalThesis.trim().take(280)
        val dueAtMs = computeDueAtMs(decidedAtMs, horizonDays)
        val spec = DecisionCheckinSpec(
            dueAtMs = dueAtMs,
            snoozeCount = 0,
            recordId = recordId,
            decisionTitle = cleanTitle,
            originalThesis = cleanThesis,
            decidedAtMs = decidedAtMs,
            horizonDays = horizonDays,
        )
        return FfiUpsertAgentRoutineInput(
            routineId = routineId,
            islandId = ISLAND_ID,
            title = if (isChinese) "回访选择：$cleanTitle" else "Check-in: $cleanTitle",
            promptText = if (isChinese) {
                "提醒回看选择「$cleanTitle」并记录实际结果"
            } else {
                "Follow up on decision \"$cleanTitle\" and record actual outcome"
            },
            triggerKind = "schedule",
            triggerJson = spec.toTriggerJson(),
            cooldownBucket = "once",
            enabled = true,
        )
    }

    /**
     * Snoozes a one-shot follow-up by +7 days via `snooze_count += 1` so `expectedKey = "once:s<n>"`
     * rotates cleanly without modifying `local_v8.rs` (Design v2 P0-3).
     */
    fun buildSnoozedRoutineInput(
        existing: AgentRoutineItem,
        nowMs: Long,
        snoozeDays: Int = SNOOZE_DAYS,
    ): FfiUpsertAgentRoutineInput? {
        val spec = parseTriggerSpec(existing.triggerJson) ?: return null
        val updated = spec.copy(
            snoozeCount = spec.snoozeCount + 1,
            dueAtMs = nowMs + snoozeDays.coerceAtLeast(1) * DAY_MS,
        )
        return FfiUpsertAgentRoutineInput(
            routineId = existing.routineId,
            islandId = existing.islandId ?: ISLAND_ID,
            title = existing.title,
            promptText = existing.promptText,
            triggerKind = "schedule",
            triggerJson = updated.toTriggerJson(),
            cooldownBucket = "once",
            enabled = true,
        )
    }

    fun parseTriggerSpec(triggerJson: String?): DecisionCheckinSpec? {
        if (triggerJson.isNullOrBlank()) return null
        val obj = runCatching { JSONObject(triggerJson) }.getOrNull() ?: return null
        if (obj.optString("kind") != CHECKIN_KIND) return null
        val recordId = obj.optString("record_id").trim()
        val dueAtMs = obj.optLong("due_at_ms", 0L)
        if (recordId.isEmpty() || dueAtMs <= 0L) return null
        return DecisionCheckinSpec(
            hour = obj.optInt("hour", 20).coerceIn(0, 23),
            minute = obj.optInt("minute", 0).coerceIn(0, 59),
            dueAtMs = dueAtMs,
            snoozeCount = obj.optInt("snooze_count", 0).coerceAtLeast(0),
            entity = obj.optString("entity").ifBlank { ENTITY_ID },
            recordId = recordId,
            decisionTitle = obj.optString("decision_title").ifBlank { "选择记录" },
            originalThesis = obj.optString("original_thesis"),
            decidedAtMs = obj.optLong("decided_at_ms", dueAtMs),
            horizonDays = obj.optInt("horizon_days", 14).coerceAtLeast(1),
        )
    }

    /**
     * Evaluates locally due one-shot `decision_checkin` routines idempotently against
     * `nowMs` and existing runs.
     * - Skips disabled routines and non-`once` schedules.
     * - Skips routines already fired for the current `expectedFireKey` unless an unread/read
     *   persisted run exists for that key (which is surfaced directly).
     * - Skips runs already dismissed or read.
     */
    fun collectActiveCheckinCards(
        routines: List<AgentRoutineItem>,
        runs: List<AgentRoutineRunItem>,
        nowMs: Long,
        dismissedKeys: Set<String> = emptySet(),
    ): List<DecisionCheckinCard> {
        val runsByDedup = runs.associateBy { it.dedupKey }
        val result = mutableListOf<DecisionCheckinCard>()
        for (routine in routines) {
            if (!routine.enabled || routine.cooldownBucket != "once") continue
            val spec = parseTriggerSpec(routine.triggerJson) ?: continue
            val expectedKey = spec.expectedFireKey()
            val dedupKey = expectedDedupKey(routine.routineId, spec.snoozeCount)
            if (dedupKey in dismissedKeys) continue

            val existingRun = runsByDedup[dedupKey]
            if (existingRun != null) {
                if (existingRun.status == "dismissed" || existingRun.status == "read") continue
                result.add(
                    DecisionCheckinCard(
                        routineId = routine.routineId,
                        runId = existingRun.runId,
                        dedupKey = dedupKey,
                        spec = spec,
                        createdAtMs = existingRun.createdAt,
                        isUnread = existingRun.isUnread,
                    ),
                )
                continue
            }

            if (routine.lastFiredKey == expectedKey) continue
            if (nowMs >= spec.dueAtMs) {
                result.add(
                    DecisionCheckinCard(
                        routineId = routine.routineId,
                        runId = null,
                        dedupKey = dedupKey,
                        spec = spec,
                        createdAtMs = spec.dueAtMs,
                        isUnread = true,
                    ),
                )
            }
        }
        return result.sortedByDescending { it.createdAtMs }
    }

    /**
     * Builds fallback `dispatchAgentTool(..., "update_record", ...)` JSON for older
     * `decision_journal` islands that do not yet declare `record_checkin_outcome`.
     */
    fun buildLegacyUpdateRecordArgsJson(
        recordId: String,
        actualOutcome: String,
        reflection: String,
    ): String = JSONObject()
        .put("island_id", ISLAND_ID)
        .put("entity", ENTITY_ID)
        .put("record_id", recordId)
        .put(
            "fields",
            JSONObject()
                .put("actual_outcome", actualOutcome.trim())
                .put("reflection", reflection.trim())
                .put("status", "reviewed"),
        )
        .toString()

    fun scheduledToastMessage(horizonDays: Int, isChinese: Boolean): String = if (isChinese) {
        when (horizonDays) {
            7 -> "已记下，一周后在「自动任务」轻声问你"
            14 -> "已记下，两周后在「自动任务」轻声问你"
            30 -> "已记下，一个月后在「自动任务」轻声问你"
            else -> "已记下，${horizonDays} 天后在「自动任务」轻声问你"
        }
    } else {
        when (horizonDays) {
            7 -> "Noted — I'll check in via Routines in 1 week"
            14 -> "Noted — I'll check in via Routines in 2 weeks"
            30 -> "Noted — I'll check in via Routines in 1 month"
            else -> "Noted — I'll check in via Routines in $horizonDays days"
        }
    }

    fun horizonLabel(days: Int, isChinese: Boolean): String = when (days) {
        0 -> if (isChinese) "不提醒" else "Off"
        7 -> if (isChinese) "1 周后" else "1 week"
        14 -> if (isChinese) "2 周后" else "2 weeks"
        30 -> if (isChinese) "1 个月后" else "1 month"
        else -> if (isChinese) "${days} 天后" else "${days}d"
    }
}
