package app.holm.primitives

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import app.holm.theme.HolmPatternKind
import app.holm.theme.HolmPatternOverlay
import app.holm.theme.HolmVectorAssetsV10
import app.holm.theme.HolmVectorSticker
import app.holm.theme.LocalHolmTheme
import kotlin.math.roundToInt

@Immutable
data class MoodboardItemModel(
    val recordId: String,
    val caption: String,
    val mediaAttachmentId: String? = null,
    val xNorm: Float = 0.5f,
    val yNorm: Float = 0.5f,
    val angleDeg: Float = 0f,
    val stickerId: String? = null,
)

object MoodboardLogic {
    fun clampUnit(value: Float): Float = if (value.isFinite()) value.coerceIn(0f, 1f) else 0.5f
    fun clampAngle(deg: Float): Float = if (deg.isFinite()) deg.coerceIn(-6f, 6f) else 0f
}

/**
 * Polaroid corkboard collage with drag-and-drop coordinate clamping `[0.0, 1.0]`
 * and strict INV-11 clipping via `Modifier.clip(...)`.
 */
@Composable
fun HolmMoodboard(
    items: List<MoodboardItemModel>,
    modifier: Modifier = Modifier,
    title: String? = null,
    isEnglish: Boolean = false,
    thumbnailLoader: (String) -> ImageBitmap? = { null },
    onMoveItem: ((recordId: String, xNorm: Float, yNorm: Float) -> Unit)? = null,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val outerShape = RoundedCornerShape(theme.cornerRadius)
    val boardShape = RoundedCornerShape(12.dp)
    val density = LocalDensity.current

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(outerShape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, outerShape)
            .semantics {
                contentDescription = title?.takeIf { it.isNotBlank() }
                    ?: if (isEnglish) "Moodboard" else "情绪拼贴板"
                stateDescription = if (isEnglish) {
                    "${items.size} cards"
                } else {
                    "${items.size} 张卡片"
                }
            }
            .padding(theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (!title.isNullOrBlank()) {
            HolmHeaderAiFocusWrapper(
                onFocusHeader = onFocusHeader,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleMedium,
                    color = theme.textPrimary,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        BoxWithConstraints(
            modifier = Modifier
                .fillMaxWidth()
                .height(280.dp)
                .clip(boardShape)
                .background(if (theme.isDark) Color(0xFF2B241E) else Color(0xFFEBDCCB))
                .border(1.dp, theme.border, boardShape),
        ) {
            HolmPatternOverlay(
                pattern = HolmPatternKind.PAPER_GRAIN,
                tint = theme.textSecondary,
                modifier = Modifier.fillMaxSize(),
            )

            val boardWPx = with(density) { maxWidth.toPx() }
            val boardHPx = with(density) { maxHeight.toPx() }
            val cardW = 108.dp
            val cardH = 122.dp
            val cardWPx = with(density) { cardW.toPx() }
            val cardHPx = with(density) { cardH.toPx() }
            val safeWPx = (boardWPx - cardWPx).coerceAtLeast(1f)
            val safeHPx = (boardHPx - cardHPx).coerceAtLeast(1f)

            if (items.isEmpty()) {
                Text(
                    text = if (isEnglish) "Add a memory card to start" else "添加一张照片卡片开始拼贴",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                    modifier = Modifier.align(Alignment.Center),
                )
            } else {
                items.forEach { item ->
                    var xNorm by remember(item.recordId, item.xNorm) {
                        mutableFloatStateOf(MoodboardLogic.clampUnit(item.xNorm))
                    }
                    var yNorm by remember(item.recordId, item.yNorm) {
                        mutableFloatStateOf(MoodboardLogic.clampUnit(item.yNorm))
                    }
                    val angle = MoodboardLogic.clampAngle(item.angleDeg)
                    val safeSticker = item.stickerId?.takeIf { HolmVectorAssetsV10.isAllowedSticker(it) }

                    val a11yStep = 0.08f
                    val a11yActions = listOf(
                        CustomAccessibilityAction(
                            label = if (isEnglish) "Move left" else "向左移动",
                        ) {
                            xNorm = MoodboardLogic.clampUnit(xNorm - a11yStep)
                            onMoveItem?.invoke(item.recordId, xNorm, yNorm)
                            true
                        },
                        CustomAccessibilityAction(
                            label = if (isEnglish) "Move right" else "向右移动",
                        ) {
                            xNorm = MoodboardLogic.clampUnit(xNorm + a11yStep)
                            onMoveItem?.invoke(item.recordId, xNorm, yNorm)
                            true
                        },
                        CustomAccessibilityAction(
                            label = if (isEnglish) "Move up" else "向上移动",
                        ) {
                            yNorm = MoodboardLogic.clampUnit(yNorm - a11yStep)
                            onMoveItem?.invoke(item.recordId, xNorm, yNorm)
                            true
                        },
                        CustomAccessibilityAction(
                            label = if (isEnglish) "Move down" else "向下移动",
                        ) {
                            yNorm = MoodboardLogic.clampUnit(yNorm + a11yStep)
                            onMoveItem?.invoke(item.recordId, xNorm, yNorm)
                            true
                        },
                    )
                    val xPct = (xNorm * 100f).roundToInt()
                    val yPct = (yNorm * 100f).roundToInt()

                    Box(
                        modifier = Modifier
                            .offset {
                                IntOffset(
                                    x = (xNorm * safeWPx).roundToInt(),
                                    y = (yNorm * safeHPx).roundToInt(),
                                )
                            }
                            .rotate(angle)
                            .width(cardW)
                            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                            .shadow(4.dp, RectangleShape)
                            .clip(RectangleShape)
                            .background(Color.White)
                            .border(0.6.dp, Color(0xFFD6D3D1), RectangleShape)
                            .semantics {
                                role = Role.Button
                                contentDescription = item.caption
                                stateDescription = if (isEnglish) {
                                    "Position $xPct% across, $yPct% down"
                                } else {
                                    "位置 横向 $xPct%，纵向 $yPct%"
                                }
                                customActions = a11yActions
                            }
                            .pointerInput(item.recordId, safeWPx, safeHPx) {
                                detectDragGestures(
                                    onDragEnd = {
                                        onMoveItem?.invoke(item.recordId, xNorm, yNorm)
                                    },
                                    onDrag = { change, dragAmount ->
                                        change.consume()
                                        xNorm = MoodboardLogic.clampUnit(xNorm + dragAmount.x / safeWPx)
                                        yNorm = MoodboardLogic.clampUnit(yNorm + dragAmount.y / safeHPx)
                                    },
                                )
                            }
                            .padding(start = 6.dp, top = 6.dp, end = 6.dp, bottom = 8.dp),
                    ) {
                        Column(
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(78.dp)
                                    .clip(RoundedCornerShape(2.dp))
                                    .background(theme.bgSurface),
                                contentAlignment = Alignment.Center,
                            ) {
                                val bmp = item.mediaAttachmentId?.let(thumbnailLoader)
                                if (bmp != null) {
                                    Image(
                                        bitmap = bmp,
                                        contentDescription = item.caption,
                                        contentScale = ContentScale.Crop,
                                        modifier = Modifier.fillMaxSize(),
                                    )
                                } else if (safeSticker != null) {
                                    HolmVectorSticker(stickerId = safeSticker, modifier = Modifier.size(34.dp))
                                } else {
                                    HolmPatternOverlay(
                                        pattern = HolmPatternKind.HALFTONE_SOFT,
                                        tint = theme.accent,
                                        modifier = Modifier.fillMaxSize(),
                                    )
                                }
                            }
                            Text(
                                text = item.caption,
                                style = MaterialTheme.typography.labelSmall,
                                color = Color(0xFF1C1917),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (safeSticker != null) {
                            HolmVectorSticker(
                                stickerId = safeSticker,
                                modifier = Modifier
                                    .align(Alignment.TopCenter)
                                    .size(width = 34.dp, height = 10.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}
