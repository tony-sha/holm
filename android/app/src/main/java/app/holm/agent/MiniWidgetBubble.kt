package app.holm.agent

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.LocalHolmTheme
import app.holm.ui.rememberHolmReducedMotion
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Native Jetpack Compose mini-widget rendered inside Q&A chat bubbles and briefing cards
 * (strictly 0 WebView, 0 base64 images, clipped via `Modifier.clip`).
 *
 * Includes a top-right "钉到首页" / "Pin to Home" action that triggers a sandboxed
 * `PatchOp::UiInsertNode` preview for human confirmation.
 */
@Composable
fun MiniWidgetBubble(
    widget: MiniWidgetPayload,
    onPinClick: (MiniWidgetPayload) -> Unit,
    modifier: Modifier = Modifier,
    isChinese: Boolean = true,
    showPinButton: Boolean = true,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val corner = RoundedCornerShape(12.dp)

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .clip(corner),
        shape = corner,
        color = theme.bgSurface,
        border = BorderStroke(1.dp, theme.border),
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
                    modifier = Modifier.weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Box(
                        modifier = Modifier
                            .size(8.dp)
                            .clip(CircleShape)
                            .background(theme.accent),
                    )
                    Text(
                        text = widget.title,
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.SemiBold,
                        color = theme.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                if (showPinButton) {
                    val pinShape = RoundedCornerShape(999.dp)
                    Surface(
                        shape = pinShape,
                        color = theme.accent.copy(alpha = 0.12f),
                        modifier = Modifier
                            .clip(pinShape)
                            .clickable { onPinClick(widget) },
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Outlined.PushPin,
                                contentDescription = if (isChinese) "钉到首页" else "Pin to home",
                                tint = theme.accent,
                                modifier = Modifier.size(13.dp),
                            )
                            Text(
                                text = if (isChinese) "钉到首页" else "Pin to home",
                                style = MaterialTheme.typography.labelSmall,
                                fontWeight = FontWeight.Medium,
                                color = theme.accent,
                            )
                        }
                    }
                }
            }

            when (widget.widgetKind) {
                MiniWidgetKind.METRIC_CARD -> {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.Bottom,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = widget.valueText.ifBlank { "—" },
                            style = MaterialTheme.typography.headlineSmall,
                            fontWeight = FontWeight.Bold,
                            color = theme.textPrimary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        widget.subtitle?.let { sub ->
                            Text(
                                text = sub,
                                style = MaterialTheme.typography.bodySmall,
                                color = theme.textSecondary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.padding(bottom = 2.dp),
                            )
                        }
                    }
                }

                MiniWidgetKind.PROGRESS_BAR -> {
                    val ratio = (widget.progress ?: 0.0).toFloat().coerceIn(0f, 1f)
                    val pct = (ratio * 100f).roundToInt()
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = widget.valueText.ifBlank { "$pct%" },
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Bold,
                            color = theme.textPrimary,
                        )
                        Text(
                            text = "$pct%",
                            style = MaterialTheme.typography.labelMedium,
                            color = theme.accent,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                    Canvas(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(10.dp)
                            .clip(RoundedCornerShape(999.dp)),
                    ) {
                        val radius = CornerRadius(size.height / 2f, size.height / 2f)
                        drawRoundRect(
                            color = theme.border.copy(alpha = 0.7f),
                            size = size,
                            cornerRadius = radius,
                        )
                        if (ratio > 0f) {
                            drawRoundRect(
                                color = if (ratio > 0.95f) theme.danger else if (ratio > 0.78f) theme.warning else theme.accent,
                                size = Size(size.width * ratio, size.height),
                                cornerRadius = radius,
                            )
                        }
                    }
                    widget.subtitle?.let { sub ->
                        Text(
                            text = sub,
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.textSecondary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                MiniWidgetKind.VISUAL_PLOT -> {
                    val pts = widget.points
                    if (pts.isEmpty()) {
                        Text(
                            text = if (isChinese) "暂无数据点" else "No data points yet",
                            style = MaterialTheme.typography.bodySmall,
                            color = theme.textSecondary,
                        )
                    } else {
                        Canvas(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(68.dp)
                                .clip(RoundedCornerShape(8.dp)),
                        ) {
                            val padH = 6.dp.toPx()
                            val padV = 8.dp.toPx()
                            val gap = 4.dp.toPx()
                            val cornerPx = 4.dp.toPx()
                            val lineStroke = 2.dp.toPx()
                            val dotRadius = 3.dp.toPx()

                            val usableW = max(1f, size.width - padH * 2f)
                            val usableH = max(1f, size.height - padV * 2f)
                            val maxVal = max(1e-6, pts.maxOf { max(0.0, it.value) })

                            // Subtle baseline rule
                            drawLine(
                                color = theme.border,
                                start = Offset(padH, size.height - padV),
                                end = Offset(size.width - padH, size.height - padV),
                                strokeWidth = 1.dp.toPx(),
                            )

                            val count = pts.size
                            val barW = max(3.dp.toPx(), (usableW - gap * (count - 1)) / count)
                            val trendPath = Path()
                            pts.forEachIndexed { idx, pt ->
                                val norm = (max(0.0, pt.value) / maxVal).toFloat().coerceIn(0f, 1f)
                                val barH = max(2.dp.toPx(), usableH * norm)
                                val x = padH + idx * (barW + gap)
                                val y = size.height - padV - barH
                                drawRoundRect(
                                    color = theme.accent.copy(alpha = if (idx == count - 1) 0.92f else 0.52f),
                                    topLeft = Offset(x, y),
                                    size = Size(barW, barH),
                                    cornerRadius = CornerRadius(cornerPx, cornerPx),
                                )
                                val cx = x + barW / 2f
                                if (idx == 0) trendPath.moveTo(cx, y) else trendPath.lineTo(cx, y)
                            }
                            if (!reduceMotion && count >= 2) {
                                drawPath(
                                    path = trendPath,
                                    color = theme.accent.copy(alpha = 0.85f),
                                    style = Stroke(width = lineStroke, cap = StrokeCap.Round),
                                )
                                val last = pts.last()
                                val lastNorm = (max(0.0, last.value) / maxVal).toFloat().coerceIn(0f, 1f)
                                val lastBarH = max(2.dp.toPx(), usableH * lastNorm)
                                val lastCx = padH + (count - 1) * (barW + gap) + barW / 2f
                                val lastY = size.height - padV - lastBarH
                                drawCircle(
                                    color = theme.accent,
                                    radius = dotRadius,
                                    center = Offset(lastCx, lastY),
                                )
                            }
                        }
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = pts.first().label,
                                style = MaterialTheme.typography.labelSmall,
                                color = theme.textSecondary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            widget.subtitle?.let { sub ->
                                Text(
                                    text = sub,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = theme.textSecondary,
                                    maxLines = 1,
                                )
                            }
                            Text(
                                text = pts.last().label,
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
