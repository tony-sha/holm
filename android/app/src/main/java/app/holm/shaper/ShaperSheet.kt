package app.holm.shaper

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.holm.R
import app.holm.primitives.ArenaCallbacks
import app.holm.primitives.ArenaRenderer
import app.holm.theme.LocalHolmTheme
import uniffi.holm_ffi.FfiShapeMode

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ShaperSheet(
    controller: ShaperController,
    activeIslandId: String?,
    initialPrompt: String = "",
    onOpenModelSettings: () -> Unit,
    onCommitApplied: (newIslandId: String) -> Unit,
    onDismiss: () -> Unit,
    onCommitClick: () -> Unit,
) {
    val uiState by controller.state.collectAsState()
    val theme = LocalHolmTheme.current

    var createMode by remember(activeIslandId) { mutableStateOf(activeIslandId == null) }
    var prompt by remember(initialPrompt) { mutableStateOf(initialPrompt) }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Outlined.AutoAwesome, contentDescription = null, tint = theme.accent)
                Spacer(Modifier.width(8.dp))
                Text(stringResource(R.string.shaper_title), style = MaterialTheme.typography.titleLarge)
            }

            if (activeIslandId != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(
                        selected = !createMode,
                        onClick = { createMode = false },
                        label = { Text(stringResource(R.string.shaper_mode_patch)) },
                    )
                    FilterChip(
                        selected = createMode,
                        onClick = { createMode = true },
                        label = { Text(stringResource(R.string.shaper_mode_create)) },
                    )
                }
            }

            OutlinedTextField(
                value = prompt,
                onValueChange = { prompt = it },
                placeholder = { Text(stringResource(R.string.shaper_prompt_hint)) },
                minLines = 3,
                maxLines = 6,
                modifier = Modifier.fillMaxWidth(),
            )

            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(
                    onClick = {
                        val mode = if (createMode || activeIslandId == null) {
                            FfiShapeMode.CreateIsland
                        } else {
                            FfiShapeMode.PatchIsland(activeIslandId, null)
                        }
                        controller.startShape(mode, prompt)
                    },
                    enabled = prompt.isNotBlank() && uiState !is ShaperUiState.Running,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(stringResource(R.string.shaper_run))
                }
                OutlinedButton(onClick = onOpenModelSettings) {
                    Text(stringResource(R.string.menu_model_settings))
                }
            }

            when (val s = uiState) {
                ShaperUiState.Idle -> Unit

                ShaperUiState.MissingModel -> {
                    CapabilityCard(
                        title = stringResource(R.string.shaper_no_model_title),
                        body = stringResource(R.string.shaper_no_model_body),
                        actionLabel = stringResource(R.string.shaper_open_model_settings),
                        onAction = onOpenModelSettings,
                    )
                }

                is ShaperUiState.Running -> {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        modifier = Modifier.padding(vertical = 8.dp),
                    ) {
                        CircularProgressIndicator()
                        Text(
                            text = stringResource(R.string.shaper_running, s.attempt),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }

                is ShaperUiState.Unsupported -> {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(theme.cornerRadius))
                            .background(theme.accent.copy(alpha = 0.08f))
                            .border(1.dp, theme.accent.copy(alpha = 0.35f), RoundedCornerShape(theme.cornerRadius))
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Icon(Icons.Outlined.Info, contentDescription = null, tint = theme.accent)
                            Spacer(Modifier.width(6.dp))
                            Text(
                                text = stringResource(R.string.shaper_unsupported_title),
                                style = MaterialTheme.typography.titleMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                        Text(s.reason, style = MaterialTheme.typography.bodyMedium, color = theme.textSecondary)
                        if (s.alternatives.isNotEmpty()) {
                            Text(
                                stringResource(R.string.shaper_unsupported_note),
                                style = MaterialTheme.typography.labelLarge,
                            )
                            s.alternatives.forEach { alt ->
                                OutlinedButton(
                                    onClick = {
                                        prompt = alt.prompt
                                        val mode = if (createMode || activeIslandId == null) {
                                            FfiShapeMode.CreateIsland
                                        } else {
                                            FfiShapeMode.PatchIsland(activeIslandId, null)
                                        }
                                        controller.startShape(mode, alt.prompt)
                                    },
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Text(alt.label)
                                }
                            }
                        }
                    }
                }

                is ShaperUiState.Failed -> {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(theme.cornerRadius))
                            .background(theme.danger.copy(alpha = 0.08f))
                            .border(1.dp, theme.danger.copy(alpha = 0.4f), RoundedCornerShape(theme.cornerRadius))
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            stringResource(R.string.shaper_failed_title),
                            style = MaterialTheme.typography.titleMedium,
                            color = theme.danger,
                        )
                        Text(s.message, style = MaterialTheme.typography.bodyMedium)
                    }
                }

                is ShaperUiState.PreviewReady -> {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(theme.cornerRadius))
                            .background(theme.bgSurface)
                            .border(1.5.dp, theme.accent, RoundedCornerShape(theme.cornerRadius))
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Text(
                            stringResource(R.string.shaper_preview_title),
                            style = MaterialTheme.typography.titleMedium,
                            color = theme.accent,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(s.summary, style = MaterialTheme.typography.bodyMedium)
                        if (!s.degradationNote.isNullOrBlank()) {
                            Text(
                                s.degradationNote,
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.warning,
                            )
                        }
                        s.changeItems.take(6).forEach { item ->
                            Text(
                                "• ${item.description}",
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.textSecondary,
                            )
                        }
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(8.dp))
                                .background(theme.bgCard)
                                .padding(8.dp),
                        ) {
                            ArenaRenderer(
                                arena = s.previewArena,
                                callbacks = ArenaCallbacks(
                                    onAction = { _, _ -> },
                                    onStateChange = { _, _ -> },
                                ),
                            )
                        }
                        Spacer(Modifier.height(4.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            OutlinedButton(
                                onClick = { controller.discardPreview() },
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(stringResource(R.string.shaper_discard))
                            }
                            Button(
                                onClick = onCommitClick,
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(stringResource(R.string.shaper_apply_changes))
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun CapabilityCard(
    title: String,
    body: String,
    actionLabel: String,
    onAction: () -> Unit,
) {
    val theme = LocalHolmTheme.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(theme.cornerRadius))
            .background(theme.accent.copy(alpha = 0.08f))
            .border(1.dp, theme.accent.copy(alpha = 0.35f), RoundedCornerShape(theme.cornerRadius))
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
        Text(body, style = MaterialTheme.typography.bodyMedium, color = theme.textSecondary)
        TextButton(onClick = onAction) {
            Text(actionLabel)
        }
    }
}
