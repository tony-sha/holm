package app.holm.primitives

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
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
import app.holm.theme.ThemeChartGeometry
import app.holm.ui.HolmSensoryCue
import app.holm.ui.rememberHolmSensoryEngine
import java.util.Locale
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt

enum class VisualPlotMark(val wireName: String) {
    BAR("bar"),
    LINE("line"),
    AREA("area"),
    POINT("point"),
    ARC("arc"),
    LOLLIPOP("lollipop"),
    BAND("band"),
    ;

    companion object {
        fun fromWire(value: String?): VisualPlotMark =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: BAR
    }
}

@Immutable
data class VisualPlotPoint(
    val label: String,
    val value: Double,
    val bandLow: Double? = null,
    val bandHigh: Double? = null,
)

@Immutable
data class PlotReferenceLineModel(
    val value: Double,
    val label: String? = null,
    val tone: String? = null,
    val dashed: Boolean = true,
)

@Immutable
data class PlotAnnotationModel(
    val index: Int,
    val label: String,
    val tone: String? = null,
)

object VisualPlotMath {
    fun computePeakAnnotation(points: List<VisualPlotPoint>, label: String = "峰值"): PlotAnnotationModel? {
        if (points.isEmpty()) return null
        val finite = points.withIndex().filter { it.value.value.isFinite() }
        val peak = finite.maxByOrNull { it.value.value } ?: return null
        return PlotAnnotationModel(index = peak.index, label = label, tone = "accent")
    }

    fun computeTroughAnnotation(points: List<VisualPlotPoint>, label: String = "谷值"): PlotAnnotationModel? {
        if (points.isEmpty()) return null
        val finite = points.withIndex().filter { it.value.value.isFinite() }
        val trough = finite.minByOrNull { it.value.value } ?: return null
        return PlotAnnotationModel(index = trough.index, label = label, tone = "neutral")
    }

