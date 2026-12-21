package app.holm.primitives

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.ChartVisualKind
import app.holm.theme.LocalHolmTheme
import uniffi.holm_ffi.FfiChartPoint
import uniffi.holm_ffi.FfiChartType
import uniffi.holm_ffi.FfiThresholdLine
import uniffi.holm_ffi.FfiTone
import kotlin.math.max
import kotlin.math.min

/**
 * Native Compose Canvas renderer for all 5 Holm chart types (`Bar`, `Line`, `Area`, `Pie`, `HorizontalBar`),
 * visually linked to all 6 creative themes (`ChartVisualKind`).
 */
@Composable
fun HolmChartCard(
    chartType: FfiChartType,
    title: String?,
    yLabel: String?,
    thresholdLine: FfiThresholdLine?,
    tone: FfiTone?,
    points: List<FfiChartPoint>,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val baseColor = when (tone) {
        FfiTone.POSITIVE -> theme.positive
        FfiTone.WARNING -> theme.warning
        FfiTone.DANGER -> theme.danger
        FfiTone.NEUTRAL -> theme.textPrimary
        else -> theme.accent
    }
    val shape = RoundedCornerShape(theme.cornerRadius)

    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .padding(theme.cardPadding),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (!title.isNullOrBlank() || !yLabel.isNullOrBlank()) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = title.orEmpty(),
                        style = MaterialTheme.typography.titleMedium,
                        color = theme.textPrimary,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (!yLabel.isNullOrBlank()) {
                        Text(
                            text = yLabel,
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.textSecondary,
                        )
                    }
                }
            }

            if (points.isEmpty()) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(120.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = "—",
                        color = theme.textSecondary,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            } else {
                when (chartType) {
                    FfiChartType.BAR -> BarOrColumnChart(
                        points = points,
                        baseColor = baseColor,
                        threshold = thresholdLine,
                        chartKind = theme.chartKind,
                        gridColor = theme.border,
                    )
                    FfiChartType.LINE -> LineOrAreaChart(
                        points = points,
                        baseColor = baseColor,
                        threshold = thresholdLine,
                        chartKind = theme.chartKind,
                        gridColor = theme.border,
                        filled = false,
                    )
                    FfiChartType.AREA -> LineOrAreaChart(
                        points = points,
                        baseColor = baseColor,
                        threshold = thresholdLine,
                        chartKind = theme.chartKind,
                        gridColor = theme.border,
                        filled = true,
                    )
                    FfiChartType.PIE -> PieChartView(
                        points = points,
                        baseColor = baseColor,
                        chartKind = theme.chartKind,
                        textPrimary = theme.textPrimary,
                        textSecondary = theme.textSecondary,
                        cardBg = theme.bgCard,
                    )
                    FfiChartType.HORIZONTAL_BAR -> HorizontalBarChartView(
                        points = points,
                        baseColor = baseColor,
                        chartKind = theme.chartKind,
                        textPrimary = theme.textPrimary,
                        textSecondary = theme.textSecondary,
                        trackColor = theme.border.copy(alpha = 0.25f),
                    )
                }

                if (chartType != FfiChartType.PIE && chartType != FfiChartType.HORIZONTAL_BAR) {
                    val labelStep = max(1, (points.size + 5) / 6)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        points.forEachIndexed { idx, p ->
                            if (idx % labelStep == 0 || idx == points.lastIndex) {
                                Text(
                                    text = p.xLabel.take(6),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = theme.textSecondary,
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

@Composable
private fun BarOrColumnChart(
    points: List<FfiChartPoint>,
    baseColor: Color,
    threshold: FfiThresholdLine?,
    chartKind: ChartVisualKind,
    gridColor: Color,
) {
    val maxVal = max(
        points.maxOfOrNull { it.y } ?: 1.0,
        threshold?.value ?: 0.0,
    ).coerceAtLeast(1.0)

    val cornerPx = when (chartKind) {
        ChartVisualKind.ROUNDED_SMOOTH -> 10f
        ChartVisualKind.GLASS_CAPSULE, ChartVisualKind.CLAY_CAPSULE -> 24f
        ChartVisualKind.WASHI_SOFT, ChartVisualKind.ZEN_ORGANIC -> 8f
        ChartVisualKind.SHARP_EDITORIAL,
        ChartVisualKind.BRUTAL_STEPPED,
        ChartVisualKind.EINK_HATCHED,
        ChartVisualKind.ARCADE_PIXEL,
        ChartVisualKind.BLUEPRINT_DRAFT,
        -> 0f
        ChartVisualKind.TELEMETRY_GLOW, ChartVisualKind.FILM_FRAME -> 4f
    }

    Canvas(
        modifier = Modifier
            .fillMaxWidth()
            .height(156.dp),
    ) {
        val w = size.width
        val h = size.height
        val count = points.size.coerceAtLeast(1)
        val slot = w / count
        val barWidth = when (chartKind) {
            ChartVisualKind.TELEMETRY_GLOW -> slot * 0.42f
            ChartVisualKind.GLASS_CAPSULE -> slot * 0.56f
            else -> slot * 0.64f
        }.coerceAtLeast(4f)

        // Subtle baseline & mid gridline
        drawLine(gridColor, Offset(0f, h - 1f), Offset(w, h - 1f), strokeWidth = 1.5f)
        drawLine(gridColor.copy(alpha = 0.45f), Offset(0f, h * 0.5f), Offset(w, h * 0.5f), strokeWidth = 1f)

        points.forEachIndexed { idx, p ->
            val ratio = (p.y / maxVal).toFloat().coerceIn(0f, 1f)
            val barH = max(2f, ratio * (h - 8f))
            val left = idx * slot + (slot - barWidth) / 2f
            val top = h - barH

            if (chartKind == ChartVisualKind.EINK_HATCHED) {
                drawHatchedBar(left, top, barWidth, barH, baseColor)
            } else {
                drawRoundRect(
                    color = baseColor,
                    topLeft = Offset(left, top),
                    size = Size(barWidth, barH),
                    cornerRadius = CornerRadius(cornerPx, cornerPx),
                )
                if (chartKind == ChartVisualKind.BRUTAL_STEPPED || chartKind == ChartVisualKind.ARCADE_PIXEL) {
                    drawRect(
                        color = Color.Black,
                        topLeft = Offset(left, top),
                        size = Size(barWidth, barH),
                        style = Stroke(width = 3f),
                    )
                }
            }
        }

        drawThreshold(threshold, maxVal, w, h, baseColor, chartKind)
    }
}

@Composable
private fun LineOrAreaChart(
    points: List<FfiChartPoint>,
    baseColor: Color,
    threshold: FfiThresholdLine?,
    chartKind: ChartVisualKind,
    gridColor: Color,
    filled: Boolean,
) {
    val maxVal = max(
        points.maxOfOrNull { it.y } ?: 1.0,
        threshold?.value ?: 0.0,
    ).coerceAtLeast(1.0)
    val minVal = min(0.0, points.minOfOrNull { it.y } ?: 0.0)
    val span = (maxVal - minVal).coerceAtLeast(1.0)

    Canvas(
        modifier = Modifier
            .fillMaxWidth()
            .height(156.dp),
    ) {
        val w = size.width
        val h = size.height
        drawLine(gridColor, Offset(0f, h - 1f), Offset(w, h - 1f), strokeWidth = 1.5f)
        drawLine(gridColor.copy(alpha = 0.45f), Offset(0f, h * 0.5f), Offset(w, h * 0.5f), strokeWidth = 1f)

        val coords = points.mapIndexed { idx, p ->
            val x = if (points.size == 1) w / 2f else (idx.toFloat() / (points.size - 1)) * w
            val y = h - 8f - ((p.y - minVal) / span).toFloat().coerceIn(0f, 1f) * (h - 16f)
            Offset(x, y)
        }

        val linePath = Path()
        coords.forEachIndexed { idx, pt ->
            if (idx == 0) {
                linePath.moveTo(pt.x, pt.y)
            } else if (
                chartKind == ChartVisualKind.BRUTAL_STEPPED ||
                chartKind == ChartVisualKind.ARCADE_PIXEL ||
                chartKind == ChartVisualKind.BLUEPRINT_DRAFT
            ) {
                linePath.lineTo(pt.x, coords[idx - 1].y)
                linePath.lineTo(pt.x, pt.y)
            } else {
                linePath.lineTo(pt.x, pt.y)
            }
        }

        if (filled && coords.size >= 2) {
            val fillPath = Path().apply {
                addPath(linePath)
                lineTo(coords.last().x, h)
                lineTo(coords.first().x, h)
                close()
            }
            val topAlpha = if (chartKind == ChartVisualKind.GLASS_CAPSULE) 0.30f else 0.16f
            drawPath(
                path = fillPath,
                brush = Brush.verticalGradient(
                    colors = listOf(baseColor.copy(alpha = topAlpha), Color.Transparent),
                ),
            )
        }

        drawPath(
            path = linePath,
            color = baseColor,
            style = Stroke(
                width = if (chartKind == ChartVisualKind.BRUTAL_STEPPED) 5f else 4f,
                cap = StrokeCap.Round,
                join = StrokeJoin.Round,
                pathEffect = if (chartKind == ChartVisualKind.EINK_HATCHED) {
                    PathEffect.dashPathEffect(floatArrayOf(14f, 6f), 0f)
                } else {
                    null
                },
            ),
        )

        coords.forEach { pt ->
            if (chartKind == ChartVisualKind.TELEMETRY_GLOW || chartKind == ChartVisualKind.FILM_FRAME) {
                drawCircle(color = baseColor.copy(alpha = 0.25f), radius = 12f, center = pt)
            }
            drawCircle(color = baseColor, radius = 5f, center = pt)
        }

        drawThreshold(threshold, maxVal, w, h, baseColor, chartKind)
    }
}

@Composable
private fun PieChartView(
    points: List<FfiChartPoint>,
    baseColor: Color,
    chartKind: ChartVisualKind,
    textPrimary: Color,
    textSecondary: Color,
    cardBg: Color,
) {
    val total = points.sumOf { max(0.0, it.y) }.coerceAtLeast(1.0)
    val palette = if (chartKind == ChartVisualKind.EINK_HATCHED) {
        listOf(
            baseColor,
            baseColor.copy(alpha = 0.72f),
            baseColor.copy(alpha = 0.48f),
            baseColor.copy(alpha = 0.28f),
        )
    } else {
        listOf(
            baseColor,
            Color(0xFF047857),
            Color(0xFFB45309),
            Color(0xFF4338CA),
            Color(0xFFBE123C),
            Color(0xFF0F766E),
        )
    }

    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Canvas(modifier = Modifier.size(116.dp)) {
            var start = -90f
            points.forEachIndexed { idx, p ->
                val sweep = (max(0.0, p.y) / total * 360.0).toFloat()
                drawArc(
                    color = palette[idx % palette.size],
                    startAngle = start,
                    sweepAngle = sweep,
                    useCenter = true,
                )
                start += sweep
            }
            if (chartKind != ChartVisualKind.BRUTAL_STEPPED && chartKind != ChartVisualKind.ARCADE_PIXEL) {
                drawCircle(color = cardBg, radius = size.minDimension * 0.26f)
            }
        }
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            points.take(6).forEachIndexed { idx, p ->
                val pct = (max(0.0, p.y) / total * 100.0).toInt()
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Box(
                        modifier = Modifier
                            .size(8.dp)
                            .clip(CircleShape)
                            .background(palette[idx % palette.size]),
                    )
                    Spacer(Modifier.width(6.dp))
                    Text(
                        text = p.xLabel,
                        style = MaterialTheme.typography.bodyMedium,
                        color = textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = "$pct%",
                        style = MaterialTheme.typography.labelSmall,
                        color = textSecondary,
                    )
                }
            }
        }
    }
}

@Composable
private fun HorizontalBarChartView(
    points: List<FfiChartPoint>,
    baseColor: Color,
    chartKind: ChartVisualKind,
    textPrimary: Color,
    textSecondary: Color,
    trackColor: Color,
) {
    val maxVal = (points.maxOfOrNull { it.y } ?: 1.0).coerceAtLeast(1.0)
    val radius = when (chartKind) {
        ChartVisualKind.GLASS_CAPSULE, ChartVisualKind.CLAY_CAPSULE -> 99.dp
        ChartVisualKind.ROUNDED_SMOOTH, ChartVisualKind.WASHI_SOFT, ChartVisualKind.ZEN_ORGANIC -> 4.dp
        else -> 1.dp
    }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        points.forEach { p ->
            val ratio = (p.y / maxVal).toFloat().coerceIn(0f, 1f)
            Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = p.xLabel,
                        style = MaterialTheme.typography.bodyMedium,
                        color = textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = if (p.y % 1.0 == 0.0) p.y.toLong().toString() else String.format("%.1f", p.y),
                        style = MaterialTheme.typography.labelSmall,
                        color = textSecondary,
                    )
                }
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(10.dp)
                        .clip(RoundedCornerShape(radius))
                        .background(trackColor),
                ) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth(ratio.coerceAtLeast(0.02f))
                            .height(10.dp)
                            .clip(RoundedCornerShape(radius))
                            .background(baseColor),
                    )
                }
            }
        }
    }
}

