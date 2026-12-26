package app.holm.agent

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.LocalHolmTheme

/**
 * Item 80 — transparent "this turn used your habits" capsule.
 *
 * Peer to the ShaperSheet `shaper_memory_using` capsule. It is rendered directly
 * in the TalkBar (not only inside ShaperSheet) and opens a panel listing the
 * exact memories injected into this turn, with per-row enable/disable and
 * delete plus an entry point to the full habit manager.
 */
@Composable
fun InjectedMemoryCapsule(
    count: Int,
    isChinese: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    if (count <= 0) return
    val theme = LocalHolmTheme.current
    Surface(
        shape = RoundedCornerShape(999.dp),
        color = theme.accent.copy(alpha = 0.08f),
        border = BorderStroke(1.dp, theme.accent.copy(alpha = 0.30f)),
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(999.dp))
            .clickable(onClick = onClick),
    ) {
        Row(
            modifier = Modifier.padding(start = 12.dp, end = 8.dp, top = 5.dp, bottom = 5.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.AutoAwesome,
                contentDescription = null,
                tint = theme.accent,
                modifier = Modifier.size(14.dp),
            )
            Text(
                text = AgentHumanCopy.memoriesInjectedLabel(count, isChinese),
                style = MaterialTheme.typography.labelMedium,
                color = theme.textSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Icon(
                imageVector = Icons.Rounded.Tune,
                contentDescription = AgentHumanCopy.memoryPanelTitle(isChinese),
                tint = theme.accent,
                modifier = Modifier.size(15.dp),
            )
        }
    }
}

/**
 * Bottom management panel for the memories injected into the current turn.
 * [entries] is the local, editable view state (toggle/delete applied through
 * [AgentMemoryPanel] reducers by the caller); callbacks persist via the session.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun InjectedMemoryPanelSheet(
    entries: List<AgentMemoryPanelEntry>,
    isChinese: Boolean,
    onDismiss: () -> Unit,
    onToggle: (memoryId: String, enabled: Boolean) -> Unit,
    onDelete: (memoryId: String) -> Unit,
    onManageAll: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                text = AgentHumanCopy.memoryPanelTitle(isChinese),
                style = MaterialTheme.typography.titleMedium,
                color = theme.textPrimary,
            )

            if (AgentMemoryPanel.isEmpty(entries)) {
                Text(
                    text = AgentHumanCopy.memoryPanelEmptyLabel(isChinese),
                    style = MaterialTheme.typography.bodyMedium,
                    color = theme.textSecondary,
                )
            } else {
                entries.forEach { entry ->
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = theme.bgSurface,
                        border = BorderStroke(1.dp, theme.border),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = 12.dp, end = 6.dp, top = 8.dp, bottom = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = memoryCategoryLabel(entry.category, isChinese),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = theme.accent,
                                )
                                Text(
                                    text = entry.content,
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = if (entry.enabled) theme.textPrimary else theme.textSecondary,
                                    maxLines = 4,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Switch(
                                checked = entry.enabled,
                                onCheckedChange = { enabled -> onToggle(entry.memoryId, enabled) },
                                modifier = Modifier.semantics {
                                    contentDescription = AgentHumanCopy.memoryToggleContentDescription(
                                        isChinese,
                                        entry.enabled,
                                    )
                                },
                            )
                            IconButton(onClick = { onDelete(entry.memoryId) }) {
                                Icon(
                                    imageVector = Icons.Rounded.Delete,
                                    contentDescription = AgentHumanCopy.deleteInjectedMemoryLabel(isChinese),
                                    tint = theme.danger,
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                        }
                    }
                }
            }

            if (onManageAll != null) {
                TextButton(
                    onClick = {
                        onManageAll()
                        onDismiss()
                    },
                    modifier = Modifier.align(Alignment.End),
                ) {
                    Text(AgentHumanCopy.manageAllHabitsLabel(isChinese))
                }
            }
        }
    }
}

/** Friendly category label; unknown categories collapse to a safe generic word. */
internal fun memoryCategoryLabel(category: String, isChinese: Boolean): String {
    val key = category.lowercase()
    return when {
        key.contains("style") || key.contains("layout") || key == "审美与布局" ->
            if (isChinese) "审美与布局" else "Style & layout"
        key.contains("unit") || key.contains("threshold") ->
            if (isChinese) "单位与阈值" else "Units & thresholds"
        key.contains("instruction") || key.contains("favorite") ->
            if (isChinese) "常用指令" else "Favorite instructions"
        else -> if (isChinese) "习惯" else "Habit"
    }
}