    /** Guarded for `< 4` samples (zero NaN / zero divide-by-zero). */
    fun computeAnomalies(
        points: List<VisualPlotPoint>,
        zThreshold: Double = 2.0,
        label: String = "异常",
    ): List<PlotAnnotationModel> {
        val finite = points.withIndex().filter { it.value.value.isFinite() }
        if (finite.size < 4) return emptyList()
        val mean = finite.sumOf { it.value.value } / finite.size
        val variance = finite.sumOf { (it.value.value - mean) * (it.value.value - mean) } / finite.size
        val stdDev = sqrt(variance)
        if (!stdDev.isFinite() || stdDev <= 1e-9) return emptyList()
        val thresh = zThreshold.coerceAtLeast(0.5)
        return finite.filter { abs((it.value.value - mean) / stdDev) >= thresh }
            .map { PlotAnnotationModel(index = it.index, label = label, tone = "danger") }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun HolmVisualPlot(
    mark: VisualPlotMark,
    points: List<VisualPlotPoint>,
    modifier: Modifier = Modifier,
    title: String? = null,
    yLabel: String? = null,
    tone: String? = null,
    referenceLines: List<PlotReferenceLineModel> = emptyList(),
    annotations: List<PlotAnnotationModel> = emptyList(),
    crossFilterKey: String? = null,
    onSelectPoint: ((VisualPlotPoint, Int) -> Unit)? = null,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val baseColor = theme.toneColor(tone ?: "accent")
    val shape = RoundedCornerShape(theme.cornerRadius)
    val crossFilter = LocalHolmCrossFilter.current
    val activeVal = crossFilterKey?.let { crossFilter?.valueFor(it) }
    val density = LocalDensity.current
    val view = LocalView.current
    val sensory = rememberHolmSensoryEngine()
    val isChinese = remember { Locale.getDefault().language.startsWith("zh") }
    var scrubbedIndex by remember(points) { mutableStateOf<Int?>(null) }

    val resolvedAnnotations = remember(points, annotations) {
        if (annotations.isNotEmpty()) {
            annotations
        } else {
            listOfNotNull(VisualPlotMath.computePeakAnnotation(points)) +
                VisualPlotMath.computeAnomalies(points)
        }
    }

    val allVals = remember(points, referenceLines) {
        buildList {
            points.forEach { pt ->
                if (pt.value.isFinite()) add(pt.value)
                pt.bandLow?.takeIf { it.isFinite() }?.let(::add)
                pt.bandHigh?.takeIf { it.isFinite() }?.let(::add)
            }
            referenceLines.forEach { if (it.value.isFinite()) add(it.value) }
        }
    }
    val minVal = if (mark == VisualPlotMark.BAR || mark == VisualPlotMark.LOLLIPOP) {
        min(0.0, allVals.minOrNull() ?: 0.0)
    } else {
        allVals.minOrNull() ?: 0.0
    }
    val maxVal = allVals.maxOrNull() ?: 1.0
    val valSpan = max(maxVal - minVal, 1e-6)

    val padHPx = with(density) { 10.dp.toPx() }
    val padVPx = with(density) { 16.dp.toPx() }
    val plotSummary = remember(title, mark, points, referenceLines, resolvedAnnotations, activeVal) {
        buildString {
            append(title?.takeIf { it.isNotBlank() } ?: "Chart")
            append(", ")
            append(mark.wireName)
            append(", ")
            append("${points.size} points")
            if (mark == VisualPlotMark.BAND) {
                val lo = points.mapNotNull { it.bandLow }.minOrNull()
                val hi = points.mapNotNull { it.bandHigh }.maxOrNull()
                if (lo != null && hi != null) {
                    append(", band ${formatPlotVal(lo)} to ${formatPlotVal(hi)}")
                }
            }
            if (referenceLines.isNotEmpty()) {
                append(", ")
                append(referenceLines.joinToString("; ") { ref ->
                    ref.label?.takeIf { it.isNotBlank() } ?: "target ${formatPlotVal(ref.value)}"
                })
            }
            if (resolvedAnnotations.isNotEmpty()) {
                val anns = resolvedAnnotations.take(3).mapNotNull { ann ->
                    points.getOrNull(ann.index)?.let { "${ann.label} ${it.label} ${formatPlotVal(it.value)}" }
                }
                if (anns.isNotEmpty()) {
                    append(", ")
                    append(anns.joinToString("; "))
                }
            }
        }
    }
    val plotStateText = remember(activeVal, points) {
        when {
            points.isEmpty() -> "No data"
            !activeVal.isNullOrBlank() -> "Filtered: $activeVal"
            else -> "Showing all points"
        }
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .semantics {
                contentDescription = plotSummary
                stateDescription = plotStateText
            }
            .padding(theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (!title.isNullOrBlank() || !yLabel.isNullOrBlank()) {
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
                        text = title.orEmpty(),
                        style = MaterialTheme.typography.titleMedium,
                        color = theme.textPrimary,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier
                            .weight(1f)
                            .semantics { heading() },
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
        }

        if (points.isEmpty()) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(140.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = "—",
                    style = MaterialTheme.typography.bodyMedium,
                    color = theme.textSecondary,
                )
            }
        } else {
            fun nearestPointIndex(xPx: Float, totalWidthPx: Float): Int {
                val plotW = (totalWidthPx - padHPx * 2f).coerceAtLeast(1f)
                val rel = ((xPx - padHPx) / plotW).coerceIn(0f, 1f)
                return if (points.size <= 1) {
                    0
                } else {
                    kotlin.math.round(rel * (points.size - 1)).toInt().coerceIn(0, points.lastIndex)
                }
            }

            // Interactive time-cursor readout pill when scrubbing or inspecting a data point
            scrubbedIndex?.let { idx ->
                points.getOrNull(idx)?.let { pt ->
                    val safeRef = referenceLines.firstOrNull { it.tone == "positive" || it.label?.contains("50") == true }
                    val refHint = safeRef?.let { ref ->
                        if (pt.value <= ref.value) {
                            if (isChinese) " · ✓ 低于 ${ref.label ?: formatPlotVal(ref.value)}" else " · ✓ below ${ref.label ?: formatPlotVal(ref.value)}"
                        } else {
                            if (isChinese) " · 高于 ${ref.label ?: formatPlotVal(ref.value)}" else " · above ${ref.label ?: formatPlotVal(ref.value)}"
                        }
                    }.orEmpty()
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(8.dp))
                            .background(theme.bgSurface)
                            .border(0.8.dp, baseColor.copy(alpha = 0.45f), RoundedCornerShape(8.dp))
                            .padding(horizontal = 10.dp, vertical = 6.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = "${pt.label}  ${formatPlotVal(pt.value)}${yLabel?.let { " $it" }.orEmpty()}$refHint",
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.SemiBold,
                            color = theme.textPrimary,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }

            val gestureModifier = if (mark != VisualPlotMark.ARC) {
                Modifier
                    .pointerInput(points, mark, crossFilterKey) {
                        detectTapGestures { offset ->
                            val idx = nearestPointIndex(offset.x, size.width.toFloat())
                            scrubbedIndex = if (scrubbedIndex == idx) null else idx
                            sensory.play(HolmSensoryCue.TICK, view)
                            val pt = points[idx]
                            if (!crossFilterKey.isNullOrBlank()) {
                                crossFilter?.toggle(crossFilterKey, pt.label)
                            }
                            onSelectPoint?.invoke(pt, idx)
                        }
                    }
                    .pointerInput(points, mark) {
                        detectHorizontalDragGestures(
                            onDragStart = { offset ->
                                val idx = nearestPointIndex(offset.x, size.width.toFloat())
                                if (scrubbedIndex != idx) {
                                    scrubbedIndex = idx
                                    sensory.play(HolmSensoryCue.TICK, view)
                                }
                            },
                            onHorizontalDrag = { change, _ ->
                                change.consume()
                                val idx = nearestPointIndex(change.position.x, size.width.toFloat())
                                if (scrubbedIndex != idx) {
                                    scrubbedIndex = idx
                                    sensory.play(HolmSensoryCue.TICK, view)
                                }
                            },
                        )
                    }
            } else {
                Modifier
            }

            Canvas(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(180.dp)
                    .semantics {
                        contentDescription = plotSummary
                        stateDescription = plotStateText
                        if (onSelectPoint != null || !crossFilterKey.isNullOrBlank()) {
                            role = Role.Button
                        }
                    }
                    .then(gestureModifier),
            ) {
                val plotW = (size.width - padHPx * 2f).coerceAtLeast(1f)
                val plotH = (size.height - padVPx * 2f).coerceAtLeast(1f)
                val strokeW = 2.dp.toPx()
                val thinStroke = 1.dp.toPx()
                val radiusPx = 4.dp.toPx()
                val stepped = theme.chartGeometry == ThemeChartGeometry.STEPPED

                fun xAt(i: Int): Float = if (points.size == 1) {
                    padHPx + plotW * 0.5f
                } else {
                    padHPx + plotW * (i.toFloat() / (points.size - 1))
                }

                fun yAt(v: Double): Float {
                    val safe = if (v.isFinite()) v else minVal
                    val frac = ((safe - minVal) / valSpan).toFloat().coerceIn(0f, 1f)
                    return padVPx + plotH * (1f - frac)
                }

                if (mark == VisualPlotMark.ARC) {
                    val total = points.sumOf { if (it.value.isFinite() && it.value > 0.0) it.value else 0.0 }.coerceAtLeast(1e-6)
                    val diameter = min(plotW, plotH) * 0.88f
                    val topLeft = Offset((size.width - diameter) * 0.5f, (size.height - diameter) * 0.5f)
                    val arcStroke = 22.dp.toPx()
                    var start = -90f
                    val palette = listOf(baseColor, theme.positive, theme.warning, theme.danger, theme.textSecondary)
                    points.forEachIndexed { idx, pt ->
                        val v = if (pt.value.isFinite() && pt.value > 0.0) pt.value else 0.0
                        val sweep = (v / total * 360.0).toFloat()
                        val selected = activeVal == null || activeVal == pt.label
                        drawArc(
                            color = palette[idx % palette.size].copy(alpha = if (selected) 1f else 0.35f),
                            startAngle = start,
                            sweepAngle = sweep.coerceAtLeast(1f),
                            useCenter = false,
                            topLeft = topLeft,
                            size = Size(diameter, diameter),
                            style = Stroke(width = arcStroke, cap = StrokeCap.Butt),
                        )
                        start += sweep
                    }
                    return@Canvas
                }

                // Subtle gridlines
                for (step in 0..2) {
                    val gy = padVPx + plotH * (step / 2f)
                    drawLine(
                        color = theme.border.copy(alpha = 0.38f),
                        start = Offset(padHPx, gy),
                        end = Offset(padHPx + plotW, gy),
                        strokeWidth = thinStroke * 0.7f,
                    )
                }

                // Band safe-range envelope (drawn behind primary series)
                if (mark == VisualPlotMark.BAND && points.any { it.bandLow != null && it.bandHigh != null }) {
                    val bandPath = Path()
                    points.forEachIndexed { i, pt ->
                        val hi = pt.bandHigh ?: pt.value
                        val x = xAt(i)
                        val y = yAt(hi)
                        if (i == 0) bandPath.moveTo(x, y) else bandPath.lineTo(x, y)
                    }
                    for (i in points.indices.reversed()) {
                        val pt = points[i]
                        val lo = pt.bandLow ?: pt.value
                        bandPath.lineTo(xAt(i), yAt(lo))
                    }
                    bandPath.close()
                    drawPath(bandPath, color = baseColor.copy(alpha = 0.18f))
                }

                when (mark) {
                    VisualPlotMark.ARC -> Unit
                    VisualPlotMark.BAR -> {
                        val slotW = plotW / points.size.coerceAtLeast(1)
                        val barW = (slotW * 0.64f).coerceAtLeast(4.dp.toPx())
                        val baselineY = yAt(min(0.0, maxVal))
                        val cr = when (theme.chartGeometry) {
                            ThemeChartGeometry.CAPSULE -> barW * 0.5f
                            ThemeChartGeometry.STEPPED, ThemeChartGeometry.CRISP -> 1.dp.toPx()
                            else -> 4.dp.toPx()
                        }
                        points.forEachIndexed { i, pt ->
                            val x = padHPx + i * slotW + (slotW - barW) * 0.5f
                            val y = yAt(pt.value)
                            val top = min(y, baselineY)
                            val bh = abs(baselineY - y).coerceAtLeast(2.dp.toPx())
                            val selected = activeVal == null || activeVal == pt.label
                            drawRoundRect(
                                color = baseColor.copy(alpha = if (selected) 0.92f else 0.30f),
                                topLeft = Offset(x, top),
                                size = Size(barW, bh),
                                cornerRadius = CornerRadius(cr, cr),
                            )
                        }
                    }
                    VisualPlotMark.LOLLIPOP -> {
                        val slotW = plotW / points.size.coerceAtLeast(1)
                        val baselineY = yAt(min(0.0, maxVal))
                        points.forEachIndexed { i, pt ->
                            val cx = padHPx + i * slotW + slotW * 0.5f
                            val y = yAt(pt.value)
                            val selected = activeVal == null || activeVal == pt.label
                            val c = baseColor.copy(alpha = if (selected) 1f else 0.32f)
                            drawLine(c.copy(alpha = 0.55f), Offset(cx, baselineY), Offset(cx, y), strokeW)
                            drawCircle(c, radius = radiusPx * 1.35f, center = Offset(cx, y))
                            drawCircle(theme.bgCard, radius = radiusPx * 0.55f, center = Offset(cx, y))
                        }
                    }
                    VisualPlotMark.POINT -> {
                        points.forEachIndexed { i, pt ->
                            val selected = activeVal == null || activeVal == pt.label
                            drawCircle(
                                color = baseColor.copy(alpha = if (selected) 1f else 0.32f),
                                radius = radiusPx * 1.25f,
                                center = Offset(xAt(i), yAt(pt.value)),
                            )
                        }
                    }
                    VisualPlotMark.LINE, VisualPlotMark.AREA, VisualPlotMark.BAND -> {
                        val linePath = Path()
                        points.forEachIndexed { i, pt ->
                            val x = xAt(i)
                            val y = yAt(pt.value)
                            if (i == 0) {
                                linePath.moveTo(x, y)
                            } else if (stepped) {
                                val prevY = yAt(points[i - 1].value)
                                linePath.lineTo(x, prevY)
                                linePath.lineTo(x, y)
                            } else {
                                linePath.lineTo(x, y)
                            }
                        }
                        if (mark == VisualPlotMark.AREA && points.size > 1) {
                            val area = Path().apply {
                                addPath(linePath)
                                lineTo(xAt(points.lastIndex), padVPx + plotH)
                                lineTo(xAt(0), padVPx + plotH)
                                close()
                            }
                            drawPath(
                                path = area,
                                brush = Brush.verticalGradient(
                                    colors = listOf(baseColor.copy(alpha = 0.30f), baseColor.copy(alpha = 0.02f)),
                                    startY = padVPx,
                                    endY = padVPx + plotH,
                                ),
                            )
                        }
                        drawPath(
                            path = linePath,
                            color = baseColor,
                            style = Stroke(width = strokeW, cap = StrokeCap.Round, join = StrokeJoin.Round),
                        )
                    }
                }

                // Reference lines
                referenceLines.forEach { ref ->
                    if (!ref.value.isFinite()) return@forEach
                    val ry = yAt(ref.value)
                    val refColor = theme.toneColor(ref.tone ?: "danger")
                    val dash = if (ref.dashed) {
                        PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 4.dp.toPx()))
                    } else {
                        null
                    }
                    drawLine(
                        color = refColor.copy(alpha = 0.85f),
                        start = Offset(padHPx, ry),
                        end = Offset(padHPx + plotW, ry),
                        strokeWidth = 1.4.dp.toPx(),
                        pathEffect = dash,
                    )
                }

                // Annotation markers (Peak / Trough / Anomaly / PointIndex)
                resolvedAnnotations.forEach { ann ->
                    val pt = points.getOrNull(ann.index) ?: return@forEach
                    val ax = if (mark == VisualPlotMark.BAR || mark == VisualPlotMark.LOLLIPOP) {
                        val slotW = plotW / points.size.coerceAtLeast(1)
                        padHPx + ann.index * slotW + slotW * 0.5f
                    } else {
                        xAt(ann.index)
                    }
                    val ay = yAt(pt.value)
                    val annColor = theme.toneColor(ann.tone ?: "accent")
                    drawCircle(annColor, radius = 5.dp.toPx(), center = Offset(ax, ay))
                    drawCircle(theme.bgCard, radius = 2.2.dp.toPx(), center = Offset(ax, ay))
                }

                // Active time-cursor crosshair & beacon
                scrubbedIndex?.let { idx ->
                    val pt = points.getOrNull(idx) ?: return@let
                    val cx = if (mark == VisualPlotMark.BAR || mark == VisualPlotMark.LOLLIPOP) {
                        val slotW = plotW / points.size.coerceAtLeast(1)
                        padHPx + idx * slotW + slotW * 0.5f
                    } else {
                        xAt(idx)
                    }
                    val cy = yAt(pt.value)
                    val crossDash = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx()))
                    drawLine(
                        color = baseColor.copy(alpha = 0.65f),
                        start = Offset(cx, padVPx),
                        end = Offset(cx, padVPx + plotH),
                        strokeWidth = 1.2.dp.toPx(),
                        pathEffect = crossDash,
                    )
                    drawLine(
                        color = baseColor.copy(alpha = 0.35f),
                        start = Offset(padHPx, cy),
                        end = Offset(padHPx + plotW, cy),
                        strokeWidth = 1.dp.toPx(),
                        pathEffect = crossDash,
                    )
                    drawCircle(baseColor, radius = 6.dp.toPx(), center = Offset(cx, cy))
                    drawCircle(theme.bgCard, radius = 2.6.dp.toPx(), center = Offset(cx, cy))
                }
            }

