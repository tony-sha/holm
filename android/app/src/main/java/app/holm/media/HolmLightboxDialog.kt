package app.holm.media

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronLeft
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Photo
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import app.holm.ui.rememberHolmReducedMotion
import kotlin.math.roundToInt

data class LightboxMediaItem(
    val id: String,
    val title: String? = null,
    val dateLabel: String? = null,
    val bitmap: Bitmap? = null,
)

/**
 * Pure, unit-testable gesture clamping math for [HolmLightboxDialog] (TC-V050-29).
 * Uses dp-based clamping values so layouts stay strictly density-independent (INV-11).
 */
object LightboxGestureMath {
    const val MIN_SCALE = 1f
    const val MAX_SCALE = 3f
    const val DOUBLE_TAP_SCALE = 2.5f

    fun clampScale(scale: Float): Float =
        if (!scale.isFinite()) MIN_SCALE else scale.coerceIn(MIN_SCALE, MAX_SCALE)

    fun clampOffsetDp(
        offsetXDp: Float,
        offsetYDp: Float,
        scale: Float,
        containerWidthDp: Float,
        containerHeightDp: Float,
    ): Pair<Float, Float> {
        val s = clampScale(scale)
        if (s <= MIN_SCALE || containerWidthDp <= 0f || containerHeightDp <= 0f) {
            return 0f to 0f
        }
        val maxX = (containerWidthDp * (s - 1f)) / 2f
        val maxY = (containerHeightDp * (s - 1f)) / 2f
        val dx = if (offsetXDp.isFinite()) offsetXDp.coerceIn(-maxX, maxX) else 0f
        val dy = if (offsetYDp.isFinite()) offsetYDp.coerceIn(-maxY, maxY) else 0f
        return dx to dy
    }

    fun stepIndex(current: Int, delta: Int, count: Int): Int {
        if (count <= 0) return 0
        return (current + delta).coerceIn(0, count - 1)
    }
}

/**
 * Upgraded v0.5.0 gesture-driven large image viewer:
 * - Pinch zoom up to 3× and double-tap zoom toggle
 * - Viewport-clamped pan drag (tracked in `dp` via [LocalDensity], INV-11)
 * - Left/right swipe & arrow key switching, Escape dismiss
 * - Local deterministic ambient gradient background (`eink_mono` grayscale degradation)
 */
