package app.holm.primitives

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.HolmVectorAssetsV10
import app.holm.theme.HolmVectorSticker
import app.holm.theme.LocalHolmTheme

const val MAX_MICRO_ATOM_DEPTH: Int = 3
const val MAX_MICRO_ATOM_CHILDREN: Int = 6
const val MAX_MICRO_ATOM_NODES: Int = 16

enum class MicroMeterKind { BAR, RING, DOTS }
enum class MicroThumbAspect { SQUARE, PORTRAIT, LANDSCAPE }
enum class MicroSparkMark { LINE, BAR, AREA }

/**
 * Bounded micro-atom card layout tree (depth <= 3, children <= 6, total nodes <= 16).
 */
@Immutable
sealed class MicroAtomNode {
    data class Row(
        val spacingDp: Int = 6,
        val children: List<MicroAtomNode> = emptyList(),
    ) : MicroAtomNode()

    data class Col(
        val spacingDp: Int = 4,
        val children: List<MicroAtomNode> = emptyList(),
    ) : MicroAtomNode()

    data class MicroText(
        val value: String,
        val style: String? = null,
        val maxLines: Int = 2,
        val tone: String? = null,
    ) : MicroAtomNode()

    data class MicroBadge(
        val label: String,
        val icon: String? = null,
        val tone: String? = null,
    ) : MicroAtomNode()

    data class MicroMeter(
        val current: Double,
        val target: Double,
        val kind: MicroMeterKind = MicroMeterKind.BAR,
        val tone: String? = null,
    ) : MicroAtomNode()

    data class MicroThumb(
        val refId: String,
        val aspect: MicroThumbAspect = MicroThumbAspect.SQUARE,
    ) : MicroAtomNode()

    data class MicroSpark(
        val values: List<Double>,
        val mark: MicroSparkMark = MicroSparkMark.LINE,
        val tone: String? = null,
    ) : MicroAtomNode()

    data class MicroSpacer(val weight: Int = 1) : MicroAtomNode()
}

object MicroAtomValidator {
    fun depth(node: MicroAtomNode): Int = when (node) {
        is MicroAtomNode.Row -> 1 + (node.children.maxOfOrNull { depth(it) } ?: 0)
        is MicroAtomNode.Col -> 1 + (node.children.maxOfOrNull { depth(it) } ?: 0)
        else -> 1
    }

    fun countNodes(node: MicroAtomNode): Int = when (node) {
        is MicroAtomNode.Row -> 1 + node.children.sumOf { countNodes(it) }
        is MicroAtomNode.Col -> 1 + node.children.sumOf { countNodes(it) }
        else -> 1
    }

    fun isValid(root: MicroAtomNode): Boolean {
        if (depth(root) > MAX_MICRO_ATOM_DEPTH) return false
        if (countNodes(root) > MAX_MICRO_ATOM_NODES) return false
        return checkChildren(root)
    }

    private fun checkChildren(node: MicroAtomNode): Boolean = when (node) {
        is MicroAtomNode.Row -> node.children.size <= MAX_MICRO_ATOM_CHILDREN && node.children.all { checkChildren(it) }
        is MicroAtomNode.Col -> node.children.size <= MAX_MICRO_ATOM_CHILDREN && node.children.all { checkChildren(it) }
        else -> true
    }

    /** Safely normalizes tone_expr output strings (`"critical"` -> `"danger"`). */
    fun normalizeTone(raw: String?): String = when (raw?.trim()?.lowercase()) {
        "positive" -> "positive"
        "warning" -> "warning"
        "danger", "critical" -> "danger"
        "accent" -> "accent"
        else -> "neutral"
    }
}

@Composable
fun HolmMicroAtomCard(
    root: MicroAtomNode,
    modifier: Modifier = Modifier,
    thumbnailLoader: (String) -> ImageBitmap? = { null },
) {
    val theme = LocalHolmTheme.current
    val shape = RoundedCornerShape(theme.cornerRadius)
    if (MicroAtomValidator.depth(root) > MAX_MICRO_ATOM_DEPTH) return
    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .padding(theme.cardPadding),
    ) {
        RenderMicroAtom(node = root, depth = 1, thumbnailLoader = thumbnailLoader)
    }
}

