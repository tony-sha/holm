package app.holm.primitives

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.LocalHolmTheme

// ---------------------------------------------------------------------------
// Ephemeral In-Memory Cross-Filter Controller (0 SQLite writes)
// ---------------------------------------------------------------------------

class HolmCrossFilterState {
    private val active = mutableStateMapOf<String, String>()

    fun valueFor(channel: String): String? = active[channel]

    fun toggle(channel: String, value: String) {
        if (channel.isBlank()) return
        if (active[channel] == value || value.isBlank()) {
            active.remove(channel)
        } else {
            active[channel] = value
        }
    }

    fun clear(channel: String) {
        active.remove(channel)
    }

    fun clearAll() {
        active.clear()
    }

    fun activeEntries(): List<Pair<String, String>> = active.entries.map { it.key to it.value }
}

val LocalHolmCrossFilter = staticCompositionLocalOf<HolmCrossFilterState?> { null }

@Composable
fun HolmCrossFilterActiveBar(
    state: HolmCrossFilterState,
    modifier: Modifier = Modifier,
    isEnglish: Boolean = false,
) {
    val entries = state.activeEntries()
    if (entries.isEmpty()) return
    val theme = LocalHolmTheme.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        entries.forEach { (channel, value) ->
            val pill = RoundedCornerShape(999.dp)
            Row(
                modifier = Modifier
                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                    .clip(pill)
                    .background(theme.accent.copy(alpha = 0.14f))
                    .border(1.dp, theme.accent.copy(alpha = 0.45f), pill)
                    .clickable { state.clear(channel) }
                    .semantics {
                        role = Role.Button
                        contentDescription = if (isEnglish) {
                            "Clear filter $value"
                        } else {
                            "清除筛选 $value"
                        }
                        stateDescription = if (isEnglish) "Active filter" else "当前筛选"
                    }
                    .padding(horizontal = 12.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = if (isEnglish) "Filtered: $value ×" else "已筛选：$value ×",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.accent,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// ViewLens (single data source, 5 pure-client projection lenses)
// ---------------------------------------------------------------------------

enum class ViewLensMode(val wireName: String, val labelZh: String, val labelEn: String) {
    KANBAN("kanban", "看板", "Kanban"),
    QUADRANT("quadrant", "四象限", "Quadrant"),
    SHELF("shelf", "书架", "Shelf"),
    TIMELINE("timeline", "时间轴", "Timeline"),
    LIST("list", "列表", "List"),
    ;

    companion object {
        fun fromWire(value: String?): ViewLensMode =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: LIST
    }
}

@Immutable
data class ViewLensSpecItem(
    val id: String,
    val label: String,
    val mode: ViewLensMode,
)

@Immutable
data class ViewLensRecord(
    val recordId: String,
    val title: String,
    val subtitle: String? = null,
    val group: String = "",
    val dateLabel: String = "",
    val badge: String? = null,
    val xNorm: Double = 0.5,
    val yNorm: Double = 0.5,
    val coverAttachmentId: String? = null,
)

@Composable
fun HolmViewLens(
    lenses: List<ViewLensSpecItem>,
    records: List<ViewLensRecord>,
    modifier: Modifier = Modifier,
    title: String? = null,
    isEnglish: Boolean = false,
    onSelectRecord: (ViewLensRecord) -> Unit = {},
) {
    val theme = LocalHolmTheme.current
    val resolvedLenses = remember(lenses, isEnglish) {
        if (lenses.isNotEmpty()) {
            lenses
        } else {
            ViewLensMode.entries.map {
                ViewLensSpecItem(id = it.wireName, label = if (isEnglish) it.labelEn else it.labelZh, mode = it)
            }
        }
    }
    var activeLensId by remember(resolvedLenses) { mutableStateOf(resolvedLenses.first().id) }
    val activeLens = resolvedLenses.firstOrNull { it.id == activeLensId } ?: resolvedLenses.first()
    val crossFilter = LocalHolmCrossFilter.current
    val activeFilterVal = crossFilter?.activeEntries()?.firstOrNull()?.second
    val visibleRecords = remember(records, activeFilterVal) {
        if (activeFilterVal.isNullOrBlank()) {
            records
        } else {
            records.filter {
                it.group.equals(activeFilterVal, ignoreCase = true) ||
                    it.dateLabel.contains(activeFilterVal, ignoreCase = true) ||
                    it.title.contains(activeFilterVal, ignoreCase = true)
            }
        }
    }

    val shape = RoundedCornerShape(theme.cornerRadius)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .padding(theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        if (!title.isNullOrBlank()) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleMedium,
                color = theme.textPrimary,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.semantics { heading() },
            )
        }
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            resolvedLenses.forEach { lens ->
                val selected = lens.id == activeLens.id
                val pill = RoundedCornerShape(999.dp)
                Box(
                    modifier = Modifier
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .clip(pill)
                        .background(if (selected) theme.accent else theme.bgSurface)
                        .border(0.8.dp, if (selected) theme.accent else theme.border, pill)
                        .clickable { activeLensId = lens.id }
                        .semantics {
                            role = Role.Tab
                            this.selected = selected
                            contentDescription = if (isEnglish) {
                                "${lens.label} view"
                            } else {
                                "${lens.label}视图"
                            }
                            stateDescription = if (selected) {
                                if (isEnglish) "Active view" else "当前视图"
                            } else {
                                if (isEnglish) "Inactive view" else "未选中"
                            }
                        }
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = lens.label,
                        style = MaterialTheme.typography.labelSmall,
                        color = if (selected) theme.accentFg else theme.textSecondary,
                        fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                        maxLines = 1,
                    )
                }
            }
        }

        when (activeLens.mode) {
            ViewLensMode.KANBAN -> {
                val grouped = visibleRecords.groupBy { it.group.ifBlank { if (isEnglish) "Default" else "未分组" } }
                val cols = grouped.keys.map { key ->
                    KanbanColumnModel(key = key, label = key, count = grouped[key]?.size ?: 0)
                }
                val items = visibleRecords.map {
                    KanbanItemModel(
                        columnKey = it.group.ifBlank { if (isEnglish) "Default" else "未分组" },
                        recordId = it.recordId,
                        title = it.title,
                        subtitle = it.subtitle,
                        trailing = it.badge,
                    )
                }
                HolmKanbanBoard(
                    columns = cols,
                    items = items,
                    isEnglish = isEnglish,
                    onItemClick = { clicked ->
                        visibleRecords.firstOrNull { it.recordId == clicked.recordId }?.let(onSelectRecord)
                    },
                )
            }
            ViewLensMode.QUADRANT -> {
                val pts = visibleRecords.map {
                    QuadrantPointModel(
                        recordId = it.recordId,
                        label = it.title,
                        xNorm = it.xNorm,
                        yNorm = it.yNorm,
                        rawX = it.xNorm,
                        rawY = it.yNorm,
                    )
                }
                HolmQuadrantBoard(
                    label = activeLens.label,
                    points = pts,
                    isEnglish = isEnglish,
                    onPointClick = { pt ->
                        visibleRecords.firstOrNull { it.recordId == pt.recordId }?.let(onSelectRecord)
                    },
                )
            }
            ViewLensMode.SHELF -> {
                val covers = visibleRecords.map {
                    CoverItemModel(
                        recordId = it.recordId,
                        title = it.title,
                        subtitle = it.subtitle,
                        coverAttachmentId = it.coverAttachmentId,
                        badge = it.badge,
                    )
                }
                HolmCoverShelf(
                    items = covers,
                    columns = 3,
                    isEnglish = isEnglish,
                    onItemClick = { c ->
                        visibleRecords.firstOrNull { it.recordId == c.recordId }?.let(onSelectRecord)
                    },
                )
            }
            ViewLensMode.TIMELINE -> {
                val entries = visibleRecords.map {
                    TimelineEntryModel(
                        recordId = it.recordId,
                        dateLabel = it.dateLabel.ifBlank { "—" },
                        title = it.title,
                        subtitle = it.subtitle,
                        badge = it.badge,
                    )
                }
                HolmTimeline(
                    entries = entries,
                    isEnglish = isEnglish,
                    onTap = { e ->
                        visibleRecords.firstOrNull { it.recordId == e.recordId }?.let(onSelectRecord)
                    },
                )
            }
            ViewLensMode.LIST -> {
                if (visibleRecords.isEmpty()) {
                    Text(
                        text = if (isEnglish) "No items yet" else "暂无内容",
                        style = MaterialTheme.typography.bodyMedium,
                        color = theme.textSecondary,
                        modifier = Modifier.padding(vertical = 8.dp),
                    )
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        visibleRecords.forEach { rec ->
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .sizeIn(minHeight = 48.dp)
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(theme.bgSurface)
                                    .border(0.6.dp, theme.border, RoundedCornerShape(10.dp))
                                    .clickable { onSelectRecord(rec) }
                                    .semantics {
                                        role = Role.Button
                                        contentDescription = listOfNotNull(rec.title, rec.subtitle, rec.badge)
                                            .filter { it.isNotBlank() }
                                            .joinToString(", ")
                                        stateDescription = if (isEnglish) "Record" else "记录"
                                    }
                                    .padding(horizontal = 12.dp, vertical = 10.dp),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = rec.title,
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = theme.textPrimary,
                                        fontWeight = FontWeight.Medium,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    if (!rec.subtitle.isNullOrBlank()) {
                                        Text(
                                            text = rec.subtitle,
                                            style = MaterialTheme.typography.labelSmall,
                                            color = theme.textSecondary,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                }
                                if (!rec.badge.isNullOrBlank()) {
                                    Text(
                                        text = rec.badge,
                                        style = MaterialTheme.typography.labelSmall,
                                        color = theme.accent,
                                        fontWeight = FontWeight.SemiBold,
                                        maxLines = 1,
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
