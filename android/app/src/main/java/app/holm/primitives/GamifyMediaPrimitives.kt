package app.holm.primitives

import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Casino
import androidx.compose.material.icons.outlined.Photo
import androidx.compose.material.icons.outlined.Verified
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.holm.theme.LocalHolmTheme
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.random.Random

// --- Standalone models mirroring FlatNodeKind::{StampGrid, RandomPicker, MediaGallery} ---

data class StampCellModel(
    val dateIso: String,
    val stamped: Boolean,
    val label: String,
)

data class StampGridModel(
    val title: String? = null,
    val targetCount: Int = 30,
    val currentStreak: Int = 0,
    val longestStreak: Int = 0,
    val stampIcon: String = "seal.fill",
    val tone: String? = null,
    val cells: List<StampCellModel>,
) {
    val clampedTargetCount: Int get() = targetCount.coerceIn(1, 366)
    val stampedCount: Int get() = cells.count { it.stamped }
}

enum class PickerStyleKind(val wireName: String) {
    WHEEL("wheel"),
    BLIND_BOX("blind_box"),
}

data class PickerCandidateModel(
    val id: String,
    val label: String,
    val value: String,
)

data class RandomPickerModel(
    val title: String? = null,
    val buttonLabel: String = "抽一个",
    val style: PickerStyleKind = PickerStyleKind.WHEEL,
    val tone: String? = null,
    val candidates: List<PickerCandidateModel>,
) {
    val boundedCandidates: List<PickerCandidateModel> get() = candidates.take(64)
}

data class MediaGalleryItemModel(
    val recordId: String,
    val attachmentId: String? = null,
    val caption: String? = null,
    val dateLabel: String? = null,
    val hasThumb: Boolean = false,
)

data class MediaGalleryModel(
    val columns: Int = 3,
    val items: List<MediaGalleryItemModel>,
) {
    val clampedColumns: Int get() = columns.coerceIn(2, 4)
}

// --- StampGrid Composable ---

@Composable
fun HolmStampGrid(
    model: StampGridModel,
    isPreviewMode: Boolean = false,
    onStamp: (StampCellModel) -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val tint = if (model.tone != null) theme.toneColor(model.tone) else theme.accent
    var recentlyStamped by remember { mutableStateOf<String?>(null) }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(theme.cornerRadius))
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, RoundedCornerShape(theme.cornerRadius))
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = model.title ?: "印章打卡墙",
                style = MaterialTheme.typography.titleMedium,
                color = theme.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Spacer(modifier = Modifier.width(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                StampBadge(
                    text = "连击 ${model.currentStreak} 天",
                    bg = theme.positive.copy(alpha = 0.14f),
                    fg = theme.positive,
                )
                StampBadge(
                    text = "${model.stampedCount}/${model.clampedTargetCount}",
                    bg = tint.copy(alpha = 0.14f),
                    fg = tint,
                )
            }
        }

        if (model.longestStreak > 0) {
            Text(
                text = "最长连续 ${model.longestStreak} 天 · 点击空白格立即盖章",
                style = MaterialTheme.typography.labelSmall,
                color = theme.textSecondary,
            )
        }

        val cols = 6
        val rows = model.cells.chunked(cols)
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            rows.forEach { rowCells ->
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    rowCells.forEach { cell ->
                        val isActive = cell.stamped || recentlyStamped == cell.dateIso
                        val scale by animateFloatAsState(
                            targetValue = if (recentlyStamped == cell.dateIso) 1.08f else 1f,
                            animationSpec = spring(dampingRatio = Spring.DampingRatioMediumBouncy),
                            label = "stampScale",
                        )
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .aspectRatio(1f)
                                .scale(scale)
                                .clip(RoundedCornerShape(10.dp))
                                .background(
                                    if (isActive) tint.copy(alpha = 0.15f) else theme.bgSurface,
                                )
                                .border(
                                    width = if (isActive) 1.5.dp else 1.dp,
                                    color = if (isActive) tint.copy(alpha = 0.65f) else theme.border,
                                    shape = RoundedCornerShape(10.dp),
                                )
                                .clickable(enabled = !isPreviewMode && !cell.stamped) {
                                    recentlyStamped = cell.dateIso
                                    onStamp(cell)
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            Column(
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(2.dp),
                            ) {
                                Icon(
                                    imageVector = if (isActive) Icons.Outlined.Verified else Icons.Outlined.Add,
                                    contentDescription = if (isActive) "${cell.dateIso} 已盖章" else "给 ${cell.dateIso} 盖章",
                                    tint = if (isActive) tint else theme.textSecondary.copy(alpha = 0.55f),
                                    modifier = Modifier.size(16.dp),
                                )
                                Text(
                                    text = cell.label,
                                    fontSize = 9.sp,
                                    fontFamily = FontFamily.Monospace,
                                    color = if (isActive) tint else theme.textSecondary,
                                    maxLines = 1,
                                )
                            }
                        }
                    }
                    repeat(cols - rowCells.size) {
                        Spacer(modifier = Modifier.weight(1f))
                    }
                }
            }
        }
    }
}

