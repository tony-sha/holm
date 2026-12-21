package app.holm.reminders

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.holm.R
import app.holm.core.HolmAndroidEngine
import app.holm.core.SecureKeyStore

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RemindersSheet(
    engine: HolmAndroidEngine,
    keyStore: SecureKeyStore,
    onRequestNotificationPermission: () -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val initialPrefs = remember { runCatching { engine.getReminderPrefs() }.getOrNull() }
    var enabled by remember { mutableStateOf(initialPrefs?.enabled ?: keyStore.getRemindersEnabled()) }
    var quietHours by remember {
        mutableStateOf(
            if (initialPrefs?.quietStartMin != null && initialPrefs.quietEndMin != null) {
                initialPrefs.quietStartMin!! to initialPrefs.quietEndMin!!
            } else {
                keyStore.getQuietHours()
            },
        )
    }
    var status by remember { mutableStateOf<String?>(null) }
    val hasPerm = ReminderScheduler.hasNotificationPermission(context)
    val reconciledLabel = stringResource(R.string.reminders_scheduled_count)

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(stringResource(R.string.reminders_title), style = MaterialTheme.typography.titleLarge)
            Text(
                stringResource(R.string.reminders_permission_note),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(stringResource(R.string.reminders_enable), style = MaterialTheme.typography.bodyLarge)
                Switch(
                    checked = enabled,
                    onCheckedChange = { checked ->
                        enabled = checked
                        keyStore.setRemindersEnabled(checked)
                        runCatching {
                            engine.setReminderPrefs(
                                enabled = checked,
                                quietStartMin = quietHours.first,
                                quietEndMin = quietHours.second,
                            )
                        }
                        if (checked && !hasPerm) {
                            onRequestNotificationPermission()
                        } else if (!checked) {
                            ReminderScheduler.cancelAll(context)
                        }
                    },
                )
            }

            if (!hasPerm) {
                Text(
                    stringResource(R.string.reminders_permission_denied),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                )
                OutlinedButton(
                    onClick = onRequestNotificationPermission,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.reminders_request_permission))
                }
            }

            Text(
                "${stringResource(R.string.reminders_quiet_hours)}: " +
                    "${ReminderLogic.formatMinutes(quietHours.first)} – ${ReminderLogic.formatMinutes(quietHours.second)}",
                style = MaterialTheme.typography.bodyMedium,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = {
                        quietHours = (22 * 60) to (8 * 60)
                        keyStore.setQuietHours(quietHours.first, quietHours.second)
                        runCatching {
                            engine.setReminderPrefs(
                                enabled = enabled,
                                quietStartMin = quietHours.first,
                                quietEndMin = quietHours.second,
                            )
                        }
                    },
                    modifier = Modifier.weight(1f),
                ) {
                    Text("22:00 – 08:00")
                }
                OutlinedButton(
                    onClick = {
                        quietHours = (23 * 60) to (7 * 60)
                        keyStore.setQuietHours(quietHours.first, quietHours.second)
                        runCatching {
                            engine.setReminderPrefs(
                                enabled = enabled,
                                quietStartMin = quietHours.first,
                                quietEndMin = quietHours.second,
                            )
                        }
                    },
                    modifier = Modifier.weight(1f),
                ) {
                    Text("23:00 – 07:00")
                }
            }

            Text(
                stringResource(R.string.reminders_ffi_note),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            Button(
                onClick = {
                    ReminderScheduler.ensureNotificationChannel(context)
                    if (!enabled) {
                        ReminderScheduler.cancelAll(context)
                        status = reconciledLabel
                    } else {
                        val items = runCatching {
                            engine.computeReminderSchedule().map { item ->
                                ReminderPlanItem(
                                    dedupKey = item.dedupKey,
                                    islandId = item.islandId,
                                    viewId = item.targetViewId,
                                    title = item.title,
                                    body = item.body,
                                    triggerAtMs = item.fireAtMs,
                                )
                            }
                        }.getOrDefault(emptyList())
                        ReminderScheduler.reconcilePlan(context, items)
                        status = "$reconciledLabel (${items.size})"
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.reminders_reconcile))
            }

            if (!status.isNullOrBlank()) {
                Text(status.orEmpty(), style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}
