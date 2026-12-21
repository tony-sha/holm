package app.holm.sync

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import app.holm.R
import app.holm.core.HolmAndroidEngine
import app.holm.core.WebDavConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SyncSettingsSheet(
    engine: HolmAndroidEngine,
    coordinator: SyncCoordinator,
    onExportBlobClick: (includeGlobalPrefsV2: Boolean) -> Unit,
    onImportBlobClick: () -> Unit,
    onSyncCompleted: () -> Unit,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var keyBundle by remember { mutableStateOf(engine.describeStoredSyncKey()) }
    var importInput by remember { mutableStateOf("") }
    var pendingOps by remember { mutableStateOf(runCatching { engine.syncPendingPushCount() }.getOrDefault(0uL)) }

    val initialDav = remember { engine.keyStore.getWebDavConfig() }
    var webDavUrl by remember { mutableStateOf(initialDav.url) }
    var webDavUser by remember { mutableStateOf(initialDav.username) }
    var webDavPass by remember { mutableStateOf(initialDav.password) }
    var includeV2 by remember { mutableStateOf(initialDav.includeGlobalPrefsV2) }
    var statusText by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }

    val doneFmt = stringResource(R.string.sync_done)

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(stringResource(R.string.sync_title), style = MaterialTheme.typography.titleLarge)
            Text(
                stringResource(R.string.sync_local_only_note),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )

            Text(
                stringResource(R.string.sync_pending_ops, pendingOps.toLong()),
                style = MaterialTheme.typography.bodyMedium,
            )

            if (keyBundle != null) {
                Text(
                    stringResource(R.string.sync_fingerprint, keyBundle!!.keyFingerprintHex.take(16)),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.primary,
                )
            } else {
                Button(
                    onClick = {
                        runCatching { engine.generateSyncIdentity() }
                            .onSuccess {
                                keyBundle = it
                                statusText = "Identity generated (${it.keyFingerprintHex.take(12)})"
                            }
                            .onFailure { statusText = it.message }
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(stringResource(R.string.sync_generate_key))
                }
            }

            OutlinedTextField(
                value = importInput,
                onValueChange = { importInput = it },
                label = { Text(stringResource(R.string.sync_import_key_hint)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedButton(
                onClick = {
                    runCatching { engine.importSyncKeyMaterial(importInput.trim()) }
                        .onSuccess {
                            keyBundle = it
                            importInput = ""
                            statusText = "Key imported (${it.keyFingerprintHex.take(12)})"
                        }
                        .onFailure { statusText = it.message }
                },
                enabled = importInput.isNotBlank(),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.sync_import_key))
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(stringResource(R.string.sync_include_v2_prefs), style = MaterialTheme.typography.bodyMedium)
                Switch(checked = includeV2, onCheckedChange = { includeV2 = it })
            }

            OutlinedTextField(
                value = webDavUrl,
                onValueChange = { webDavUrl = it },
                label = { Text(stringResource(R.string.sync_webdav_url)) },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = webDavUser,
                    onValueChange = { webDavUser = it },
                    label = { Text(stringResource(R.string.sync_webdav_user)) },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                OutlinedTextField(
                    value = webDavPass,
                    onValueChange = { webDavPass = it },
                    label = { Text(stringResource(R.string.sync_webdav_pass)) },
                    visualTransformation = PasswordVisualTransformation(),
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
            }

            Button(
                onClick = {
                    val cfg = WebDavConfig(webDavUrl, webDavUser, webDavPass, includeV2)
                    engine.keyStore.saveWebDavConfig(cfg)
                    busy = true
                    statusText = null
                    scope.launch {
                        runCatching { coordinator.syncWithWebDav(cfg) }
                            .onSuccess { res ->
                                pendingOps = runCatching { engine.syncPendingPushCount() }.getOrDefault(0uL)
                                statusText = String.format(doneFmt, res.appliedOps.toLong(), res.pushedBlobs)
                                onSyncCompleted()
                            }
                            .onFailure { statusText = it.message }
                        busy = false
                    }
                },
                enabled = !busy && keyBundle != null && webDavUrl.isNotBlank(),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.sync_now))
            }

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(
                    onClick = { onExportBlobClick(includeV2) },
                    enabled = keyBundle != null,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.sync_export_blob))
                }
                OutlinedButton(
                    onClick = onImportBlobClick,
                    enabled = keyBundle != null,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.sync_import_blob))
                }
            }

            OutlinedButton(
                onClick = {
                    scope.launch {
                        val rescanned = withContext(Dispatchers.IO) {
                            runCatching { engine.syncRescanQuarantinedV2Once() }.getOrDefault(emptyList())
                        }
                        statusText = "Rescanned v2 quarantined blobs: ${rescanned.size}"
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(stringResource(R.string.sync_rescan_v2))
            }

            if (!statusText.isNullOrBlank()) {
                Text(statusText.orEmpty(), style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}