@Composable
private fun RenderMicroAtom(
    node: MicroAtomNode,
    depth: Int,
    thumbnailLoader: (String) -> ImageBitmap?,
) {
    if (depth > MAX_MICRO_ATOM_DEPTH) return
    val theme = LocalHolmTheme.current

    when (node) {
        is MicroAtomNode.Row -> {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(node.spacingDp.coerceIn(0, 24).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                node.children.take(MAX_MICRO_ATOM_CHILDREN).forEach { child ->
                    if (child is MicroAtomNode.MicroSpacer) {
                        Spacer(modifier = Modifier.weight(child.weight.coerceIn(1, 4).toFloat()))
                    } else {
                        RenderMicroAtom(node = child, depth = depth + 1, thumbnailLoader = thumbnailLoader)
                    }
                }
            }
        }
        is MicroAtomNode.Col -> {
            Column(
                verticalArrangement = Arrangement.spacedBy(node.spacingDp.coerceIn(0, 24).dp),
            ) {
                node.children.take(MAX_MICRO_ATOM_CHILDREN).forEach { child ->
                    if (child is MicroAtomNode.MicroSpacer) {
                        Spacer(modifier = Modifier.height((child.weight.coerceIn(1, 4) * 4).dp))
                    } else {
                        RenderMicroAtom(node = child, depth = depth + 1, thumbnailLoader = thumbnailLoader)
                    }
                }
            }
        }
        is MicroAtomNode.MicroText -> {
            val toneColor = if (node.tone == null) theme.textPrimary else theme.toneColor(MicroAtomValidator.normalizeTone(node.tone))
            val textStyle = when (node.style?.lowercase()) {
                "title", "headline" -> MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.SemiBold)
                "caption", "label" -> MaterialTheme.typography.labelSmall
                "mono" -> MaterialTheme.typography.bodyMedium.copy(fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace)
                else -> MaterialTheme.typography.bodyMedium
            }
            Text(
                text = node.value,
                style = textStyle,
                color = toneColor,
                maxLines = node.maxLines.coerceIn(1, 3),
                overflow = TextOverflow.Ellipsis,
            )
        }
        is MicroAtomNode.MicroBadge -> {
            val color = theme.toneColor(MicroAtomValidator.normalizeTone(node.tone))
            val pill = RoundedCornerShape(999.dp)
            Row(
                modifier = Modifier
                    .clip(pill)
                    .background(color.copy(alpha = 0.14f))
                    .border(0.8.dp, color.copy(alpha = 0.35f), pill)
                    .padding(horizontal = 8.dp, vertical = 3.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (HolmVectorAssetsV10.isAllowedSticker(node.icon)) {
                    HolmVectorSticker(stickerId = node.icon!!, modifier = Modifier.size(12.dp))
                }
                Text(
                    text = node.label,
                    style = MaterialTheme.typography.labelSmall,
                    color = color,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        is MicroAtomNode.MicroMeter -> {
            val ratio = if (node.target.isFinite() && node.target > 0.0 && node.current.isFinite()) {
                (node.current / node.target).toFloat().coerceIn(0f, 1f)
            } else {
                0f
            }
            val color = theme.toneColor(MicroAtomValidator.normalizeTone(node.tone))
            when (node.kind) {
                MicroMeterKind.BAR -> HolmMorphProgressBar(
                    progress = ratio,
                    color = color,
                    height = 6.dp,
                    modifier = Modifier.width(88.dp),
                )
                MicroMeterKind.RING -> Canvas(modifier = Modifier.size(28.dp)) {
                    val strokeW = 3.dp.toPx()
                    drawCircle(
                        color = theme.border.copy(alpha = 0.45f),
                        style = Stroke(width = strokeW),
                    )
                    drawArc(
                        color = color,
                        startAngle = -90f,
                        sweepAngle = ratio * 360f,
                        useCenter = false,
                        style = Stroke(width = strokeW, cap = StrokeCap.Round),
                    )
                }
                MicroMeterKind.DOTS -> {
                    val total = 5
                    val filled = (ratio * total).toInt().coerceIn(0, total)
                    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                        for (i in 0 until total) {
                            Box(
                                modifier = Modifier
                                    .size(7.dp)
                                    .clip(CircleShape)
                                    .background(if (i < filled) color else theme.border.copy(alpha = 0.45f)),
                            )
                        }
                    }
                }
            }
        }
        is MicroAtomNode.MicroThumb -> {
            val ratio = when (node.aspect) {
                MicroThumbAspect.SQUARE -> 1f
                MicroThumbAspect.PORTRAIT -> 3f / 4f
                MicroThumbAspect.LANDSCAPE -> 4f / 3f
            }
            val thumbShape = RoundedCornerShape(8.dp)
            if (HolmVectorAssetsV10.isAllowedSticker(node.refId)) {
                Box(
                    modifier = Modifier
                        .size(36.dp)
                        .clip(thumbShape)
                        .background(theme.bgSurface),
                    contentAlignment = Alignment.Center,
                ) {
                    HolmVectorSticker(stickerId = node.refId, modifier = Modifier.size(26.dp))
                }
            } else {
                val bmp = thumbnailLoader(node.refId)
                if (bmp != null) {
                    Image(
                        bitmap = bmp,
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier
                            .width(44.dp)
                            .aspectRatio(ratio)
                            .clip(thumbShape),
                    )
                } else {
                    Box(
                        modifier = Modifier
                            .width(44.dp)
                            .aspectRatio(ratio)
                            .clip(thumbShape)
                            .background(theme.accent.copy(alpha = 0.14f))
                            .border(0.8.dp, theme.border, thumbShape),
                    )
                }
            }
        }
        is MicroAtomNode.MicroSpark -> {
            val color = theme.toneColor(MicroAtomValidator.normalizeTone(node.tone))
            val finite = node.values.filter { it.isFinite() }
            if (finite.isEmpty()) return
            val minV = finite.minOrNull() ?: 0.0
            val maxV = finite.maxOrNull() ?: 1.0
            val span = (maxV - minV).takeIf { it > 1e-6 } ?: 1.0
            Canvas(
                modifier = Modifier
                    .width(72.dp)
                    .height(22.dp),
            ) {
                val w = size.width
                val h = size.height
                val step = if (finite.size > 1) w / (finite.size - 1) else w
                when (node.mark) {
                    MicroSparkMark.BAR -> {
                        val bw = (w / finite.size.coerceAtLeast(1)) * 0.65f
                        finite.forEachIndexed { i, v ->
                            val frac = ((v - minV) / span).toFloat().coerceIn(0.08f, 1f)
                            val bh = h * frac
                            drawRoundRect(
                                color = color,
                                topLeft = Offset(i * (w / finite.size), h - bh),
                                size = Size(bw, bh),
                                cornerRadius = CornerRadius(1.5.dp.toPx(), 1.5.dp.toPx()),
                            )
                        }
                    }
                    MicroSparkMark.AREA, MicroSparkMark.LINE -> {
                        val linePath = Path()
                        finite.forEachIndexed { i, v ->
                            val x = i * step
                            val frac = ((v - minV) / span).toFloat().coerceIn(0f, 1f)
                            val y = h - frac * (h - 2.dp.toPx()) - 1.dp.toPx()
                            if (i == 0) linePath.moveTo(x, y) else linePath.lineTo(x, y)
                        }
                        if (node.mark == MicroSparkMark.AREA && finite.size > 1) {
                            val area = Path().apply {
                                addPath(linePath)
                                lineTo(w, h)
                                lineTo(0f, h)
                                close()
                            }
                            drawPath(area, color = color.copy(alpha = 0.2f))
                        }
                        drawPath(
                            path = linePath,
                            color = color,
                            style = Stroke(width = 1.6.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round),
                        )
                    }
                }
            }
        }
        is MicroAtomNode.MicroSpacer -> Spacer(modifier = Modifier.width((node.weight.coerceIn(1, 4) * 4).dp))
    }
}
