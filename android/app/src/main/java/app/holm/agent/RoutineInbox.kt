package app.holm.agent

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.NotificationsActive
import androidx.compose.material.icons.automirrored.outlined.FactCheck
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.LocalHolmTheme
import org.json.JSONArray
import org.json.JSONObject
import uniffi.holm_ffi.FfiUpsertAgentRoutineInput
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.UUID

/**
 * Compact top briefing banner shown in Today Space or when unread briefings arrive.
 */
@Composable
fun RoutineBriefingStrip(
    unreadCount: Int,
    latestTitle: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    isChinese: Boolean = true,
) {
    if (unreadCount <= 0) return
    val theme = LocalHolmTheme.current
    val shape = RoundedCornerShape(14.dp)

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .clickable(onClick = onClick),
        shape = shape,
        color = theme.accent.copy(alpha = 0.10f),
        border = BorderStroke(1.dp, theme.accent.copy(alpha = 0.28f)),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(28.dp)
                    .clip(CircleShape)
                    .background(theme.accent.copy(alpha = 0.18f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = Icons.Outlined.NotificationsActive,
                    contentDescription = null,
                    tint = theme.accent,
                    modifier = Modifier.size(16.dp),
                )
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = if (isChinese) "$unreadCount 条未读简报" else "$unreadCount unread briefings",
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.SemiBold,
                    color = theme.textPrimary,
                )
                if (!latestTitle.isNullOrBlank()) {
                    Text(
                        text = latestTitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = theme.textSecondary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Text(
                text = if (isChinese) "查看" else "Open",
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
                color = theme.accent,
            )
        }
    }
}

