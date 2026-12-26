package app.holm.primitives

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.holm.theme.LocalHolmTheme
import app.holm.theme.ThemeStyle
import kotlinx.coroutines.delay
import java.util.Locale

data class HeatmapCellModel(
    val dateIso: String,
    val count: Int,
    val value: Double,
    val level: Int,
)

enum class HeatmapRange(val days: Int, val labelEn: String, val labelZh: String) {
    DAYS_28(28, "28d", "28天"),
    DAYS_90(90, "90d", "90天"),
    YEAR(365, "1y", "年度"),
}

enum class HolmTimerMode {
    COUNTDOWN,
    STOPWATCH,
}

data class TimelineEntryModel(
    val recordId: String,
    val dateLabel: String,
    val title: String,
    val subtitle: String? = null,
    val badge: String? = null,
    val attachmentId: String? = null,
)

object TimeRhythmLogic {
    fun filterHeatmapCells(cells: List<HeatmapCellModel>, range: HeatmapRange): List<HeatmapCellModel> =
        if (cells.size <= range.days) cells else cells.takeLast(range.days)

    fun formatClock(seconds: Int): String {
        val safe = seconds.coerceAtLeast(0)
        return String.format(Locale.US, "%02d:%02d", safe / 60, safe % 60)
    }

    fun normalizeTimerSeconds(seconds: Int): Int = seconds.coerceIn(1, 14_400)

    fun normalizePresets(raw: List<Int>): List<Int> =
        raw.filter { it in 1..14_400 }.distinct().sorted().take(12)

    fun sortTimelineDescending(entries: List<TimelineEntryModel>): List<TimelineEntryModel> =
        entries.sortedWith(compareByDescending<TimelineEntryModel> { it.dateLabel }.thenBy { it.recordId })
}

