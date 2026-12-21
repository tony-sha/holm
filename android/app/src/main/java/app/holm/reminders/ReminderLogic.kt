package app.holm.reminders

data class ReminderPlanItem(
    val dedupKey: String,
    val islandId: String,
    val title: String,
    val body: String,
    val triggerAtMs: Long,
    val viewId: String? = null,
)

data class ReminderReconcileDiff(
    val toSchedule: List<ReminderPlanItem>,
    val toCancelKeys: Set<String>,
)

/**
 * Pure Kotlin reminder diff-reconcile and quiet-hours math for unit testing.
 * Mirrors docs/v0.3.0-design.md §5.2.
 */
object ReminderLogic {
    /**
     * Stable content fingerprint capturing fire time and visible copy so timezone shifts,
     * quiet-hours changes, or edited titles/bodies force WorkManager rescheduling.
     */
    fun fingerprint(item: ReminderPlanItem): String =
        "${item.triggerAtMs}|${item.title.length}:${item.title.hashCode()}|${item.body.length}:${item.body.hashCode()}|${item.viewId.orEmpty()}"

    fun reconcile(
        currentlyScheduledKeys: Set<String>,
        desiredPlan: List<ReminderPlanItem>,
    ): ReminderReconcileDiff {
        val desiredKeys = desiredPlan.map { it.dedupKey }.toSet()
        val toCancel = currentlyScheduledKeys - desiredKeys
        val toSchedule = desiredPlan.filter { it.dedupKey !in currentlyScheduledKeys }
        return ReminderReconcileDiff(
            toSchedule = toSchedule,
            toCancelKeys = toCancel,
        )
    }

    fun reconcile(
        currentlyScheduledFingerprints: Map<String, String>,
        desiredPlan: List<ReminderPlanItem>,
    ): ReminderReconcileDiff {
        val desiredKeys = desiredPlan.map { it.dedupKey }.toSet()
        val toCancel = currentlyScheduledFingerprints.keys - desiredKeys
        val toSchedule = desiredPlan.filter { item ->
            val prevFp = currentlyScheduledFingerprints[item.dedupKey]
            prevFp == null || prevFp != fingerprint(item)
        }
        return ReminderReconcileDiff(
            toSchedule = toSchedule,
            toCancelKeys = toCancel,
        )
    }

    /**
     * Returns all scheduled dedupKeys associated with [islandId] so island deletion can
     * immediately cancel every residual WorkManager job without waiting for a full sync.
     */
    fun keysForIsland(
        keyToIsland: Map<String, String>,
        islandId: String,
    ): Set<String> = keyToIsland.filterValues { it == islandId }.keys

    fun isInQuietHours(
        minuteOfDay: Int,
        quietStartMin: Int,
        quietEndMin: Int,
    ): Boolean {
        val m = ((minuteOfDay % 1440) + 1440) % 1440
        val start = quietStartMin.coerceIn(0, 1439)
        val end = quietEndMin.coerceIn(0, 1439)
        if (start == end) return false
        return if (start < end) {
            m in start until end
        } else {
            m >= start || m < end
        }
    }

    fun formatMinutes(totalMinutes: Int): String {
        val m = ((totalMinutes % 1440) + 1440) % 1440
        val h = m / 60
        val min = m % 60
        return String.format("%02d:%02d", h, min)
    }
}