private fun DrawScope.drawHatchedBar(
    left: Float,
    top: Float,
    width: Float,
    height: Float,
    color: Color,
) {
    drawRect(
        color = color,
        topLeft = Offset(left, top),
        size = Size(width, height),
        style = Stroke(width = 2.5f),
    )
    var y = top
    while (y < top + height + width) {
        val x1 = left
        val y1 = y.coerceIn(top, top + height)
        val dx = (y1 - top).coerceAtMost(width)
        val x2 = (left + dx).coerceAtMost(left + width)
        val y2 = (y - dx).coerceIn(top, top + height)
        drawLine(color = color, start = Offset(x1, y1), end = Offset(x2, y2), strokeWidth = 1.5f)
        y += 9f
    }
}

private fun DrawScope.drawThreshold(
    threshold: FfiThresholdLine?,
    maxVal: Double,
    w: Float,
    h: Float,
    fallbackColor: Color,
    chartKind: ChartVisualKind,
) {
    if (threshold == null || maxVal <= 0.0) return
    val ratio = (threshold.value / maxVal).toFloat().coerceIn(0f, 1f)
    val y = h - ratio * (h - 8f)
    val color = when {
        chartKind == ChartVisualKind.EINK_HATCHED -> fallbackColor
        threshold.tone == FfiTone.DANGER -> Color(0xFFB91C1C)
        threshold.tone == FfiTone.WARNING -> Color(0xFFB45309)
        else -> fallbackColor.copy(alpha = 0.7f)
    }
    drawLine(
        color = color,
        start = Offset(0f, y),
        end = Offset(w, y),
        strokeWidth = 2.5f,
        pathEffect = PathEffect.dashPathEffect(floatArrayOf(12f, 8f), 0f),
    )
}
