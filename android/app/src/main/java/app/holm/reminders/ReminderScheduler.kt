package app.holm.reminders

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import app.holm.MainActivity
import app.holm.R
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import org.json.JSONObject
import java.util.concurrent.TimeUnit

/**
 * Pure local WorkManager + NotificationManager reminder scheduler.
 * Persists content fingerprints and island ownership so timezone/quiet-hours/copy shifts
 * force WorkManager rescheduling and island deletion cancels stale jobs immediately.
 */
object ReminderScheduler {
    const val CHANNEL_ID = "holm_local_reminders"
    private const val PREF_KEYS = "holm_reminder_keys"
    private const val KEY_SET = "scheduled_keys"
    private const val KEY_FINGERPRINTS = "scheduled_fingerprints_json"
    private const val KEY_ISLAND_MAP = "scheduled_island_map_json"
    private const val KEY_IDENTIFIER_MAP = "scheduled_identifier_map_json"

    fun ensureNotificationChannel(context: Context) {
        val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            CHANNEL_ID,
            context.getString(R.string.reminders_channel_name),
            NotificationManager.IMPORTANCE_DEFAULT,
        ).apply {
            description = context.getString(R.string.reminders_channel_desc)
        }
        manager.createNotificationChannel(channel)
    }

    fun hasNotificationPermission(context: Context): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
                PackageManager.PERMISSION_GRANTED
        } else {
            NotificationManagerCompat.from(context).areNotificationsEnabled()
        }
    }

    fun reconcilePlan(context: Context, desiredPlan: List<ReminderPlanItem>, nowMs: Long = System.currentTimeMillis()) {
        val prefs = context.getSharedPreferences(PREF_KEYS, Context.MODE_PRIVATE)
        val existingFingerprints = readStringMap(prefs.getString(KEY_FINGERPRINTS, null))
        // Seed fingerprints map from legacy key-set if upgrading from older builds.
        val legacyKeys = prefs.getStringSet(KEY_SET, emptySet()).orEmpty()
        val effectiveFingerprints = if (existingFingerprints.isEmpty() && legacyKeys.isNotEmpty()) {
            legacyKeys.associateWith { "" }
        } else {
            existingFingerprints
        }

        val diff = ReminderLogic.reconcile(effectiveFingerprints, desiredPlan)
        val wm = WorkManager.getInstance(context.applicationContext)

        for (staleKey in diff.toCancelKeys) {
            wm.cancelUniqueWork(workName(staleKey))
        }

        for (item in diff.toSchedule) {
            val delayMs = (item.triggerAtMs - nowMs).coerceAtLeast(0L)
            val request = OneTimeWorkRequestBuilder<ReminderWorker>()
                .setInitialDelay(delayMs, TimeUnit.MILLISECONDS)
                .setInputData(
                    workDataOf(
                        ReminderWorker.KEY_TITLE to item.title,
                        ReminderWorker.KEY_BODY to item.body,
                        ReminderWorker.KEY_ISLAND_ID to item.islandId,
                        ReminderWorker.KEY_VIEW_ID to item.viewId,
                        ReminderWorker.KEY_DEDUP to item.dedupKey,
                        ReminderWorker.KEY_IDENTIFIER to item.identifier,
                    ),
                )
                .build()
            wm.enqueueUniqueWork(workName(item.dedupKey), ExistingWorkPolicy.REPLACE, request)
        }

        val nextFingerprints = desiredPlan.associate { it.dedupKey to ReminderLogic.fingerprint(it) }
        val nextIslandMap = desiredPlan.associate { it.dedupKey to it.islandId }
        val nextIdentifierMap = desiredPlan.associate { it.dedupKey to it.identifier }
        prefs.edit()
            .putStringSet(KEY_SET, desiredPlan.map { it.dedupKey }.toSet())
            .putString(KEY_FINGERPRINTS, writeStringMap(nextFingerprints))
            .putString(KEY_ISLAND_MAP, writeStringMap(nextIslandMap))
            .putString(KEY_IDENTIFIER_MAP, writeStringMap(nextIdentifierMap))
            .apply()
    }

    /**
     * Reconciles WorkManager notifications directly against Rust's unified reminder plan
     * (including `holm.rem.routine.*` entries from SQLite v8).
     *
     * Must be invoked off the main thread (e.g. `Dispatchers.IO`).
     */
    fun reconcileFromEngine(
        context: Context,
        engine: app.holm.core.HolmAndroidEngine,
        nowMs: Long = System.currentTimeMillis(),
    ): List<ReminderPlanItem> {
        ensureNotificationChannel(context)
        val items = runCatching {
            engine.computeReminderSchedule(nowMs = nowMs).map { item ->
                ReminderPlanItem(
                    dedupKey = item.dedupKey,
                    islandId = item.islandId,
                    viewId = item.targetViewId,
                    title = item.title,
                    body = item.body,
                    triggerAtMs = item.fireAtMs,
                    identifier = item.identifier,
                )
            }
        }.getOrDefault(emptyList())
        reconcilePlan(context, items, nowMs)
        return items
    }

    fun cancelForIsland(context: Context, islandId: String) {
        if (islandId.isBlank() || islandId == ReminderLogic.GLOBAL_SCOPE_ID) return
        val prefs = context.getSharedPreferences(PREF_KEYS, Context.MODE_PRIVATE)
        val islandMap = readStringMap(prefs.getString(KEY_ISLAND_MAP, null))
        val toCancel = ReminderLogic.keysForIsland(islandMap, islandId)
        if (toCancel.isEmpty()) return

        val wm = WorkManager.getInstance(context.applicationContext)
        for (key in toCancel) {
            wm.cancelUniqueWork(workName(key))
        }

        val remainingFingerprints = readStringMap(prefs.getString(KEY_FINGERPRINTS, null)) - toCancel
        val remainingIslandMap = islandMap - toCancel
        val remainingIdentifierMap = readStringMap(prefs.getString(KEY_IDENTIFIER_MAP, null)) - toCancel
        val remainingKeys = prefs.getStringSet(KEY_SET, emptySet()).orEmpty() - toCancel
        prefs.edit()
            .putStringSet(KEY_SET, remainingKeys)
            .putString(KEY_FINGERPRINTS, writeStringMap(remainingFingerprints))
            .putString(KEY_ISLAND_MAP, writeStringMap(remainingIslandMap))
            .putString(KEY_IDENTIFIER_MAP, writeStringMap(remainingIdentifierMap))
            .apply()
    }

    fun cancelAll(context: Context) {
        reconcilePlan(context, emptyList())
    }

    private fun readStringMap(raw: String?): Map<String, String> {
        if (raw.isNullOrBlank()) return emptyMap()
        return runCatching {
            val obj = JSONObject(raw)
            buildMap {
                obj.keys().forEach { key -> put(key, obj.optString(key, "")) }
            }
        }.getOrDefault(emptyMap())
    }

    private fun writeStringMap(map: Map<String, String>): String =
        JSONObject().apply {
            map.forEach { (k, v) -> put(k, v) }
        }.toString()

    private fun workName(dedupKey: String): String = "holm_reminder_$dedupKey"
}

class ReminderWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        if (!ReminderScheduler.hasNotificationPermission(applicationContext)) {
            return Result.success()
        }
        ReminderScheduler.ensureNotificationChannel(applicationContext)

        val title = inputData.getString(KEY_TITLE) ?: applicationContext.getString(R.string.app_name)
        val body = inputData.getString(KEY_BODY).orEmpty()
        val islandId = inputData.getString(KEY_ISLAND_ID)
        val viewId = inputData.getString(KEY_VIEW_ID)
        val dedup = inputData.getString(KEY_DEDUP) ?: "default"
        val identifier = inputData.getString(KEY_IDENTIFIER).orEmpty()

        val launchIntent = Intent(applicationContext, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            data = when {
                ReminderLogic.isRoutineIdentifier(identifier) &&
                    (islandId.isNullOrBlank() || islandId == ReminderLogic.GLOBAL_SCOPE_ID) ->
                    Uri.parse("holm://routines")
                !islandId.isNullOrBlank() && islandId != ReminderLogic.GLOBAL_SCOPE_ID -> {
                    val query = if (!viewId.isNullOrBlank()) "?view=$viewId" else ""
                    Uri.parse("holm://island/$islandId$query")
                }
                else -> Uri.parse("holm://routines")
            }
        }
        val pendingIntent = PendingIntent.getActivity(
            applicationContext,
            dedup.hashCode(),
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val notification = NotificationCompat.Builder(applicationContext, ReminderScheduler.CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_holm_logo)
            .setContentTitle(title)
            .setContentText(body)
            .setAutoCancel(true)
            .setContentIntent(pendingIntent)
            .build()

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(
                applicationContext,
                Manifest.permission.POST_NOTIFICATIONS,
            ) != PackageManager.PERMISSION_GRANTED
        ) {
            return Result.success()
        }
        try {
            NotificationManagerCompat.from(applicationContext).notify(dedup.hashCode(), notification)
        } catch (_: SecurityException) {
            // Permission may be revoked between the check and notify().
        }
        return Result.success()
    }

    companion object {
        const val KEY_TITLE = "title"
        const val KEY_BODY = "body"
        const val KEY_ISLAND_ID = "island_id"
        const val KEY_VIEW_ID = "view_id"
        const val KEY_DEDUP = "dedup_key"
        const val KEY_IDENTIFIER = "identifier"
    }
}

class ReminderBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val action = intent.action ?: return
        if (
            action == Intent.ACTION_BOOT_COMPLETED ||
            action == Intent.ACTION_TIMEZONE_CHANGED ||
            action == Intent.ACTION_TIME_CHANGED
        ) {
            val appContext = context.applicationContext
            ReminderScheduler.ensureNotificationChannel(appContext)
            val app = appContext as? app.holm.HolmApplication ?: return
            val pendingResult = goAsync()
            CoroutineScope(Dispatchers.IO).launch {
                try {
                    ReminderScheduler.reconcileFromEngine(appContext, app.engine)
                } finally {
                    pendingResult.finish()
                }
            }
        }
    }
}