@Composable
private fun StampBadge(
    text: String,
    bg: androidx.compose.ui.graphics.Color,
    fg: androidx.compose.ui.graphics.Color,
) {
    Surface(
        color = bg,
        shape = CircleShape,
    ) {
        Text(
            text = text,
            color = fg,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
        )
    }
}

// --- RandomPicker Composable ---

@Composable
fun HolmRandomPicker(
    model: RandomPickerModel,
    isPreviewMode: Boolean = false,
    onPick: ((PickerCandidateModel) -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val tint = if (model.tone != null) theme.toneColor(model.tone) else theme.accent
    val candidates = model.boundedCandidates
    val scope = rememberCoroutineScope()

    var isSpinning by remember { mutableStateOf(false) }
    var spinStep by remember { mutableIntStateOf(0) }
    var picked by remember { mutableStateOf<PickerCandidateModel?>(null) }

    LaunchedEffect(candidates) {
        if (picked != null && candidates.none { it.id == picked?.id }) {
            picked = null
        }
    }

    val stageLabel = when {
        candidates.isEmpty() -> "先添加候选选项"
        isSpinning -> candidates[spinStep % candidates.size].label
        picked != null -> picked!!.label
        else -> "点击下方开始抽取"
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(theme.cornerRadius))
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, RoundedCornerShape(theme.cornerRadius))
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = model.title ?: "随机抽签",
                    style = MaterialTheme.typography.titleMedium,
                    color = theme.textPrimary,
                )
                Text(
                    text = "共 ${candidates.size} 个候选",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                )
            }
            StampBadge(
                text = if (model.style == PickerStyleKind.BLIND_BOX) "盲盒" else "转盘",
                bg = tint.copy(alpha = 0.14f),
                fg = tint,
            )
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(12.dp))
                .background(tint.copy(alpha = if (picked != null) 0.14f else 0.06f))
                .border(1.dp, tint.copy(alpha = if (picked != null) 0.55f else 0.2f), RoundedCornerShape(12.dp))
                .padding(horizontal = 16.dp, vertical = 22.dp),
            contentAlignment = Alignment.Center,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = if (model.style == PickerStyleKind.BLIND_BOX) Icons.Outlined.Casino else Icons.Outlined.AutoAwesome,
                    contentDescription = null,
                    tint = tint,
                )
                Text(
                    text = stageLabel,
                    style = MaterialTheme.typography.titleLarge,
                    color = theme.textPrimary,
                    textAlign = TextAlign.Center,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Button(
                onClick = {
                    if (isSpinning || candidates.isEmpty()) return@Button
                    val winner = candidates[Random.nextInt(candidates.size)]
                    isSpinning = true
                    scope.launch {
                        for (tick in 0 until 8) {
                            spinStep = tick
                            delay(55L + tick * 18L)
                        }
                        picked = winner
                        isSpinning = false
                    }
                },
                enabled = !isPreviewMode && !isSpinning && candidates.isNotEmpty(),
                colors = ButtonDefaults.buttonColors(containerColor = tint),
                modifier = Modifier.weight(1f),
            ) {
                Text(text = if (isSpinning) "抽取中…" else model.buttonLabel)
            }
            if (picked != null && onPick != null) {
                OutlinedButton(
                    onClick = { picked?.let(onPick) },
                    enabled = !isPreviewMode,
                ) {
                    Text(text = "记录")
                }
            }
        }
    }
}

// --- MediaGallery Composable ---

