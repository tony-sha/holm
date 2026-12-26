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
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.FactCheck
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.EventRepeat
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material3.AlertDialog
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontStyle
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
 * Compact top banner shown in Today Space when unread routine updates or decision check-ins arrive.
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
    val headline = if (isChinese) "$unreadCount 条自动任务动态" else "$unreadCount routine updates"

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .sizeIn(minHeight = 48.dp)
            .clip(shape)
            .clickable(onClick = onClick)
            .semantics {
                role = Role.Button
                contentDescription = headline
                if (!latestTitle.isNullOrBlank()) {
                    stateDescription = latestTitle
                }
            },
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
                    imageVector = Icons.Outlined.EventRepeat,
                    contentDescription = null,
                    tint = theme.accent,
                    modifier = Modifier.size(16.dp),
                )
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = headline,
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
 * Local-only Routines ("自动任务 / Routines") panel featuring:
 * - Two tabs: "刚刚发生 / Recent" and "我的规则 / My Rules"
 * - 4 human category tags (提醒 / 待你确认 / 串门看看 / 每周小结)
 * - Interactive Decision Journal check-in cards with inline write-back & "+7d snooze"
 * - Full TalkBack semantics (>= 48dp touch targets) and confirmation dialog before deleting rules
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
    checkinCards: List<DecisionCheckinCard> = emptyList(),
    onSubmitDecisionCheckin: (card: DecisionCheckinCard, actualOutcome: String, reflection: String) -> Unit = { _, _, _ -> },
    onSnoozeDecisionCheckin: (card: DecisionCheckinCard) -> Unit = {},
    isChinese: Boolean = Locale.getDefault().language.startsWith("zh"),
) {
    val theme = LocalHolmTheme.current
    var selectedTab by remember { mutableIntStateOf(0) }
    var showCreateForm by remember { mutableStateOf(false) }
    var pendingDeleteRule by remember { mutableStateOf<AgentRoutineItem?>(null) }

    val timeFmt = remember { SimpleDateFormat("MM-dd HH:mm", Locale.getDefault()) }
    val routinesById = remember(routines) { routines.associateBy { it.routineId } }
    val checkinRunIds = remember(checkinCards) { checkinCards.mapNotNull { it.runId }.toSet() }
    val checkinDedupKeys = remember(checkinCards) { checkinCards.map { it.dedupKey }.toSet() }
    val regularRuns = remember(runs, checkinRunIds, checkinDedupKeys) {
        runs.filter { it.status != "dismissed" && it.runId !in checkinRunIds && it.dedupKey !in checkinDedupKeys }
    }
    val unreadCount = regularRuns.count { it.isUnread } + checkinCards.count { it.isUnread }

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
                Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.EventRepeat,
                            contentDescription = null,
                            tint = theme.accent,
                            modifier = Modifier.size(20.dp),
                        )
                        Text(
                            text = if (isChinese) "自动任务" else "Routines",
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.SemiBold,
                            color = theme.textPrimary,
                            modifier = Modifier.semantics { heading() },
                        )
                    }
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
                            text = if (isChinese) {
                                "只在本地帮你留意，所有改动都会等你点头。"
                            } else {
                                "Runs locally and waits for your go-ahead before changing anything."
                            },
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.textSecondary,
                        )
                    }
                }
                IconButton(
                    onClick = onDismiss,
                    modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Close,
                        contentDescription = if (isChinese) "关闭自动任务" else "Close routines",
                    )
                }
            }

            TabRow(selectedTabIndex = selectedTab) {
                Tab(
                    selected = selectedTab == 0,
                    onClick = { selectedTab = 0 },
                    modifier = Modifier.sizeIn(minHeight = 48.dp),
                    text = {
                        Text(
                            if (isChinese) {
                                if (unreadCount > 0) "刚刚发生 ($unreadCount)" else "刚刚发生"
                            } else {
                                if (unreadCount > 0) "Recent ($unreadCount)" else "Recent"
                            },
                        )
                    },
                )
                Tab(
                    selected = selectedTab == 1,
                    onClick = { selectedTab = 1 },
                    modifier = Modifier.sizeIn(minHeight = 48.dp),
                    text = {
                        Text(if (isChinese) "我的规则 (${routines.size})" else "My Rules (${routines.size})")
                    },
                )
            }

            if (selectedTab == 0) {
                if (checkinCards.isEmpty() && regularRuns.isEmpty()) {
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
                                text = if (isChinese) "暂时没有新动态" else "All caught up",
                                style = MaterialTheme.typography.titleMedium,
                                color = theme.textPrimary,
                            )
                            Text(
                                text = if (isChinese) {
                                    "可以在「我的规则」里设一个每周小结，或在「选择日志」约一次到期回访。"
                                } else {
                                    "Add a weekly recap in My Rules, or schedule a follow-up in Decision Journal."
                                },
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
                        items(checkinCards, key = { "checkin_${it.dedupKey}" }) { card ->
                            DecisionCheckinInteractiveCard(
                                card = card,
                                isChinese = isChinese,
                                onSubmit = { outcome, reflection ->
                                    onSubmitDecisionCheckin(card, outcome, reflection)
                                },
                                onSnooze = { onSnoozeDecisionCheckin(card) },
                            )
                        }
                        items(regularRuns, key = { it.runId }) { run ->
                            val parentRoutine = routinesById[run.routineId]
                            val tag = RoutineCategoryTag.resolve(
                                triggerKind = parentRoutine?.triggerKind,
                                triggerJson = parentRoutine?.triggerJson,
                                cooldownBucket = parentRoutine?.cooldownBucket,
                                islandId = run.islandId,
                            )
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
                                            RoutineCategoryPill(tag = tag, isChinese = isChinese)
                                            if (run.isUnread) {
                                                Box(
                                                    modifier = Modifier
                                                        .size(7.dp)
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
                                            modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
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
                                            modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                                        ) {
                                            Icon(
                                                imageVector = Icons.Outlined.AutoAwesome,
                                                contentDescription = null,
                                                modifier = Modifier.size(15.dp),
                                            )
                                            Spacer(Modifier.size(4.dp))
                                            Text(if (isChinese) "预览调整" else "Preview")
                                        }
                                        if (run.isUnread) {
                                            OutlinedButton(
                                                onClick = { onUpdateRunStatus(run.runId, "read") },
                                                modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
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
                                                modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                                            ) {
                                                Text(if (isChinese) "收起" else "Dismiss")
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                // --- My Rules ("我的规则") ---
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
                        modifier = Modifier
                            .fillMaxWidth()
                            .sizeIn(minHeight = 48.dp),
                    ) {
                        Icon(Icons.Outlined.Add, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(Modifier.size(6.dp))
                        Text(if (isChinese) "新建规则" else "New rule")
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
                            text = if (isChinese) "还没有自动任务规则" else "No rules yet",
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
                            val tag = item.categoryTag()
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
                                    Column(
                                        modifier = Modifier.weight(1f),
                                        verticalArrangement = Arrangement.spacedBy(3.dp),
                                    ) {
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                                        ) {
                                            RoutineCategoryPill(tag = tag, isChinese = isChinese)
                                            Text(
                                                text = item.title,
                                                style = MaterialTheme.typography.bodyMedium,
                                                fontWeight = FontWeight.Medium,
                                                color = theme.textPrimary,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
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
                                        modifier = Modifier
                                            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                            .semantics {
                                                contentDescription = if (isChinese) {
                                                    "开关规则：${item.title}"
                                                } else {
                                                    "Enable rule: ${item.title}"
                                                }
                                                stateDescription = if (item.enabled) {
                                                    if (isChinese) "已开启" else "On"
                                                } else {
                                                    if (isChinese) "已暂停" else "Off"
                                                }
                                            },
                                    )
                                    IconButton(
                                        onClick = { pendingDeleteRule = item },
                                        modifier = Modifier
                                            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                            .semantics {
                                                contentDescription = if (isChinese) {
                                                    "删除规则：${item.title}"
                                                } else {
                                                    "Delete rule: ${item.title}"
                                                }
                                            },
                                    ) {
                                        Icon(
                                            imageVector = Icons.Outlined.Delete,
                                            contentDescription = null,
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

    pendingDeleteRule?.let { rule ->
        AlertDialog(
            onDismissRequest = { pendingDeleteRule = null },
            title = {
                Text(
                    if (isChinese) "删除规则「${rule.title}」？" else "Delete rule \"${rule.title}\"?",
                )
            },
            text = {
                Text(
                    if (isChinese) {
                        "删除后将不再按此规则提醒，不会影响小岛里已保存的记录。"
                    } else {
                        "This removes the automatic rule without affecting any saved records in your islands."
                    },
                )
            },
            dismissButton = {
                TextButton(
                    onClick = { pendingDeleteRule = null },
                    modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                ) {
                    Text(if (isChinese) "取消" else "Cancel")
                }
            },
            confirmButton = {
                Button(
                    onClick = {
                        pendingDeleteRule = null
                        onDeleteRoutine(rule.routineId)
                    },
                    modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                ) {
                    Text(if (isChinese) "删除" else "Delete")
                }
            },
        )
    }
}

@Composable
private fun RoutineCategoryPill(
    tag: RoutineCategoryTag,
    isChinese: Boolean,
) {
    val theme = LocalHolmTheme.current
    val tint: Color = when (tag) {
        RoutineCategoryTag.NEEDS_YOUR_TAKE -> theme.warning
        RoutineCategoryTag.WORTH_A_LOOK -> theme.accent
        RoutineCategoryTag.WEEKLY_RECAP -> theme.positive
        RoutineCategoryTag.REMINDER -> theme.textSecondary
    }
    Surface(
        shape = RoundedCornerShape(999.dp),
        color = tint.copy(alpha = 0.14f),
        border = BorderStroke(0.8.dp, tint.copy(alpha = 0.35f)),
    ) {
        Text(
            text = tag.label(isChinese),
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.SemiBold,
            color = tint,
            modifier = Modifier.padding(horizontal = 7.dp, vertical = 2.dp),
        )
    }
}

@Composable
private fun DecisionCheckinInteractiveCard(
    card: DecisionCheckinCard,
    isChinese: Boolean,
    onSubmit: (actualOutcome: String, reflection: String) -> Unit,
    onSnooze: () -> Unit,
) {
    val theme = LocalHolmTheme.current
    val shape = RoundedCornerShape(14.dp)
    var outcomeText by remember(card.dedupKey) { mutableStateOf("") }
    var reflectionText by remember(card.dedupKey) { mutableStateOf("") }
    var emptyOutcomeError by remember(card.dedupKey) { mutableStateOf(false) }

    Surface(
        shape = shape,
        color = theme.bgCard,
        border = BorderStroke(1.2.dp, theme.warning.copy(alpha = 0.55f)),
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape),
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
                    RoutineCategoryPill(tag = RoutineCategoryTag.NEEDS_YOUR_TAKE, isChinese = isChinese)
                    Text(
                        text = card.spec.decisionTitle,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = theme.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    text = card.decidedDateLabel(),
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                )
            }

            if (card.spec.originalThesis.isNotBlank()) {
                Surface(
                    shape = RoundedCornerShape(8.dp),
                    color = theme.bgSurface,
                    border = BorderStroke(0.8.dp, theme.border),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        Text(
                            text = if (isChinese) "当时的原话" else "What you wrote then",
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.textSecondary,
                        )
                        Text(
                            text = "“${card.spec.originalThesis}”",
                            style = MaterialTheme.typography.bodySmall.copy(
                                fontFamily = theme.titleFontFamily,
                                fontStyle = FontStyle.Italic,
                            ),
                            color = theme.textPrimary,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }

            Text(
                text = card.promptQuestion(isChinese),
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
                color = theme.textPrimary,
            )

            OutlinedTextField(
                value = outcomeText,
                onValueChange = {
                    outcomeText = it
                    if (it.isNotBlank()) emptyOutcomeError = false
                },
                label = { Text(if (isChinese) "实际发生了什么" else "What actually happened") },
                placeholder = { Text(if (isChinese) "写下一两句真实结果…" else "Write what unfolded…") },
                isError = emptyOutcomeError,
                supportingText = if (emptyOutcomeError) {
                    {
                        Text(
                            if (isChinese) "请先写下实际发生的结果" else "Please enter what actually happened first",
                        )
                    }
                } else {
                    null
                },
                maxLines = 3,
                modifier = Modifier.fillMaxWidth(),
            )

            OutlinedTextField(
                value = reflectionText,
                onValueChange = { reflectionText = it },
                label = { Text(if (isChinese) "简短反思（可选）" else "Reflection (optional)") },
                maxLines = 2,
                modifier = Modifier.fillMaxWidth(),
            )

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedButton(
                    onClick = onSnooze,
                    modifier = Modifier
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .semantics {
                            contentDescription = if (isChinese) "改天再说，顺延七天" else "Ask again in 7 days"
                        },
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Schedule,
                        contentDescription = null,
                        modifier = Modifier.size(15.dp),
                    )
                    Spacer(Modifier.size(4.dp))
                    Text(if (isChinese) "改天再说" else "Later (+7d)")
                }
                Button(
                    onClick = {
                        val trimmed = outcomeText.trim()
                        if (trimmed.isEmpty()) {
                            emptyOutcomeError = true
                            return@Button
                        }
                        onSubmit(trimmed, reflectionText.trim())
                    },
                    modifier = Modifier
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .semantics {
                            contentDescription = if (isChinese) "写回选择日志" else "Save outcome to Decision Journal"
                        },
                ) {
                    Text(if (isChinese) "写回选择日志" else "Save to Journal")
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
                label = { Text(if (isChinese) "关注内容" else "Focus") },
                maxLines = 2,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(
                    selected = isWeekly,
                    onClick = { isWeekly = true },
                    modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                    label = { Text(if (isChinese) "每周五 18:00" else "Fri 18:00") },
                )
                FilterChip(
                    selected = !isWeekly,
                    onClick = { isWeekly = false },
                    modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                    label = { Text(if (isChinese) "每天 09:00" else "Daily 09:00") },
                )
            }
            if (activeIslandId != null) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .sizeIn(minHeight = 48.dp),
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
                    Switch(
                        checked = scopeToIsland,
                        onCheckedChange = { scopeToIsland = it },
                        modifier = Modifier
                            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                            .semantics {
                                contentDescription = if (isChinese) "仅针对当前小岛" else "Limit rule to current island"
                            },
                    )
                }
            }
            Spacer(Modifier.height(2.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End),
            ) {
                TextButton(
                    onClick = onCancel,
                    modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                ) {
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
                    modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp),
                ) {
                    Text(if (isChinese) "保存规则" else "Save")
                }
            }
        }
    }
}