@Composable
fun HolmHeatmapGrid(
    title: String?,
    defaultDays: Int,
    cells: List<HeatmapCellModel>,
    modifier: Modifier = Modifier,
    isEnglish: Boolean = false,
    crossFilterChannel: String? = null,
    onDayTap: ((HeatmapCellModel) -> Unit)? = null,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val crossFilter = LocalHolmCrossFilter.current
    val activeFilterDate = crossFilterChannel?.let { crossFilter?.valueFor(it) }
    var selectedRange by remember(defaultDays) {
        mutableStateOf(
            when {
                defaultDays <= 31 -> HeatmapRange.DAYS_28
                defaultDays <= 100 -> HeatmapRange.DAYS_90
                else -> HeatmapRange.YEAR
            },
        )
    }
    var selectedDateIso by remember { mutableStateOf<String?>(null) }
    val visible = remember(cells, selectedRange) {
        TimeRhythmLogic.filterHeatmapCells(cells, selectedRange)
    }
    val selectedCell = visible.firstOrNull { it.dateIso == selectedDateIso }
    val shape = RoundedCornerShape(theme.cornerRadius)
    val cellShape = RoundedCornerShape(theme.heatmapCellRadius)
    val rowCount = 7
    val columns = ((visible.size + rowCount - 1) / rowCount).coerceAtLeast(1)

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .padding(theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        HolmHeaderAiFocusWrapper(
            onFocusHeader = onFocusHeader,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = title?.takeIf { it.isNotBlank() } ?: if (isEnglish) "Activity Heatmap" else "日历热力图",
                    style = MaterialTheme.typography.titleMedium,
                    color = theme.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                SingleChoiceSegmentedButtonRow {
                    HeatmapRange.entries.forEachIndexed { idx, opt ->
                        SegmentedButton(
                            selected = selectedRange == opt,
                            onClick = { selectedRange = opt },
                            shape = SegmentedButtonDefaults.itemShape(idx, HeatmapRange.entries.size),
                        ) {
                            Text(
                                text = if (isEnglish) opt.labelEn else opt.labelZh,
                                style = MaterialTheme.typography.labelSmall,
                            )
                        }
                    }
                }
            }
        }

        val scrollState = rememberScrollState()
        LaunchedEffect(selectedRange, columns) {
            scrollState.scrollTo(scrollState.maxValue)
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(scrollState),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            for (col in 0 until columns) {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    for (row in 0 until rowCount) {
                        val idx = col * rowCount + row
                        val cell = visible.getOrNull(idx)
                        if (cell != null) {
                            val selected = cell.dateIso == selectedDateIso || cell.dateIso == activeFilterDate
                            Box(
                                modifier = Modifier
                                    .size(14.dp)
                                    .clip(cellShape)
                                    .background(theme.heatmapLevelColor(cell.level))
                                    .border(
                                        width = if (selected) 1.8.dp else 0.6.dp,
                                        color = if (selected) theme.textPrimary else theme.border,
                                        shape = cellShape,
                                    )
                                    .clickable {
                                        selectedDateIso = if (selectedDateIso == cell.dateIso) null else cell.dateIso
                                        if (!crossFilterChannel.isNullOrBlank()) {
                                            crossFilter?.toggle(crossFilterChannel, cell.dateIso)
                                        }
                                        onDayTap?.invoke(cell)
                                    },
                            )
                        } else {
                            Spacer(modifier = Modifier.size(14.dp))
                        }
                    }
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = if (selectedCell != null) {
                    val valStr = if (selectedCell.value % 1.0 == 0.0) {
                        selectedCell.value.toInt().toString()
                    } else {
                        String.format(Locale.US, "%.1f", selectedCell.value)
                    }
                    if (isEnglish) {
                        "${selectedCell.dateIso} · ${selectedCell.count} entries · $valStr"
                    } else {
                        "${selectedCell.dateIso} · ${selectedCell.count} 条记录 · $valStr"
                    }
                } else {
                    if (isEnglish) "Tap any day to inspect" else "点击任意日期查看明细"
                },
                style = MaterialTheme.typography.labelSmall,
                color = if (selectedCell != null) theme.textSecondary else theme.textTertiary,
            )

            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    text = if (isEnglish) "Less" else "少",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textTertiary,
                )
                for (lvl in 0..4) {
                    Box(
                        modifier = Modifier
                            .size(9.dp)
                            .clip(RoundedCornerShape(2.dp))
                            .background(theme.heatmapLevelColor(lvl)),
                    )
                }
                Text(
                    text = if (isEnglish) "More" else "多",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textTertiary,
                )
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun HolmLiveTimer(
    title: String?,
    mode: HolmTimerMode,
    defaultSeconds: Int,
    presetSeconds: List<Int>,
    tone: String? = "accent",
    modifier: Modifier = Modifier,
    isEnglish: Boolean = false,
    onComplete: ((elapsedSeconds: Int) -> Unit)? = null,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val accent = theme.toneColor(tone)
    val safeDefault = remember(defaultSeconds) { TimeRhythmLogic.normalizeTimerSeconds(defaultSeconds) }
    val presets = remember(presetSeconds) { TimeRhythmLogic.normalizePresets(presetSeconds) }

    var targetSeconds by remember(safeDefault) { mutableIntStateOf(safeDefault) }
    var elapsedSeconds by remember { mutableIntStateOf(0) }
    var isRunning by remember { mutableStateOf(false) }
    var confettiToken by remember { mutableIntStateOf(0) }

    LaunchedEffect(isRunning, targetSeconds, mode) {
        while (isRunning) {
            delay(1_000L)
            elapsedSeconds += 1
            if (mode == HolmTimerMode.COUNTDOWN && elapsedSeconds >= targetSeconds) {
                isRunning = false
                val recorded = elapsedSeconds.coerceAtLeast(1)
                elapsedSeconds = 0
                confettiToken += 1
                onComplete?.invoke(recorded)
            }
        }
    }

    val displayed = if (mode == HolmTimerMode.COUNTDOWN) {
        (targetSeconds - elapsedSeconds).coerceAtLeast(0)
    } else {
        elapsedSeconds
    }
    val progress = if (targetSeconds > 0) {
        (elapsedSeconds.toFloat() / targetSeconds.toFloat()).coerceIn(0f, 1f)
    } else {
        0f
    }
    val sweep = if (mode == HolmTimerMode.COUNTDOWN) (1f - progress) * 360f else progress * 360f
    val shape = RoundedCornerShape(theme.cornerRadius)
    val ringCap = if (theme.spec.style == ThemeStyle.RETRO_ARCADE || theme.spec.style == ThemeStyle.SWISS_BRUTAL) {
        StrokeCap.Square
    } else {
        StrokeCap.Round
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .padding(theme.cardPadding),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        HolmHeaderAiFocusWrapper(
            onFocusHeader = onFocusHeader,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = title?.takeIf { it.isNotBlank() } ?: if (isEnglish) "Focus Timer" else "专注计时",
                    style = MaterialTheme.typography.titleMedium,
                    color = theme.textPrimary,
                )
                Text(
                    text = if (mode == HolmTimerMode.COUNTDOWN) {
                        if (isEnglish) "Countdown" else "倒计时"
                    } else {
                        if (isEnglish) "Stopwatch" else "正计时"
                    },
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.accentFg,
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .background(accent)
                        .padding(horizontal = 8.dp, vertical = 3.dp),
                )
            }
        }

        Box(
            modifier = Modifier.size(140.dp),
            contentAlignment = Alignment.Center,
        ) {
            Canvas(modifier = Modifier.size(140.dp)) {
                drawArc(
                    color = theme.textSecondary.copy(alpha = 0.16f),
                    startAngle = 0f,
                    sweepAngle = 360f,
                    useCenter = false,
                    style = Stroke(width = 18f, cap = ringCap),
                )
                drawArc(
                    color = accent,
                    startAngle = -90f,
                    sweepAngle = sweep,
                    useCenter = false,
                    style = Stroke(width = 18f, cap = ringCap),
                )
            }
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    text = TimeRhythmLogic.formatClock(displayed),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 28.sp,
                    fontWeight = FontWeight.Bold,
                    color = theme.textPrimary,
                )
                    if (isRunning) {
                        Text(
                            text = if (isEnglish) "In progress" else "专注中",
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.textTertiary,
                        )
                    }
                }
                HolmConfettiBurst(
                    triggerToken = confettiToken,
                    tint = accent,
                    message = if (isEnglish) "Session complete" else "专注完成",
                )
            }

        if (presets.isNotEmpty()) {
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                presets.forEach { sec ->
                    val label = if (sec >= 60 && sec % 60 == 0) {
                        if (isEnglish) "${sec / 60}m" else "${sec / 60} 分钟"
                    } else {
                        if (isEnglish) "${sec}s" else "${sec} 秒"
                    }
                    FilterChip(
                        selected = targetSeconds == sec,
                        onClick = {
                            isRunning = false
                            targetSeconds = sec
                            elapsedSeconds = 0
                        },
                        label = { Text(label) },
                    )
                }
            }
        }

        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Button(
                onClick = { isRunning = !isRunning },
                colors = ButtonDefaults.buttonColors(containerColor = accent, contentColor = theme.accentFg),
            ) {
                Text(
                    if (isRunning) {
                        if (isEnglish) "Pause" else "暂停"
                    } else {
                        if (isEnglish) "Start" else "开始"
                    },
                )
            }
            OutlinedButton(
                onClick = {
                    isRunning = false
                    elapsedSeconds = 0
                },
            ) {
                Text(if (isEnglish) "Reset" else "重置")
            }
            OutlinedButton(
                onClick = {
                    val recorded = if (mode == HolmTimerMode.COUNTDOWN && elapsedSeconds == 0) {
                        targetSeconds
                    } else {
                        elapsedSeconds
                    }.coerceAtLeast(1)
                    isRunning = false
                    elapsedSeconds = 0
                    confettiToken += 1
                    onComplete?.invoke(recorded)
                },
            ) {
                Text(if (isEnglish) "Done" else "完成")
            }
        }
    }
}