@Composable
fun HolmMediaGallery(
    model: MediaGalleryModel,
    isPreviewMode: Boolean = false,
    thumbnailLoader: (String) -> ImageBitmap? = { null },
    fullImageLoader: (String) -> ImageBitmap? = thumbnailLoader,
    onTapItem: (MediaGalleryItemModel) -> Unit = {},
    onAddPhoto: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val cols = model.clampedColumns
    var lightboxItem by remember { mutableStateOf<MediaGalleryItemModel?>(null) }

    lightboxItem?.let { selected ->
        val fullBmp = remember(selected.attachmentId) {
            selected.attachmentId?.let(fullImageLoader)
        }
        androidx.compose.ui.window.Dialog(onDismissRequest = { lightboxItem = null }) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(16.dp))
                    .background(theme.bgCard)
                    .padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (fullBmp != null) {
                    androidx.compose.foundation.Image(
                        bitmap = fullBmp,
                        contentDescription = selected.caption ?: "本地照片",
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .fillMaxWidth()
                            .aspectRatio(4f / 3f)
                            .clip(RoundedCornerShape(10.dp)),
                    )
                }
                if (!selected.caption.isNullOrBlank()) {
                    Text(selected.caption, style = MaterialTheme.typography.titleMedium, color = theme.textPrimary)
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    androidx.compose.material3.TextButton(onClick = { lightboxItem = null }) {
                        Text("关闭")
                    }
                }
            }
        }
    }

    if (model.items.isEmpty()) {
        Column(
            modifier = modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(theme.cornerRadius))
                .background(theme.bgCard)
                .border(theme.borderWidth, theme.border, RoundedCornerShape(theme.cornerRadius))
                .padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                imageVector = Icons.Outlined.Photo,
                contentDescription = null,
                tint = theme.textSecondary,
                modifier = Modifier.size(28.dp),
            )
            Text(
                text = "还没有本地照片",
                style = MaterialTheme.typography.titleMedium,
                color = theme.textPrimary,
            )
            Text(
                text = "照片仅保存在当前设备，不会上传云端。",
                style = MaterialTheme.typography.bodyMedium,
                color = theme.textSecondary,
                textAlign = TextAlign.Center,
            )
            if (onAddPhoto != null && !isPreviewMode) {
                Spacer(modifier = Modifier.height(4.dp))
                Button(onClick = onAddPhoto) {
                    Text(text = "添加照片")
                }
            }
        }
        return
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        model.items.chunked(cols).forEach { rowItems ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                rowItems.forEach { item ->
                    val bitmap = remember(item.attachmentId) {
                        item.attachmentId?.let(thumbnailLoader)
                    }
                    Column(
                        modifier = Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(theme.cornerRadius))
                            .background(theme.bgCard)
                            .border(theme.borderWidth, theme.border, RoundedCornerShape(theme.cornerRadius))
                            .clickable(enabled = !isPreviewMode) {
                                if (bitmap != null) {
                                    lightboxItem = item
                                } else {
                                    onTapItem(item)
                                }
                            },
                    ) {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .aspectRatio(4f / 3f)
                                .clip(RoundedCornerShape(topStart = theme.cornerRadius, topEnd = theme.cornerRadius))
                                .background(theme.bgSurface),
                            contentAlignment = Alignment.Center,
                        ) {
                            if (bitmap != null) {
                                androidx.compose.foundation.Image(
                                    bitmap = bitmap,
                                    contentDescription = item.caption ?: "本地照片",
                                    contentScale = ContentScale.Crop,
                                    modifier = Modifier.matchParentSize(),
                                )
                            } else {
                                Column(
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                    verticalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Icon(
                                        imageVector = Icons.Outlined.Photo,
                                        contentDescription = null,
                                        tint = theme.textSecondary,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Text(
                                        text = if (item.attachmentId == null) "暂无图片" else "仅原设备可见",
                                        fontSize = 10.sp,
                                        color = theme.textSecondary,
                                        maxLines = 1,
                                    )
                                }
                            }
                        }
                        if (!item.caption.isNullOrBlank() || !item.dateLabel.isNullOrBlank()) {
                            Column(modifier = Modifier.padding(8.dp)) {
                                if (!item.caption.isNullOrBlank()) {
                                    Text(
                                        text = item.caption,
                                        style = MaterialTheme.typography.labelLarge,
                                        color = theme.textPrimary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                if (!item.dateLabel.isNullOrBlank()) {
                                    Text(
                                        text = item.dateLabel,
                                        fontSize = 10.sp,
                                        fontFamily = FontFamily.Monospace,
                                        color = theme.textSecondary,
                                        maxLines = 1,
                                    )
                                }
                            }
                        }
                    }
                }
                repeat(cols - rowItems.size) {
                    Spacer(modifier = Modifier.weight(1f))
                }
            }
        }
    }
}