/**
 * Strictly read-only proactive briefing inbox and local schedule manager sheet.
 * Every rule is hard-locked to read-only at both DB (`CHECK (read_only = 1)`) and Rust boundary.
 * Zero engineering jargon in UI copy.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RoutineInboxSheet(
    runs: List<AgentRoutineRunItem>,
    routines: List<AgentRoutineItem>,
    activeIslandId: String?,
    activeIslandName: String?,
    onPreviewEdit: (AgentRoutineRunItem) -> Unit,
    onConvertToTodo: (AgentRoutineRunItem) -> Unit,
    onUpdateRunStatus: (runId: String, status: String) -> Unit,
    onPinMiniWidget: (MiniWidgetPayload) -> Unit,
    onUpsertRoutine: (FfiUpsertAgentRoutineInput) -> Unit,
    onToggleRoutineEnabled: (routineId: String, enabled: Boolean) -> Unit,
    onDeleteRoutine: (routineId: String) -> Unit,
    onDismiss: () -> Unit,
    isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
) {
    val theme = LocalHolmTheme.current
    var selectedTab by remember { mutableIntStateOf(0) }
    var showCreateForm by remember { mutableStateOf(false) }

    val timeFmt = remember { SimpleDateFormat("MM-dd HH:mm", Locale.getDefault()) }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp)
                .padding(bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = if (isChinese) "例行简报" else "Briefings",
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = theme.textPrimary,
                    )
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Shield,
                            contentDescription = null,
                            tint = theme.positive,
                            modifier = Modifier.size(13.dp),
                        )
                        Text(
                            text = if (isChinese) "本地只读保护 · 不擅自修改记录" else "Read-only locally · never edits your entries",
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.textSecondary,
                        )
                    }
                }
                IconButton(onClick = onDismiss) {
                    Icon(
                        imageVector = Icons.Outlined.Close,
                        contentDescription = if (isChinese) "关闭" else "Close",
                    )
                }
            }

            val unreadCount = runs.count { it.isUnread }
            TabRow(selectedTabIndex = selectedTab) {
                Tab(
                    selected = selectedTab == 0,
                    onClick = { selectedTab = 0 },
                    text = {
                        Text(
                            if (isChinese) {
                                if (unreadCount > 0) "简报箱 ($unreadCount)" else "简报箱"
                            } else {
                                if (unreadCount > 0) "Inbox ($unreadCount)" else "Inbox"
                            },
                        )
                    },
                )
                Tab(
                    selected = selectedTab == 1,
                    onClick = { selectedTab = 1 },
                    text = {
                        Text(if (isChinese) "定时规则 (${routines.size})" else "Schedules (${routines.size})")
                    },
                )
            }

            if (selectedTab == 0) {
                val visibleRuns = runs.filter { it.status != "dismissed" }
                if (visibleRuns.isEmpty()) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 28.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Text(
                                text = if (isChinese) "暂时没有新的简报" else "All caught up",
                                style = MaterialTheme.typography.titleMedium,
                                color = theme.textPrimary,
                            )
                            Text(
                                text = if (isChinese) "可以在「定时规则」里设一个每周小结或阈值提醒。" else "Add a weekly recap or threshold rule in Schedules.",
                                style = MaterialTheme.typography.bodySmall,
                                color = theme.textSecondary,
                            )
                        }
                    }
                } else {
                    LazyColumn(
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        items(visibleRuns, key = { it.runId }) { run ->
                            val cardShape = RoundedCornerShape(14.dp)
                            Surface(
                                shape = cardShape,
                                color = theme.bgCard,
                                border = BorderStroke(
                                    1.dp,
                                    if (run.isUnread) theme.accent.copy(alpha = 0.45f) else theme.border,
                                ),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(cardShape),
                            ) {
                                Column(
                                    modifier = Modifier.padding(14.dp),
                                    verticalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                    ) {
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                                            modifier = Modifier.weight(1f),
                                        ) {
                                            if (run.isUnread) {
                                                Box(
                                                    modifier = Modifier
                                                        .size(8.dp)
                                                        .clip(CircleShape)
                                                        .background(theme.accent),
                                                )
                                            }
                                            Text(
                                                text = run.title,
                                                style = MaterialTheme.typography.titleSmall,
                                                fontWeight = FontWeight.SemiBold,
                                                color = theme.textPrimary,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                        Text(
                                            text = timeFmt.format(Date(run.createdAt)),
                                            style = MaterialTheme.typography.labelSmall,
                                            color = theme.textSecondary,
                                        )
                                    }

                                    Text(
                                        text = run.summaryMarkdown,
                                        style = MaterialTheme.typography.bodySmall,
                                        color = theme.textPrimary,
                                    )

                                    run.parsedMiniWidget()?.let { widget ->
                                        MiniWidgetBubble(
                                            widget = widget,
                                            onPinClick = onPinMiniWidget,
                                            isChinese = isChinese,
                                        )
                                    }

                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.End),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        TextButton(
                                            onClick = { onConvertToTodo(run) },
                                        ) {
                                            Icon(
                                                imageVector = Icons.AutoMirrored.Outlined.FactCheck,
                                                contentDescription = null,
                                                modifier = Modifier.size(15.dp),
                                            )
                                            Spacer(Modifier.size(4.dp))
                                            Text(if (isChinese) "转为待办" else "Add to-do")
                                        }
                                        TextButton(
                                            onClick = { onPreviewEdit(run) },
                                        ) {
                                            Icon(
                                                imageVector = Icons.Outlined.AutoAwesome,
                                                contentDescription = null,
                                                modifier = Modifier.size(15.dp),
                                            )
                                            Spacer(Modifier.size(4.dp))
                                            Text(if (isChinese) "预览调整" else "Preview edit")
                                        }
                                        if (run.isUnread) {
                                            OutlinedButton(
                                                onClick = { onUpdateRunStatus(run.runId, "read") },
                                            ) {
                                                Icon(
                                                    imageVector = Icons.Outlined.Check,
                                                    contentDescription = null,
                                                    modifier = Modifier.size(15.dp),
                                                )
                                                Spacer(Modifier.size(4.dp))
                                                Text(if (isChinese) "已读" else "Read")
                                            }
                                        } else {
                                            TextButton(
                                                onClick = { onUpdateRunStatus(run.runId, "dismissed") },
                                            ) {
                                                Text(if (isChinese) "忽略" else "Dismiss")
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                // --- Read-only schedule & threshold rule manager ---
                if (showCreateForm) {
                    RoutineCreateCard(
                        activeIslandId = activeIslandId,
                        activeIslandName = activeIslandName,
                        isChinese = isChinese,
                        onCancel = { showCreateForm = false },
                        onSave = { input ->
                            onUpsertRoutine(input)
                            showCreateForm = false
                        },
                    )
                } else {
                    OutlinedButton(
                        onClick = { showCreateForm = true },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Icon(Icons.Outlined.Add, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.size(6.dp))
                        Text(if (isChinese) "新建例行规则" else "New schedule")
                    }
                }

                if (routines.isEmpty() && !showCreateForm) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 20.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = if (isChinese) "还没有定时或阈值提醒规则" else "No schedules yet",
                            style = MaterialTheme.typography.bodySmall,
                            color = theme.textSecondary,
                        )
                    }
                } else {
                    LazyColumn(
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        items(routines, key = { it.routineId }) { item ->
                            val rowShape = RoundedCornerShape(12.dp)
                            Surface(
                                shape = rowShape,
                                color = theme.bgCard,
                                border = BorderStroke(1.dp, theme.border),
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(rowShape),
                            ) {
                                Row(
                                    modifier = Modifier.padding(12.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                ) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(
                                            text = item.title,
                                            style = MaterialTheme.typography.bodyMedium,
                                            fontWeight = FontWeight.Medium,
                                            color = theme.textPrimary,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        Text(
                                            text = item.scheduleSummary(isChinese) +
                                                if (item.islandId == null) {
                                                    if (isChinese) " · 全部小岛" else " · All islands"
                                                } else "",
                                            style = MaterialTheme.typography.labelSmall,
                                            color = theme.textSecondary,
                                        )
                                    }
                                    Switch(
                                        checked = item.enabled,
                                        onCheckedChange = { checked ->
                                            onToggleRoutineEnabled(item.routineId, checked)
                                        },
                                    )
                                    IconButton(
                                        onClick = { onDeleteRoutine(item.routineId) },
                                    ) {
                                        Icon(
                                            imageVector = Icons.Outlined.Delete,
                                            contentDescription = if (isChinese) "删除" else "Delete",
                                            tint = theme.textSecondary,
                                            modifier = Modifier.size(18.dp),
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun RoutineCreateCard(
    activeIslandId: String?,
    activeIslandName: String?,
    isChinese: Boolean,
    onCancel: () -> Unit,
    onSave: (FfiUpsertAgentRoutineInput) -> Unit,
) {
    val theme = LocalHolmTheme.current
    var title by remember { mutableStateOf(if (isChinese) "每周五回顾" else "Friday recap") }
    var promptText by remember {
        mutableStateOf(
            if (isChinese) "汇总本周记录亮点与未完成事项" else "Summarize this week's highlights and open items",
        )
    }
    var isWeekly by remember { mutableStateOf(true) }
    var scopeToIsland by remember { mutableStateOf(activeIslandId != null) }

    Surface(
        shape = RoundedCornerShape(14.dp),
        color = theme.bgSurface,
        border = BorderStroke(1.dp, theme.border),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedTextField(
                value = title,
                onValueChange = { title = it },
                label = { Text(if (isChinese) "标题" else "Title") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = promptText,
                onValueChange = { promptText = it },
                label = { Text(if (isChinese) "简报关注点" else "Focus") },
                maxLines = 2,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = isWeekly,
                    onClick = { isWeekly = true },
                    label = { Text(if (isChinese) "每周五 18:00" else "Fri 18:00") },
                )
                FilterChip(
                    selected = !isWeekly,
                    onClick = { isWeekly = false },
                    label = { Text(if (isChinese) "每天 09:00" else "Daily 09:00") },
                )
            }
            if (activeIslandId != null) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = if (isChinese) {
                            "仅针对「${activeIslandName ?: "当前小岛"}」"
                        } else {
                            "Only for \"${activeIslandName ?: "current island"}\""
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = theme.textSecondary,
                    )
                    Switch(checked = scopeToIsland, onCheckedChange = { scopeToIsland = it })
                }
            }
            Spacer(Modifier.height(2.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
            ) {
                TextButton(onClick = onCancel) {
                    Text(if (isChinese) "取消" else "Cancel")
                }
                Button(
                    onClick = {
                        val trimmed = title.trim()
                        if (trimmed.isEmpty()) return@Button
                        val triggerJson = JSONObject().apply {
                            put("hour", if (isWeekly) 18 else 9)
                            put("minute", 0)
                            if (isWeekly) {
                                put("weekdays", JSONArray().put(5))
                            }
                        }.toString()
                        onSave(
                            FfiUpsertAgentRoutineInput(
                                routineId = "rt_${UUID.randomUUID().toString().take(12)}",
                                islandId = if (scopeToIsland) activeIslandId else null,
                                title = trimmed,
                                promptText = promptText.trim(),
                                triggerKind = "schedule",
                                triggerJson = triggerJson,
                                cooldownBucket = if (isWeekly) "week" else "day",
                                enabled = true,
                            ),
                        )
                    },
                    enabled = title.isNotBlank(),
                ) {
                    Text(if (isChinese) "保存规则" else "Save")
                }
            }
        }
    }
}