@Composable
fun HolmTimeline(
    entries: List<TimelineEntryModel>,
    tone: String? = "neutral",
    modifier: Modifier = Modifier,
    isEnglish: Boolean = false,
    title: String? = null,
    emptyTitle: String? = null,
    thumbnailLoader: (String) -> androidx.compose.ui.graphics.ImageBitmap? = { null },
    onTap: ((TimelineEntryModel) -> Unit)? = null,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val accent = theme.toneColor(tone)
    val shape = RoundedCornerShape(theme.cornerRadius)
    val squareNode = theme.spec.style == ThemeStyle.SWISS_BRUTAL ||
        theme.spec.style == ThemeStyle.RETRO_ARCADE ||
        theme.spec.style == ThemeStyle.BLUEPRINT_ARCH
    val nodeShape = if (squareNode) RoundedCornerShape(1.dp) else CircleShape

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .padding(theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        HolmModuleAiHeaderRow(
            title = title?.takeIf { it.isNotBlank() }
                ?: if (isEnglish) "Timeline" else "时间轴",
            onFocusHeader = onFocusHeader,
        )
        if (entries.isEmpty()) {
            Text(
                text = emptyTitle ?: if (isEnglish) "No timeline entries yet" else "暂无时间轴记录",
                style = MaterialTheme.typography.bodyMedium,
                color = theme.textSecondary,
                modifier = Modifier
                    .align(Alignment.CenterHorizontally)
                    .padding(vertical = 20.dp),
            )
            return@Column
        }

        entries.forEachIndexed { idx, entry ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.Top,
            ) {
                Column(
                    modifier = Modifier.width(20.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Spacer(modifier = Modifier.height(6.dp))
                    Box(
                        modifier = Modifier
                            .size(10.dp)
                            .clip(nodeShape)
                            .background(accent)
                            .border(1.5.dp, theme.bgCard, nodeShape),
                    )
                    if (idx < entries.lastIndex) {
                        Box(
                            modifier = Modifier
                                .padding(top = 4.dp)
                                .width(2.dp)
                                .height(42.dp)
                                .background(theme.border),
                        )
                    }
                }
                Spacer(modifier = Modifier.width(8.dp))
                Column(
                    modifier = Modifier
                        .weight(1f)
                        .clip(RoundedCornerShape(theme.cornerRadius.coerceAtLeast(6.dp)))
                        .background(theme.bgSurface)
                        .border(0.8.dp, theme.border, RoundedCornerShape(theme.cornerRadius.coerceAtLeast(6.dp)))
                        .clickable(enabled = onTap != null) { onTap?.invoke(entry) }
                        .padding(10.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = entry.dateLabel,
                            fontFamily = FontFamily.Monospace,
                            style = MaterialTheme.typography.labelSmall,
                            color = if (theme.spec.style == ThemeStyle.FILM_STUDIO) {
                                androidx.compose.ui.graphics.Color(if (theme.isDark) 0xFFE6B472 else 0xFF7F5318)
                            } else {
                                theme.textTertiary
                            },
                        )
                        if (!entry.badge.isNullOrBlank()) {
                            Text(
                                text = entry.badge,
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.accentFg,
                                modifier = Modifier
                                    .clip(RoundedCornerShape(if (theme.spec.style == ThemeStyle.WASHI_JOURNAL) 2.dp else 999.dp))
                                    .background(theme.accent)
                                    .padding(horizontal = 6.dp, vertical = 2.dp),
                            )
                        }
                    }
                    Text(
                        text = entry.title,
                        style = MaterialTheme.typography.bodyLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = theme.textPrimary,
                    )
                    if (!entry.subtitle.isNullOrBlank()) {
                        Text(
                            text = entry.subtitle,
                            style = MaterialTheme.typography.bodyMedium,
                            color = theme.textSecondary,
                        )
                    }
                    if (!entry.attachmentId.isNullOrBlank()) {
                        val thumbBmp = remember(entry.attachmentId) {
                            thumbnailLoader(entry.attachmentId)
                        }
                        if (thumbBmp != null) {
                            androidx.compose.foundation.Image(
                                bitmap = thumbBmp,
                                contentDescription = entry.title,
                                contentScale = androidx.compose.ui.layout.ContentScale.Crop,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .widthIn(max = 180.dp)
                                    .height(112.dp)
                                    .clip(RoundedCornerShape(8.dp)),
                            )
                        } else {
                            Text(
                                text = if (isEnglish) "Photo stored on original device" else "此照片仅保存在原设备",
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.textTertiary,
                                modifier = Modifier
                                    .clip(RoundedCornerShape(6.dp))
                                    .background(theme.bgCard)
                                    .border(0.8.dp, theme.border, RoundedCornerShape(6.dp))
                                    .padding(horizontal = 8.dp, vertical = 4.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}