            // Accessible >= 48dp axis point selector row (Design v2 §4.2 (7) & P1/P2 touch-target gate)
            if (mark != VisualPlotMark.ARC && points.size in 2..16) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .then(if (points.size > 7) Modifier.horizontalScroll(rememberScrollState()) else Modifier),
                    horizontalArrangement = if (points.size <= 7) Arrangement.SpaceBetween else Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    points.forEachIndexed { idx, pt ->
                        val isPicked = scrubbedIndex == idx || activeVal == pt.label
                        val pillShape = RoundedCornerShape(999.dp)
                        Box(
                            modifier = Modifier
                                .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                .clip(pillShape)
                                .clickable {
                                    scrubbedIndex = if (scrubbedIndex == idx) null else idx
                                    sensory.play(HolmSensoryCue.TICK, view)
                                    if (!crossFilterKey.isNullOrBlank()) {
                                        crossFilter?.toggle(crossFilterKey, pt.label)
                                    }
                                    onSelectPoint?.invoke(pt, idx)
                                }
                                .semantics {
                                    role = Role.Button
                                    selected = isPicked
                                    contentDescription = "${pt.label} ${formatPlotVal(pt.value)}"
                                    stateDescription = if (isPicked) {
                                        if (isChinese) "已选中" else "Selected"
                                    } else {
                                        if (isChinese) "点按查看数值" else "Tap to inspect"
                                    }
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                text = pt.label,
                                style = MaterialTheme.typography.labelSmall,
                                fontWeight = if (isPicked) FontWeight.SemiBold else FontWeight.Normal,
                                color = if (isPicked) baseColor else theme.textSecondary,
                                modifier = Modifier
                                    .clip(pillShape)
                                    .background(if (isPicked) baseColor.copy(alpha = 0.14f) else theme.bgSurface)
                                    .border(0.8.dp, if (isPicked) baseColor.copy(alpha = 0.5f) else theme.border, pillShape)
                                    .padding(horizontal = 8.dp, vertical = 4.dp),
                            )
                        }
                    }
                }
            }

            if (resolvedAnnotations.isNotEmpty() || referenceLines.isNotEmpty()) {
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    resolvedAnnotations.take(4).forEach { ann ->
                        val pt = points.getOrNull(ann.index) ?: return@forEach
                        val annColor = theme.toneColor(ann.tone ?: "accent")
                        Text(
                            text = "${ann.label}: ${pt.label} (${formatPlotVal(pt.value)})",
                            style = MaterialTheme.typography.labelSmall,
                            color = annColor,
                            fontWeight = FontWeight.Medium,
                        )
                    }
                    referenceLines.take(3).forEach { ref ->
                        val label = ref.label?.takeIf { it.isNotBlank() } ?: formatPlotVal(ref.value)
                        Text(
                            text = "— $label",
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.toneColor(ref.tone ?: "danger"),
                        )
                    }
                }
            }
        }
    }
}

private fun formatPlotVal(value: Double): String =
    if (value % 1.0 == 0.0) value.toLong().toString() else String.format(java.util.Locale.US, "%.1f", value)
