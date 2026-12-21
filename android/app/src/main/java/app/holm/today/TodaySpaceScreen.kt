package app.holm.today

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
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
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.DashboardCustomize
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.outlined.RadioButtonUnchecked
import androidx.compose.material.icons.outlined.Tune
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.agent.RoutineBriefingStrip
import app.holm.primitives.IconMapper
import app.holm.theme.HolmThemeCatalog
import app.holm.theme.LocalHolmTheme
import app.holm.ui.rememberHolmReducedMotion
import uniffi.holm_ffi.FfiIslandSummary

/**
 * Multi-island "今日空间" Bento home canvas (100% local SQLite aggregation, 0 network).
 *
 * Strictly obeys:
 * - Clipped exclusively via `Modifier.clip(...)`
 * - Motion respects `rememberHolmReducedMotion()`
 * - `.dp.toPx()` inside all `Canvas` drawing
 * - 0 engineering jargon in user-facing copy
 */
@Composable
fun TodaySpaceScreen(
    uiState: TodaySpaceUiState,
    allIslands: List<FfiIslandSummary>,
    onOpenIsland: (String) -> Unit,
    onOpenBriefings: () -> Unit,
    onTogglePin: (islandId: String, currentlyPinned: Boolean) -> Unit,
    onUpdateSpan: (islandId: String, nextSpan: String) -> Unit,
    onCompleteTodo: (todoId: String) -> Unit,
    onGenerateCover: (FfiIslandSummary) -> Unit,
    modifier: Modifier = Modifier,
    isChinese: Boolean = true,
) {
    val theme = LocalHolmTheme.current
    var showPinPicker by remember { mutableStateOf(false) }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // --- Header row ---
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = if (isChinese) "今日空间" else "Today",
                    style = MaterialTheme.typography.headlineSmall,
                    fontWeight = FontWeight.Bold,
                    color = theme.textPrimary,
                )
                if (uiState.isUsingRecommendations && uiState.tiles.isNotEmpty()) {
                    Text(
                        text = if (isChinese) "自动展示最近活跃小岛，可随时固定你的专属组合" else "Showing recent islands — pin your favorites anytime",
                        style = MaterialTheme.typography.labelSmall,
                        color = theme.textSecondary,
                    )
                }
            }
            OutlinedButton(
                onClick = { showPinPicker = true },
            ) {
                Icon(
                    imageVector = Icons.Outlined.Tune,
                    contentDescription = null,
                    modifier = Modifier.size(16.dp),
                )
                Spacer(Modifier.size(5.dp))
                Text(if (isChinese) "置顶管理" else "Customize")
            }
        }

        // --- Unread proactive briefing banner ---
        if (uiState.unreadRuns.isNotEmpty()) {
            RoutineBriefingStrip(
                unreadCount = uiState.unreadRuns.size,
                latestTitle = uiState.unreadRuns.firstOrNull()?.title,
                onClick = onOpenBriefings,
                isChinese = isChinese,
            )
        }

        // --- Bento grid of pinned islands or gentle empty state ---
        if (uiState.tiles.isEmpty()) {
            TodaySpaceEmptyState(
                hasIslands = allIslands.isNotEmpty(),
                isChinese = isChinese,
                onOpenPinPicker = { showPinPicker = true },
            )
        } else {
            val rows = remember(uiState.tiles) {
                TodaySpaceLayoutHelper.arrangeBentoRows(uiState.tiles)
            }
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                rows.forEach { row ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        row.forEach { tile ->
                            TodayBentoTileCard(
                                tile = tile,
                                isChinese = isChinese,
                                onClick = { onOpenIsland(tile.summary.islandId) },
                                onGenerateCover = { onGenerateCover(tile.summary) },
                                modifier = Modifier.weight(1f),
                            )
                        }
                    }
                }
            }
        }

        // --- Today's to-dos ---
        if (uiState.todayTodos.isNotEmpty()) {
            val cardShape = RoundedCornerShape(16.dp)
            Surface(
                shape = cardShape,
                color = theme.bgCard,
                border = BorderStroke(1.dp, theme.border),
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(cardShape),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = if (isChinese) "今日待办 (${uiState.todayTodos.size})" else "To-dos (${uiState.todayTodos.size})",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = theme.textPrimary,
                    )
                    uiState.todayTodos.take(6).forEach { todo ->
                        val isDone = todo.status == "done" || todo.status == "completed"
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(10.dp))
                                .clickable(enabled = !isDone) { onCompleteTodo(todo.todoId) }
                                .padding(vertical = 4.dp, horizontal = 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = if (isDone) Icons.Outlined.CheckCircle else Icons.Outlined.RadioButtonUnchecked,
                                contentDescription = if (isChinese) "完成" else "Complete",
                                tint = if (isDone) theme.positive else theme.textSecondary,
                                modifier = Modifier.size(18.dp),
                            )
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = todo.title,
                                    style = MaterialTheme.typography.bodyMedium,
                                    color = if (isDone) theme.textSecondary else theme.textPrimary,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                todo.note?.takeIf { it.isNotBlank() }?.let { note ->
                                    Text(
                                        text = note,
                                        style = MaterialTheme.typography.labelSmall,
                                        color = theme.textSecondary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (showPinPicker) {
        TodaySpacePinPickerSheet(
            allIslands = allIslands,
            pins = uiState.explicitPins,
            isChinese = isChinese,
            onTogglePin = onTogglePin,
            onUpdateSpan = onUpdateSpan,
            onDismiss = { showPinPicker = false },
        )
    }
}

@Composable
private fun TodayBentoTileCard(
    tile: TodayIslandTileData,
    isChinese: Boolean,
    onClick: () -> Unit,
    onGenerateCover: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val palette = remember(tile.themeStyle, theme.isDark) {
        HolmThemeCatalog.rawPalette(tile.themeStyle, theme.isDark)
    }
    val tileAccent = Color(palette.accent.toInt())
    val shape = RoundedCornerShape(16.dp)

    Surface(
        shape = shape,
        color = theme.bgCard,
        border = BorderStroke(1.dp, theme.border),
        modifier = modifier
            .clip(shape)
            .clickable(onClick = onClick),
    ) {
        Column {
            // Subtle theme-coded top accent strip (Canvas using .dp.toPx() only)
            Canvas(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(6.dp)
                    .clip(RoundedCornerShape(topStart = 16.dp, topEnd = 16.dp)),
            ) {
                drawRect(color = tileAccent.copy(alpha = 0.85f), size = size)
                if (!reduceMotion && size.width > 0f) {
                    val segW = size.width * 0.28f
                    drawRect(
                        color = tileAccent.copy(alpha = 0.35f),
                        topLeft = Offset(size.width - segW, 0f),
                        size = Size(segW, size.height),
                    )
                }
            }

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
                        modifier = Modifier.weight(1f),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(28.dp)
                                .clip(CircleShape)
                                .background(tileAccent.copy(alpha = 0.14f)),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(
                                imageVector = IconMapper.fromSymbolName(tile.summary.icon),
                                contentDescription = null,
                                tint = tileAccent,
                                modifier = Modifier.size(16.dp),
                            )
                        }
                        Text(
                            text = tile.summary.name,
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                            color = theme.textPrimary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    IconButton(
                        onClick = onGenerateCover,
                        modifier = Modifier.size(26.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.AutoAwesome,
                            contentDescription = if (isChinese) "生成封面" else "Generate cover",
                            tint = theme.textSecondary,
                            modifier = Modifier.size(15.dp),
                        )
                    }
                }

                // Primary live aggregated metric
                val displayValue = tile.metricValue ?: tile.summary.recordCount.toString()
                val displayLabel = tile.metricLabel ?: if (isChinese) "累计记录" else "Entries"
                Row(
                    verticalAlignment = Alignment.Bottom,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = displayValue,
                        style = MaterialTheme.typography.headlineSmall,
                        fontWeight = FontWeight.Bold,
                        color = theme.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = displayLabel,
                        style = MaterialTheme.typography.labelSmall,
                        color = theme.textSecondary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.padding(bottom = 3.dp),
                    )
                }

                // Mini indicator gauge drawn strictly with .dp.toPx()
                if (tile.pin.showLiveVector) {
                    val ratio = (tile.progressRatio ?: (tile.summary.recordCount.toFloat() / 20f)).coerceIn(0.06f, 1f)
                    Canvas(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(6.dp)
                            .clip(RoundedCornerShape(999.dp)),
                    ) {
                        val r = CornerRadius(3.dp.toPx(), 3.dp.toPx())
                        drawRoundRect(
                            color = theme.border.copy(alpha = 0.65f),
                            size = size,
                            cornerRadius = r,
                        )
                        drawRoundRect(
                            color = tileAccent,
                            size = Size(size.width * ratio, size.height),
                            cornerRadius = r,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun TodaySpaceEmptyState(
    hasIslands: Boolean,
    isChinese: Boolean,
    onOpenPinPicker: () -> Unit,
) {
    val theme = LocalHolmTheme.current
    val shape = RoundedCornerShape(18.dp)
    Surface(
        shape = shape,
        color = theme.bgCard,
        border = BorderStroke(1.dp, theme.border),
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape),
    ) {
        Column(
            modifier = Modifier.padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .background(theme.accent.copy(alpha = 0.12f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = Icons.Outlined.DashboardCustomize,
                    contentDescription = null,
                    tint = theme.accent,
                    modifier = Modifier.size(24.dp),
                )
            }
            Text(
                text = if (isChinese) "还没置顶常用小岛" else "No pinned islands yet",
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                color = theme.textPrimary,
            )
            Text(
                text = if (isChinese) {
                    "挑 2 到 6 个每天常看的小岛放这里，一打开就能看到今天动态。"
                } else {
                    "Pin 2 to 6 favorite islands here for an at-a-glance daily overview."
                },
                style = MaterialTheme.typography.bodySmall,
                color = theme.textSecondary,
            )
            if (hasIslands) {
                Spacer(Modifier.height(4.dp))
                Button(onClick = onOpenPinPicker) {
                    Text(if (isChinese) "挑选小岛" else "Choose islands")
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TodaySpacePinPickerSheet(
    allIslands: List<FfiIslandSummary>,
    pins: List<TodaySpacePinItem>,
    isChinese: Boolean,
    onTogglePin: (islandId: String, currentlyPinned: Boolean) -> Unit,
    onUpdateSpan: (islandId: String, nextSpan: String) -> Unit,
    onDismiss: () -> Unit,
) {
    val theme = LocalHolmTheme.current
    val pinMap = remember(pins) { pins.associateBy { it.islandId } }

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
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = if (isChinese) "置顶管理 (${pins.size}/${TodaySpaceLayoutHelper.MAX_PINNED_ISLANDS})" else "Pinned islands (${pins.size}/${TodaySpaceLayoutHelper.MAX_PINNED_ISLANDS})",
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = theme.textPrimary,
                    )
                    Text(
                        text = if (isChinese) "建议置顶 2~6 个小岛，删岛后会自动重排" else "Pin 2–6 islands; layout reflows automatically when one is removed",
                        style = MaterialTheme.typography.labelSmall,
                        color = theme.textSecondary,
                    )
                }
                TextButton(onClick = onDismiss) {
                    Text(if (isChinese) "完成" else "Done")
                }
            }

            LazyColumn(
                verticalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                items(allIslands, key = { it.islandId }) { island ->
                    val existing = pinMap[island.islandId]
                    val isPinned = existing != null
                    val canAdd = isPinned || pins.size < TodaySpaceLayoutHelper.MAX_PINNED_ISLANDS
                    val rowShape = RoundedCornerShape(12.dp)
                    Surface(
                        shape = rowShape,
                        color = theme.bgCard,
                        border = BorderStroke(
                            1.dp,
                            if (isPinned) theme.accent.copy(alpha = 0.45f) else theme.border,
                        ),
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(rowShape),
                    ) {
                        Column(
                            modifier = Modifier.padding(12.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Icon(
                                        imageVector = IconMapper.fromSymbolName(island.icon),
                                        contentDescription = null,
                                        tint = if (isPinned) theme.accent else theme.textSecondary,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Text(
                                        text = island.name,
                                        style = MaterialTheme.typography.bodyMedium,
                                        fontWeight = FontWeight.Medium,
                                        color = theme.textPrimary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                FilterChip(
                                    selected = isPinned,
                                    enabled = canAdd,
                                    onClick = { onTogglePin(island.islandId, isPinned) },
                                    leadingIcon = {
                                        Icon(
                                            imageVector = Icons.Outlined.PushPin,
                                            contentDescription = null,
                                            modifier = Modifier.size(14.dp),
                                        )
                                    },
                                    label = {
                                        Text(
                                            if (isPinned) {
                                                if (isChinese) "已置顶" else "Pinned"
                                            } else {
                                                if (isChinese) "置顶" else "Pin"
                                            },
                                        )
                                    },
                                )
                            }
                            if (existing != null) {
                                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                    FilterChip(
                                        selected = existing.tileSpan == "1",
                                        onClick = { onUpdateSpan(island.islandId, "1") },
                                        label = { Text(if (isChinese) "半宽" else "Half") },
                                    )
                                    FilterChip(
                                        selected = existing.tileSpan == "full",
                                        onClick = { onUpdateSpan(island.islandId, "full") },
                                        label = { Text(if (isChinese) "整行" else "Full") },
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
