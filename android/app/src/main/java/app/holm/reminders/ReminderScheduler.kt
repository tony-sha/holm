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
import java.util.concurrent.TimeUnit

/**
 * Pure local WorkManager + NotificationManager reminder scheduler skeleton.
 * Ready to accept schedules computed by Holm Core v0.3.0 `compute_reminder_schedule` once integrated.
 */
object ReminderScheduler {
    const val CHANNEL_ID = "holm_local_reminders"
    private const val PREF_KEYS = "holm_reminder_keys"
    private const val KEY_SET = "scheduled_keys"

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
        val existing = prefs.getStringSet(KEY_SET, emptySet()).orEmpty().toSet()
        val diff = ReminderLogic.reconcile(existing, desiredPlan)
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
                    ),
                )
                .build()
            wm.enqueueUniqueWork(workName(item.dedupKey), ExistingWorkPolicy.REPLACE, request)
        }

        prefs.edit().putStringSet(KEY_SET, desiredPlan.map { it.dedupKey }.toSet()).apply()
    }

    fun cancelAll(context: Context) {
        reconcilePlan(context, emptyList())
    }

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

        val launchIntent = Intent(applicationContext, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            if (!islandId.isNullOrBlank()) {
                val query = if (!viewId.isNullOrBlank()) "?view=$viewId" else ""
                data = Uri.parse("holm://island/$islandId$query")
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

        runCatching {
            NotificationManagerCompat.from(applicationContext).notify(dedup.hashCode(), notification)
        }
        return Result.success()
    }

    companion object {
        const val KEY_TITLE = "title"
        const val KEY_BODY = "body"
        const val KEY_ISLAND_ID = "island_id"
        const val KEY_VIEW_ID = "view_id"
        const val KEY_DEDUP = "dedup_key"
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
            ReminderScheduler.ensureNotificationChannel(context)
            val app = context.applicationContext as? app.holm.HolmApplication ?: return
            runCatching {
                val items = app.engine.computeReminderSchedule()
                    .map { item ->
                        ReminderPlanItem(
                            dedupKey = item.dedupKey,
                            islandId = item.islandId,
                            viewId = item.targetViewId,
                            title = item.title,
                            body = item.body,
                            triggerAtMs = item.fireAtMs,
                        )
                    }
                ReminderScheduler.reconcilePlan(context, items)
            }
        }
    }
}
