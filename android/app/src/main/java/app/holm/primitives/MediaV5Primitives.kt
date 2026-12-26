package app.holm.primitives

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Photo
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.SwapHoriz
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.holm.media.CompareCardExporter
import app.holm.media.HolmLightboxDialog
import app.holm.media.LightboxMediaItem
import app.holm.theme.LocalHolmTheme
import app.holm.theme.ThemeStyle

// --- Pure helpers & models (INV-11) ---

enum class PinEdgePlacement {
    FLIP_RIGHT, // x < 0.15 -> flip bubble inward to the right
    CENTERED,
    FLIP_LEFT,  // x > 0.85 -> flip bubble inward to the left
}

object MediaV5Math {
    const val EDGE_LEFT_THRESHOLD = 0.15
    const val EDGE_RIGHT_THRESHOLD = 0.85

    fun clampUnit(value: Double): Double =
        if (!value.isFinite()) 0.5 else value.coerceIn(0.0, 1.0)

    fun classifyPinEdge(xNorm: Double): PinEdgePlacement {
        val x = clampUnit(xNorm)
        return when {
            x < EDGE_LEFT_THRESHOLD -> PinEdgePlacement.FLIP_RIGHT
            x > EDGE_RIGHT_THRESHOLD -> PinEdgePlacement.FLIP_LEFT
            else -> PinEdgePlacement.CENTERED
        }
    }

    /** Strict INV-11 primary key resolver: `_id` -> `record_id` -> `id`. */
    fun resolveRecordId(fields: Map<String, String>, fallback: String = ""): String {
        for (key in listOf("_id", "record_id", "id")) {
            val v = fields[key]?.trim()
            if (!v.isNullOrEmpty()) return v
        }
        return fallback
    }

    fun clampSplitRatio(ratio: Float): Float =
        if (!ratio.isFinite()) 0.5f else ratio.coerceIn(0.05f, 0.95f)

    fun dualRecordAttachmentId(item: ComparePairItemModel): String? =
        item.afterAttachmentId ?: item.beforeAttachmentId
}

data class PinboardPinModel(
    val recordId: String,
    val label: String,
    val note: String? = null,
    val xNorm: Double,
    val yNorm: Double,
    val tone: String? = null,
) {
    val clampedX: Double get() = MediaV5Math.clampUnit(xNorm)
    val clampedY: Double get() = MediaV5Math.clampUnit(yNorm)
}

data class ImagePinboardModel(
    val title: String? = null,
    val baseAttachmentId: String? = null,
    val pins: List<PinboardPinModel>,
)

data class FilmstripItemModel(
    val recordId: String,
    val attachmentId: String? = null,
    val dateLabel: String,
    val caption: String? = null,
    val hasThumb: Boolean = false,
)

data class FilmstripModel(
    val title: String? = null,
    val tone: String? = null,
    val items: List<FilmstripItemModel>,
)

data class ComparePairItemModel(
    val recordId: String,
    val beforeAttachmentId: String? = null,
    val afterAttachmentId: String? = null,
    val dateLabel: String? = null,
    val title: String? = null,
    val beforeText: String? = null,
    val afterText: String? = null,
) {
    val hasTextComparison: Boolean
        get() = (!beforeText.isNullOrBlank() || !afterText.isNullOrBlank()) &&
            beforeAttachmentId.isNullOrBlank() && afterAttachmentId.isNullOrBlank()
}

data class CompareSliderModel(
    val title: String? = null,
    val beforeLabel: String? = null,
    val afterLabel: String? = null,
    val allowExportCard: Boolean = false,
    val dualRecordMode: Boolean = false,
    val pairs: List<ComparePairItemModel>,
)

// --- ImagePinboard Composable (strictly dp offsets via LocalDensity, zero raw px) ---

