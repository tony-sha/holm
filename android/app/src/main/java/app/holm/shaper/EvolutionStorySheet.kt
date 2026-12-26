package app.holm.shaper

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.holm.ui.HolmReducedMotion
import app.holm.ui.RevisionHistoryCopy
import app.holm.ui.rememberHolmReducedMotion
import uniffi.holm_ffi.FfiEvolutionFrame
import java.util.Locale
import kotlin.math.roundToInt

/**
 * Horizontal growth-rings evolution filmstrip sheet ("小岛演变胶片").
 *
 * Parity with Apple `EvolutionStoryView.swift`:
 * - Strictly `dp` layout values (INV-11)
 * - Zero raw field names or technical jargon (INV-5)
 * - Respects `rememberHolmReducedMotion()` (INV-11)
 * - Defaults "分叉为新岛" to 0 real records (`copyRecords = false`)
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EvolutionStorySheet(
    islandName: String,
    frames: List<FfiEvolutionFrame>,
    isChinese: Boolean,
    errorMessage: String? = null,
    onForkRevision: (revId: String, newName: String, copyRecords: Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    val reduceMotion = rememberHolmReducedMotion()
    val fadeMs = HolmReducedMotion.durationMillis(140, reduceMotion)

    val initialIndex = remember(frames) {
        val headIdx = frames.indexOfFirst { it.isHead }
        if (headIdx >= 0) headIdx else (frames.size - 1).coerceAtLeast(0)
    }
    var selectedIndex by remember(frames) { mutableIntStateOf(initialIndex) }
    var showForkDialog by remember { mutableStateOf(false) }
    var forkNameDraft by remember { mutableStateOf("") }
    var copyRecords by remember { mutableStateOf(false) }

    val selectedFrame = frames.getOrNull(selectedIndex)

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = if (isChinese) "小岛演变胶片" else "Evolution Story",
                    style = MaterialTheme.typography.titleLarge,
                )
                TextButton(onClick = onDismiss) {
                    Text(if (isChinese) "完成" else "Done")
                }
            }

            if (frames.isEmpty()) {
                Text(
                    text = if (isChinese) "对小岛的每一次调整都会自动留存成一帧。" else "Changes to this island will appear here.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = 24.dp),
                )
            } else {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = if (isChinese) "成长年轮" else "Growth Rings",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        text = if (isChinese) {
                            "第 ${selectedIndex + 1} / ${frames.size} 帧"
                        } else {
                            "Frame ${selectedIndex + 1} of ${frames.size}"
                        },
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                // Horizontal growth-ring nodes.
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    frames.forEachIndexed { idx, frame ->
                        val selected = idx == selectedIndex
                        val badge = when {
                            frame.isHead -> if (isChinese) "当前" else "Now"
                            idx == 0 -> if (isChinese) "起点" else "Start"
                            else -> "#${idx + 1}"
                        }
                        Column(
                            modifier = Modifier
                                .clip(RoundedCornerShape(10.dp))
                                .background(
                                    if (selected) {
                                        MaterialTheme.colorScheme.primaryContainer
                                    } else {
                                        MaterialTheme.colorScheme.surfaceVariant
                                    }
                                )
                                .clickable { selectedIndex = idx }
                                .padding(horizontal = 12.dp, vertical = 8.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(if (selected) 12.dp else 8.dp)
                                    .clip(CircleShape)
                                    .background(
                                        if (selected) {
                                            MaterialTheme.colorScheme.primary
                                        } else {
                                            MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.4f)
                                        }
                                    ),
                            )
                            Text(
                                text = badge,
                                style = MaterialTheme.typography.labelSmall,
                                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                            )
                        }
                    }
                }

                if (frames.size > 1) {
                    Slider(
                        value = selectedIndex.toFloat(),
                        onValueChange = { raw ->
                            selectedIndex = raw.roundToInt().coerceIn(0, frames.size - 1)
                        },
                        valueRange = 0f..(frames.size - 1).toFloat(),
                        steps = (frames.size - 2).coerceAtLeast(0),
                    )
                }

                if (selectedFrame != null) {
                    androidx.compose.animation.AnimatedContent(
                        targetState = selectedFrame,
                        transitionSpec = {
                            androidx.compose.animation.fadeIn(
                                animationSpec = androidx.compose.animation.core.tween(fadeMs)
                            ) togetherWith androidx.compose.animation.fadeOut(
                                animationSpec = androidx.compose.animation.core.tween(fadeMs)
                            )
                        },
                        label = "evolution_frame_transition",
                    ) { frame ->
                    Surface(
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(16.dp),
                        tonalElevation = 2.dp,
                    ) {
                        Column(
                            modifier = Modifier.padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    // Item111 I-HISTORY-COPY-01: never show raw
                                    // engineering summaries (agent_loop / raw
                                    // theme ids) in the growth timeline.
                                    text = RevisionHistoryCopy.summarize(
                                        raw = frame.summary,
                                        isEnglish = !isChinese,
                                    ),
                                    style = MaterialTheme.typography.titleMedium,
                                    fontWeight = FontWeight.SemiBold,
                                    modifier = Modifier.weight(1f),
                                )
                                if (frame.isHead) {
                                    Spacer(modifier = Modifier.width(8.dp))
                                    Text(
                                        text = if (isChinese) "当前" else "Current",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.primary,
                                        modifier = Modifier
                                            .clip(CircleShape)
                                            .background(MaterialTheme.colorScheme.primaryContainer)
                                            .padding(horizontal = 8.dp, vertical = 3.dp),
                                    )
                                }
                            }

                            Text(
                                // Zero/invalid epochs render as the built-in
                                // label instead of 1970-01-01.
                                text = RevisionHistoryCopy.timestampText(
                                    createdAtMs = frame.createdAt,
                                    isEnglish = !isChinese,
                                    locale = Locale.getDefault(),
                                ),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )

                            HorizontalDivider()

                            Text(
                                text = if (isChinese) "本帧变化" else "What changed",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )

                            if (frame.changeLines.isEmpty()) {
                                Text(
                                    text = if (isChinese) "保存了当前结构快照。" else "Initial snapshot saved.",
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            } else {
                                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    frame.changeLines.forEach { line ->
                                        Row(
                                            verticalAlignment = Alignment.Top,
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        ) {
                                            Box(
                                                modifier = Modifier
                                                    .padding(top = 7.dp)
                                                    .size(5.dp)
                                                    .clip(CircleShape)
                                                    .background(MaterialTheme.colorScheme.primary),
                                            )
                                            Text(
                                                text = line,
                                                style = MaterialTheme.typography.bodyMedium,
                                            )
                                        }
                                    }
                                }
                            }

                            Spacer(modifier = Modifier.height(4.dp))
                            Button(
                                onClick = {
                                    forkNameDraft = if (isChinese) "$islandName 副本" else "$islandName Copy"
                                    copyRecords = false
                                    showForkDialog = true
                                },
                                modifier = Modifier.align(Alignment.End),
                            ) {
                                Text(if (isChinese) "分叉为新岛" else "Branch as new island")
                            }
                        }
                    }
                    }
                }
            }

            if (!errorMessage.isNullOrBlank()) {
                Text(
                    text = errorMessage,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }
        }
    }

    if (showForkDialog && selectedFrame != null) {
        AlertDialog(
            onDismissRequest = { showForkDialog = false },
            title = { Text(if (isChinese) "分叉为新岛" else "Branch as new island") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    OutlinedTextField(
                        value = forkNameDraft,
                        onValueChange = { forkNameDraft = it },
                        label = { Text(if (isChinese) "新小岛名称" else "New island name") },
                        singleLine = true,
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = if (isChinese) "同时复制当前记录" else "Also copy current records",
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.weight(1f),
                        )
                        Switch(
                            checked = copyRecords,
                            onCheckedChange = { copyRecords = it },
                        )
                    }
                    Text(
                        text = if (isChinese) {
                            "原小岛不会做任何改动；默认创建纯净新岛（不含真实记录）。"
                        } else {
                            "The original island stays untouched. Defaults to a clean island with 0 records."
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            confirmButton = {
                TextButton(
                    enabled = forkNameDraft.trim().isNotEmpty(),
                    onClick = {
                        val trimmed = forkNameDraft.trim()
                        showForkDialog = false
                        onForkRevision(selectedFrame.revId, trimmed, copyRecords)
                    },
                ) {
                    Text(if (isChinese) "创建新岛" else "Create")
                }
            },
            dismissButton = {
                TextButton(onClick = { showForkDialog = false }) {
                    Text(if (isChinese) "取消" else "Cancel")
                }
            },
        )
    }
}