@Composable
fun HolmLightboxDialog(
    items: List<LightboxMediaItem>,
    initialIndex: Int = 0,
    defaultAccentHex: String = AmbientColorExtractor.SAFE_DEFAULT_ACCENT_HEX,
    einkMode: Boolean = false,
    onDismiss: () -> Unit,
) {
    val density = LocalDensity.current
    @Suppress("UNUSED_VARIABLE")
    val reduceMotion = rememberHolmReducedMotion()

    var currentIndex by remember(items) {
        mutableIntStateOf(if (items.isEmpty()) 0 else initialIndex.coerceIn(0, items.lastIndex))
    }
    var scale by remember(currentIndex) { mutableFloatStateOf(1f) }
    var offsetXDp by remember(currentIndex) { mutableFloatStateOf(0f) }
    var offsetYDp by remember(currentIndex) { mutableFloatStateOf(0f) }
    var swipeAccumulatorDp by remember(currentIndex) { mutableFloatStateOf(0f) }
    var containerSize by remember { mutableStateOf(IntSize.Zero) }

    val activeItem = items.getOrNull(currentIndex)
    val palette = remember(activeItem?.id, activeItem?.bitmap, einkMode, defaultAccentHex) {
        AmbientColorExtractor.extract(
            bitmap = activeItem?.bitmap,
            defaultAccentHex = defaultAccentHex,
            einkMode = einkMode,
        )
    }

    val backgroundBrush = if (einkMode) {
        Brush.linearGradient(listOf(palette.surfaceTintColor, Color(0xFFE0E0E0)))
    } else {
        Brush.linearGradient(listOf(palette.accentColor.copy(alpha = 0.42f), Color(0xEB0A0A0C)))
    }

    fun containerSizeDp(): Pair<Float, Float> = with(density) {
        containerSize.width.toDp().value to containerSize.height.toDp().value
    }

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(backgroundBrush)
                .onSizeChanged { containerSize = it }
                .onPreviewKeyEvent { event ->
                    if (event.type == KeyEventType.KeyDown) {
                        when (event.key) {
                            Key.Escape -> {
                                onDismiss()
                                true
                            }
                            Key.DirectionLeft -> {
                                currentIndex = LightboxGestureMath.stepIndex(currentIndex, -1, items.size)
                                true
                            }
                            Key.DirectionRight -> {
                                currentIndex = LightboxGestureMath.stepIndex(currentIndex, 1, items.size)
                                true
                            }
                            else -> false
                        }
                    } else {
                        false
                    }
                },
        ) {
            val bitmap = activeItem?.bitmap
            if (bitmap != null && !bitmap.isRecycled) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .clip(RectangleShape)
                        .pointerInput(currentIndex) {
                            detectTapGestures(
                                onDoubleTap = {
                                    if (scale > 1.1f) {
                                        scale = 1f
                                        offsetXDp = 0f
                                        offsetYDp = 0f
                                    } else {
                                        scale = LightboxGestureMath.DOUBLE_TAP_SCALE
                                    }
                                },
                            )
                        }
                        .pointerInput(currentIndex, containerSize) {
                            detectTransformGestures { _, pan, zoom, _ ->
                                val (cwDp, chDp) = containerSizeDp()
                                val panXDp = with(density) { pan.x.toDp().value }
                                val panYDp = with(density) { pan.y.toDp().value }
                                val nextScale = LightboxGestureMath.clampScale(scale * zoom)
                                if (nextScale > 1.01f) {
                                    val (dx, dy) = LightboxGestureMath.clampOffsetDp(
                                        offsetXDp + panXDp,
                                        offsetYDp + panYDp,
                                        nextScale,
                                        cwDp,
                                        chDp,
                                    )
                                    scale = nextScale
                                    offsetXDp = dx
                                    offsetYDp = dy
                                    swipeAccumulatorDp = 0f
                                } else {
                                    scale = 1f
                                    offsetXDp = 0f
                                    offsetYDp = 0f
                                    swipeAccumulatorDp += panXDp
                                    if (swipeAccumulatorDp < -64f) {
                                        currentIndex = LightboxGestureMath.stepIndex(currentIndex, 1, items.size)
                                        swipeAccumulatorDp = 0f
                                    } else if (swipeAccumulatorDp > 64f) {
                                        currentIndex = LightboxGestureMath.stepIndex(currentIndex, -1, items.size)
                                        swipeAccumulatorDp = 0f
                                    }
                                }
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    val txPx = with(density) { offsetXDp.dp.toPx() }
                    val tyPx = with(density) { offsetYDp.dp.toPx() }
                    Image(
                        bitmap = bitmap.asImageBitmap(),
                        contentDescription = activeItem.title ?: "查看照片",
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .fillMaxSize()
                            .graphicsLayer {
                                scaleX = scale
                                scaleY = scale
                                translationX = txPx
                                translationY = tyPx
                            },
                    )
                }
            } else {
                Column(
                    modifier = Modifier.align(Alignment.Center),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.Photo,
                        contentDescription = null,
                        tint = if (einkMode) Color.DarkGray else Color.White.copy(alpha = 0.7f),
                        modifier = Modifier.size(36.dp),
                    )
                    Text(
                        text = "仅保存在原设备",
                        style = MaterialTheme.typography.bodyMedium,
                        color = if (einkMode) Color.DarkGray else Color.White.copy(alpha = 0.85f),
                    )
                }
            }

            // Top bar
            val fgColor = if (einkMode) Color(0xFF1A1A1A) else Color.White
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .align(Alignment.TopCenter)
                    .padding(horizontal = 12.dp, vertical = 12.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Outlined.Close, contentDescription = "关闭", tint = fgColor)
                }
                val baseTitle = activeItem?.title?.takeIf { it.isNotBlank() } ?: "查看照片"
                val header = if (items.size > 1) "$baseTitle (${currentIndex + 1}/${items.size})" else baseTitle
                Text(text = header, style = MaterialTheme.typography.titleMedium, color = fgColor)
                if (scale > 1.01f) {
                    TextButton(onClick = {
                        scale = 1f
                        offsetXDp = 0f
                        offsetYDp = 0f
                    }) {
                        Text(text = "${(scale * 100).roundToInt()}%", color = fgColor)
                    }
                } else {
                    Box(modifier = Modifier.size(48.dp))
                }
            }

            if (items.size > 1) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .align(Alignment.Center)
                        .padding(horizontal = 8.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    if (currentIndex > 0) {
                        IconButton(onClick = {
                            currentIndex = LightboxGestureMath.stepIndex(currentIndex, -1, items.size)
                        }) {
                            Icon(Icons.Outlined.ChevronLeft, contentDescription = "上一张", tint = fgColor)
                        }
                    } else {
                        Box(modifier = Modifier.size(48.dp))
                    }
                    if (currentIndex + 1 < items.size) {
                        IconButton(onClick = {
                            currentIndex = LightboxGestureMath.stepIndex(currentIndex, 1, items.size)
                        }) {
                            Icon(Icons.Outlined.ChevronRight, contentDescription = "下一张", tint = fgColor)
                        }
                    } else {
                        Box(modifier = Modifier.size(48.dp))
                    }
                }
            }
        }
    }
}