@Composable
fun HolmImagePinboard(
    model: ImagePinboardModel,
    bitmapLoader: (String) -> Bitmap? = { null },
    isPreviewMode: Boolean = false,
    onPinTap: (PinboardPinModel) -> Unit = {},
    onPinAdd: (Double, Double) -> Unit = { _, _ -> },
    onFocusHeader: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val density = LocalDensity.current
    var selectedPinId by remember { mutableStateOf<String?>(null) }
    val baseBitmap = remember(model.baseAttachmentId) {
        model.baseAttachmentId?.let(bitmapLoader)
    }
    val cardShape = RoundedCornerShape(theme.cornerRadius)

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(cardShape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, cardShape)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        HolmHeaderAiFocusWrapper(
            onFocusHeader = onFocusHeader,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = model.title ?: "图钉标注板",
                    style = MaterialTheme.typography.titleMedium,
                    color = theme.textPrimary,
                )
                Text(
                    text = "${model.pins.size} 个标记",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                )
            }
        }

        BoxWithConstraints(
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(4f / 3f)
                .clip(RoundedCornerShape(10.dp))
                .background(theme.bgSurface)
                .pointerInput(isPreviewMode, selectedPinId) {
                    detectTapGestures { tapOffset ->
                        if (isPreviewMode) return@detectTapGestures
                        if (selectedPinId != null) {
                            selectedPinId = null
                            return@detectTapGestures
                        }
                        val widthDp = with(density) { size.width.toDp().value }
                        val heightDp = with(density) { size.height.toDp().value }
                        val tapXDp = with(density) { tapOffset.x.toDp().value }
                        val tapYDp = with(density) { tapOffset.y.toDp().value }
                        if (widthDp > 0f && heightDp > 0f) {
                            onPinAdd(
                                MediaV5Math.clampUnit((tapXDp / widthDp).toDouble()),
                                MediaV5Math.clampUnit((tapYDp / heightDp).toDouble()),
                            )
                        }
                    }
                },
        ) {
            val boardW = maxWidth
            val boardH = maxHeight

            if (baseBitmap != null && !baseBitmap.isRecycled) {
                Image(
                    bitmap = baseBitmap.asImageBitmap(),
                    contentDescription = model.title ?: "标注底图",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                Column(
                    modifier = Modifier.align(Alignment.Center),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(Icons.Outlined.Photo, contentDescription = null, tint = theme.textSecondary)
                    Text(
                        text = "仅保存在原设备",
                        style = MaterialTheme.typography.labelMedium,
                        color = theme.textSecondary,
                    )
                }
            }

            // All pin offsets & bubble coordinates strictly in Dp (INV-11)
            val pinSize = 24.dp
            val bubbleW = 148.dp
            model.pins.forEachIndexed { idx, pin ->
                val pinCenterX = boardW * pin.clampedX.toFloat()
                val pinCenterY = boardH * pin.clampedY.toFloat()
                val tint = if (pin.tone != null) theme.toneColor(pin.tone) else theme.accent
                val isSelected = selectedPinId == pin.recordId

                Box(
                    modifier = Modifier
                        .offset(
                            x = (pinCenterX - pinSize / 2).coerceIn(0.dp, (boardW - pinSize).coerceAtLeast(0.dp)),
                            y = (pinCenterY - pinSize / 2).coerceIn(0.dp, (boardH - pinSize).coerceAtLeast(0.dp)),
                        )
                        .size(pinSize)
                        .shadow(3.dp, CircleShape)
                        .clip(CircleShape)
                        .background(tint)
                        .border(2.dp, Color.White, CircleShape)
                        .semantics { contentDescription = pin.label }
                        .clickable(enabled = !isPreviewMode) {
                            selectedPinId = if (isSelected) null else pin.recordId
                            onPinTap(pin)
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = "${idx + 1}",
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                        color = Color.White,
                    )
                }

                if (isSelected) {
                    val edge = MediaV5Math.classifyPinEdge(pin.clampedX)
                    val rawBubbleX = when (edge) {
                        PinEdgePlacement.FLIP_RIGHT -> pinCenterX - 8.dp
                        PinEdgePlacement.FLIP_LEFT -> pinCenterX - bubbleW + 8.dp
                        PinEdgePlacement.CENTERED -> pinCenterX - bubbleW / 2
                    }
                    val maxBubbleX = (boardW - bubbleW - 6.dp).coerceAtLeast(6.dp)
                    val bubbleX = rawBubbleX.coerceIn(6.dp, maxBubbleX)
                    val bubbleY = (pinCenterY - 58.dp).coerceAtLeast(6.dp)

                    Surface(
                        modifier = Modifier
                            .offset(x = bubbleX, y = bubbleY)
                            .widthIn(max = bubbleW),
                        shape = RoundedCornerShape(8.dp),
                        color = theme.bgCard.copy(alpha = 0.96f),
                        shadowElevation = 4.dp,
                    ) {
                        Column(modifier = Modifier.padding(horizontal = 8.dp, vertical = 5.dp)) {
                            Text(
                                text = pin.label,
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = FontWeight.SemiBold,
                                color = theme.textPrimary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (!pin.note.isNullOrBlank()) {
                                Text(
                                    text = pin.note,
                                    fontSize = 10.sp,
                                    color = theme.textSecondary,
                                    maxLines = 2,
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

// --- Filmstrip Composable ---

@Composable
fun HolmFilmstrip(
    model: FilmstripModel,
    bitmapLoader: (String) -> Bitmap? = { null },
    isPreviewMode: Boolean = false,
    onTapItem: ((FilmstripItemModel) -> Unit)? = null,
    modifier: Modifier = Modifier,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    var lightboxIdx by remember { mutableStateOf<Int?>(null) }
    val cardShape = RoundedCornerShape(theme.cornerRadius)

    lightboxIdx?.let { startIdx ->
        val lbItems = model.items.map { item ->
            LightboxMediaItem(
                id = item.recordId,
                title = item.caption,
                dateLabel = item.dateLabel,
                bitmap = item.attachmentId?.let(bitmapLoader),
            )
        }
        HolmLightboxDialog(
            items = lbItems,
            initialIndex = startIdx,
            einkMode = theme.spec.style == ThemeStyle.EINK_MONO,
            onDismiss = { lightboxIdx = null },
        )
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(cardShape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, cardShape)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        HolmHeaderAiFocusWrapper(
            onFocusHeader = onFocusHeader,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = model.title ?: "时间胶片",
                    style = MaterialTheme.typography.titleMedium,
                    color = theme.textPrimary,
                )
                Text(
                    text = "${model.items.size} 帧",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                )
            }
        }

        if (model.items.isEmpty()) {
            Text(
                text = "暂无时间胶片照片",
                style = MaterialTheme.typography.bodySmall,
                color = theme.textSecondary,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = 16.dp),
                textAlign = TextAlign.Center,
            )
        } else {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                model.items.forEachIndexed { idx, item ->
                    val bmp = remember(item.attachmentId) {
                        item.attachmentId?.let(bitmapLoader)
                    }
                    Column(
                        modifier = Modifier
                            .width(156.dp)
                            .clickable(enabled = !isPreviewMode) {
                                if (onTapItem != null) {
                                    onTapItem(item)
                                } else {
                                    lightboxIdx = idx
                                }
                            },
                    ) {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .aspectRatio(4f / 3f)
                                .clip(RoundedCornerShape(8.dp))
                                .background(theme.bgSurface),
                            contentAlignment = Alignment.Center,
                        ) {
                            if (bmp != null && !bmp.isRecycled) {
                                Image(
                                    bitmap = bmp.asImageBitmap(),
                                    contentDescription = item.caption ?: item.dateLabel,
                                    contentScale = ContentScale.Crop,
                                    modifier = Modifier.fillMaxSize(),
                                )
                            } else {
                                Column(
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                    verticalArrangement = Arrangement.spacedBy(3.dp),
                                ) {
                                    Icon(
                                        imageVector = Icons.Outlined.Photo,
                                        contentDescription = null,
                                        tint = theme.textSecondary,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Text(
                                        text = "仅保存在原设备",
                                        fontSize = 9.sp,
                                        color = theme.textSecondary,
                                        textAlign = TextAlign.Center,
                                    )
                                }
                            }
                        }
                        Spacer(modifier = Modifier.height(6.dp))
                        if (item.dateLabel.isNotBlank()) {
                            Text(
                                text = item.dateLabel,
                                fontSize = 10.sp,
                                fontFamily = FontFamily.Monospace,
                                color = theme.textSecondary,
                                maxLines = 1,
                            )
                        }
                        if (!item.caption.isNullOrBlank()) {
                            Text(
                                text = item.caption,
                                style = MaterialTheme.typography.labelMedium,
                                color = theme.textPrimary,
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

// --- CompareSlider Composable ---

@Composable
fun HolmCompareSlider(
    model: CompareSliderModel,
    bitmapLoader: (String) -> Bitmap? = { null },
    isPreviewMode: Boolean = false,
    onExportPng: (ByteArray) -> Unit = {},
    onFocusHeader: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val density = LocalDensity.current
    var splitRatio by remember { mutableFloatStateOf(0.5f) }
    var beforeIndex by remember(model.pairs) { mutableIntStateOf(0) }
    var afterIndex by remember(model.pairs) { mutableIntStateOf((model.pairs.size - 1).coerceAtLeast(0)) }
    var exportStatus by remember { mutableStateOf<String?>(null) }

    val beforePair = model.pairs.getOrNull(beforeIndex)
    val afterPair = model.pairs.getOrNull(afterIndex)
    val beforeId = beforePair?.let {
        if (model.dualRecordMode) MediaV5Math.dualRecordAttachmentId(it) else it.beforeAttachmentId
    }
    val afterId = afterPair?.let {
        if (model.dualRecordMode) MediaV5Math.dualRecordAttachmentId(it) else it.afterAttachmentId
    }
    val beforeBmp = remember(beforeId) { beforeId?.let(bitmapLoader) }
    val afterBmp = remember(afterId) { afterId?.let(bitmapLoader) }
    val activeTextPair = beforePair?.takeIf { it.hasTextComparison }
        ?: model.pairs.firstOrNull { it.hasTextComparison }
    val isTextCurtainMode = activeTextPair != null && beforeBmp == null && afterBmp == null

    val beforeLabel = model.beforeLabel ?: "当时判断"
    val afterLabel = model.afterLabel ?: "实际结果"
    val cardShape = RoundedCornerShape(theme.cornerRadius)
    val vermilionCurtain = Color(0xFFB43B2E)

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(cardShape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, cardShape)
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        HolmHeaderAiFocusWrapper(
            onFocusHeader = onFocusHeader,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = model.title ?: "前后对比",
                    style = MaterialTheme.typography.titleMedium,
                    color = theme.textPrimary,
                )
                if (model.allowExportCard && !isPreviewMode) {
                    OutlinedButton(
                        onClick = {
                            runCatching {
                                CompareCardExporter.renderPurePixelPng(
                                    beforeBitmap = beforeBmp,
                                    afterBitmap = afterBmp,
                                    splitRatio = splitRatio,
                                )
                            }.onSuccess { bytes ->
                                onExportPng(bytes)
                                exportStatus = "已生成纯像素对比 PNG（不含位置与相机元数据）。"
                            }.onFailure {
                                exportStatus = it.message ?: "导出失败"
                            }
                        },
                    ) {
                        Icon(Icons.Outlined.Share, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.width(6.dp))
                        Text("导出对比图")
                    }
                }
            }
        }

        if (model.dualRecordMode && model.pairs.size >= 2) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                PairRecordSelector(
                    label = beforeLabel,
                    pairs = model.pairs,
                    selectedIndex = beforeIndex,
                    onSelect = { beforeIndex = it },
                    modifier = Modifier.weight(1f),
                )
                PairRecordSelector(
                    label = afterLabel,
                    pairs = model.pairs,
                    selectedIndex = afterIndex,
                    onSelect = { afterIndex = it },
                    modifier = Modifier.weight(1f),
                )
            }
        }

        BoxWithConstraints(
            modifier = Modifier
                .fillMaxWidth()
                .then(
                    if (isTextCurtainMode) Modifier.height(216.dp) else Modifier.aspectRatio(4f / 3f),
                )
                .clip(RoundedCornerShape(10.dp))
                .background(theme.bgSurface)
                .border(1.dp, theme.border, RoundedCornerShape(10.dp))
                .semantics {
                    val pct = (splitRatio * 100f).toInt()
                    contentDescription = model.title ?: "$beforeLabel 与 $afterLabel 对比拉帘"
                    stateDescription = "$beforeLabel $pct%，$afterLabel ${100 - pct}%"
                    setProgress { target ->
                        val snapped = (Math.round(target * 20f) / 20f)
                        splitRatio = MediaV5Math.clampSplitRatio(snapped)
                        true
                    }
                }
                .pointerInput(Unit) {
                    detectHorizontalDragGestures { change, dragAmount ->
                        change.consume()
                        val widthDp = with(density) { size.width.toDp().value }
                        val deltaDp = with(density) { dragAmount.toDp().value }
                        if (widthDp > 0f) {
                            splitRatio = MediaV5Math.clampSplitRatio(splitRatio + deltaDp / widthDp)
                        }
                    }
                }
                .pointerInput(Unit) {
                    detectTapGestures { tapOffset ->
                        val widthDp = with(density) { size.width.toDp().value }
                        val tapXDp = with(density) { tapOffset.x.toDp().value }
                        if (widthDp > 0f) {
                            splitRatio = MediaV5Math.clampSplitRatio(tapXDp / widthDp)
                        }
                    }
                },
        ) {
            val containerW = maxWidth
            val containerH = maxHeight
            val splitX = containerW * splitRatio

            if (activeTextPair != null) {
                // Side-by-side resizable editorial split curtain (no mid-line text slicing)
                val clamped = splitRatio.coerceIn(0.22f, 0.78f)
                val handleWidth = 20.dp
                val usableW = (containerW - handleWidth).coerceAtLeast(160.dp)
                val leftW = (usableW * clamped).coerceAtLeast(80.dp)
                val rightW = (usableW - leftW).coerceAtLeast(80.dp)
                Row(
                    modifier = Modifier.fillMaxSize(),
                ) {
                    Box(modifier = Modifier.width(leftW).fillMaxHeight()) {
                        EditorialTextComparePane(
                            label = beforeLabel,
                            title = activeTextPair.title,
                            body = activeTextPair.beforeText?.takeIf { it.isNotBlank() } ?: "记录当时判断与理由。",
                            isAfter = false,
                        )
                    }
                    Box(
                        modifier = Modifier
                            .width(handleWidth)
                            .fillMaxHeight()
                            .semantics {
                                contentDescription = "拖动红线对比 $beforeLabel 与 $afterLabel"
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        Box(
                            modifier = Modifier
                                .width(2.5.dp)
                                .fillMaxHeight()
                                .background(vermilionCurtain),
                        )
                        Surface(
                            modifier = Modifier.size(28.dp),
                            shape = CircleShape,
                            color = vermilionCurtain,
                            shadowElevation = 3.dp,
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Icon(
                                    imageVector = Icons.Outlined.SwapHoriz,
                                    contentDescription = null,
                                    tint = Color.White,
                                    modifier = Modifier.size(15.dp),
                                )
                            }
                        }
                    }
                    Box(modifier = Modifier.width(rightW).fillMaxHeight()) {
                        EditorialTextComparePane(
                            label = afterLabel,
                            title = activeTextPair.title,
                            body = activeTextPair.afterText?.takeIf { it.isNotBlank() } ?: "时间尚未揭晓，到期回看后写下实际结果。",
                            isAfter = true,
                        )
                    }
                }
            } else {
                // Right ("after") base layer
                CompareLayerContent(bitmap = afterBmp, label = afterLabel)

                // Left ("before") clipped layer
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .drawWithContent {
                            clipRect(right = size.width * splitRatio) {
                                this@drawWithContent.drawContent()
                            }
                        },
                ) {
                    CompareLayerContent(bitmap = beforeBmp, label = beforeLabel)
                }

                // Divider bar & >= 48dp accessible handle strictly positioned in Dp (INV-11)
                Box(
                    modifier = Modifier
                        .offset(x = (splitX - 1.dp).coerceIn(0.dp, (containerW - 2.dp).coerceAtLeast(0.dp)))
                        .width(2.dp)
                        .fillMaxHeight()
                        .background(Color.White.copy(alpha = 0.95f)),
                )
                Box(
                    modifier = Modifier
                        .offset(
                            x = (splitX - 24.dp).coerceIn(0.dp, (containerW - 48.dp).coerceAtLeast(0.dp)),
                            y = (containerH / 2 - 24.dp).coerceAtLeast(0.dp),
                        )
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .semantics {
                            contentDescription = "拖动红线对比 $beforeLabel 与 $afterLabel"
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Surface(
                        modifier = Modifier.size(32.dp),
                        shape = CircleShape,
                        color = Color.White,
                        shadowElevation = 4.dp,
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Icon(
                                imageVector = Icons.Outlined.SwapHoriz,
                                contentDescription = null,
                                tint = Color.Black.copy(alpha = 0.85f),
                                modifier = Modifier.size(16.dp),
                            )
                        }
                    }
                }
            }

            if (!isTextCurtainMode) {
                // Corner pills placed unclipped at outer container top with 44% width guard (Visual-P1-2)
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(10.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
                    verticalAlignment = Alignment.Top,
                ) {
                    Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                        ComparePill(text = beforeLabel)
                    }
                    Box(modifier = Modifier.weight(1f), contentAlignment = Alignment.CenterEnd) {
                        ComparePill(text = afterLabel)
                    }
                }
            }
        }

        exportStatus?.let { msg ->
            Text(text = msg, style = MaterialTheme.typography.labelSmall, color = theme.textSecondary)
        }
    }
}

@Composable
private fun EditorialTextComparePane(
    label: String,
    title: String?,
    body: String,
    isAfter: Boolean,
) {
    val theme = LocalHolmTheme.current
    val bg = if (isAfter) theme.bgCard else theme.bgSurface
    val labelTint = if (isAfter) theme.positive else Color(0xFFB43B2E)
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(bg)
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = if (isAfter) Arrangement.End else Arrangement.Start,
        ) {
            Text(
                text = label,
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
                color = labelTint,
            )
        }
        if (!title.isNullOrBlank()) {
            Text(
                text = title,
                style = MaterialTheme.typography.titleSmall.copy(fontFamily = FontFamily.Serif),
                fontWeight = FontWeight.SemiBold,
                color = theme.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Text(
            text = body,
            style = MaterialTheme.typography.bodyMedium.copy(
                fontFamily = FontFamily.Serif,
                lineHeight = 22.sp,
            ),
            color = theme.textPrimary,
            maxLines = 5,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun CompareLayerContent(bitmap: Bitmap?, label: String) {
    val theme = LocalHolmTheme.current
    if (bitmap != null && !bitmap.isRecycled) {
        Image(
            bitmap = bitmap.asImageBitmap(),
            contentDescription = label,
            contentScale = ContentScale.Crop,
            modifier = Modifier.fillMaxSize(),
        )
    } else {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(theme.bgSurface),
            contentAlignment = Alignment.Center,
        ) {
            Column(
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(Icons.Outlined.Photo, contentDescription = null, tint = theme.textSecondary)
                Text(text = "仅保存在原设备", fontSize = 11.sp, color = theme.textSecondary)
                Text(text = label, fontSize = 10.sp, color = theme.textTertiary)
            }
        }
    }
}

@Composable
private fun ComparePill(text: String) {
    Surface(
        shape = CircleShape,
        color = Color.Black.copy(alpha = 0.62f),
    ) {
        Text(
            text = text,
            fontSize = 11.sp,
            fontWeight = FontWeight.SemiBold,
            color = Color.White,
            maxLines = 1,
            overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
        )
    }
}

@Composable
private fun PairRecordSelector(
    label: String,
    pairs: List<ComparePairItemModel>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    var expanded by remember { mutableStateOf(false) }
    val selected = pairs.getOrNull(selectedIndex)
    val selectedTitle = selected?.dateLabel ?: selected?.title ?: "#${selectedIndex + 1}"

    Box(modifier = modifier) {
        OutlinedButton(
            onClick = { expanded = true },
            modifier = Modifier.fillMaxWidth(),
        ) {
            Text(
                text = "$label: $selectedTitle",
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.labelSmall,
            )
        }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            pairs.forEachIndexed { idx, item ->
                DropdownMenuItem(
                    text = { Text(item.dateLabel ?: item.title ?: "#${idx + 1}") },
                    onClick = {
                        onSelect(idx)
                        expanded = false
                    },
                )
            }
        }
    }
}
