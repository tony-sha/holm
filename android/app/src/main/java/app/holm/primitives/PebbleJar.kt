package app.holm.primitives

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.LocalHolmTheme
import app.holm.ui.rememberHolmReducedMotion
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt

const val MAX_PEBBLES: Int = 60

@Immutable
data class PebbleItemModel(
    val recordId: String,
    val label: String,
    val value: Double = 1.0,
    val tone: String? = null,
)

internal data class PebbleBody(
    val recordId: String,
    val label: String,
    val tone: String?,
    var x: Float,
    var y: Float,
    var vx: Float,
    var vy: Float,
    val radius: Float,
    var rotation: Float,
)

object PebblePhysics {
    private fun fnv1a(text: String): ULong {
        var hash = 0xcbf29ce484222325uL
        for (b in text.encodeToByteArray()) {
            hash = hash xor b.toUByte().toULong()
            hash *= 0x0100000001b3uL
        }
        return hash
    }

    internal fun initialBodies(
        items: List<PebbleItemModel>,
        widthPx: Float,
        heightPx: Float,
        insetPx: Float,
        minRadiusPx: Float,
        maxRadiusPx: Float,
        preSettle: Boolean,
    ): List<PebbleBody> {
        val clipped = items.take(MAX_PEBBLES)
        val usableW = max(widthPx - insetPx * 2f, maxRadiusPx * 2.5f)
        val bodies = clipped.mapIndexed { idx, item ->
            val h = fnv1a(item.recordId)
            val fracX = ((h and 0xFFFFuL).toFloat() / 65535f)
            val fracR = (((h shr 16) and 0xFFuL).toFloat() / 255f)
            val r = minRadiusPx + fracR * (maxRadiusPx - minRadiusPx)
            val x = (insetPx + r + fracX * max(usableW - r * 2f, 1f)).coerceIn(insetPx + r, widthPx - insetPx - r)
            val y = (insetPx + r + idx * (r * 0.42f)).coerceAtMost(heightPx - insetPx - r)
            val rot = ((((h shr 24) and 0xFFuL).toFloat() / 255f) - 0.5f) * 0.5f
            PebbleBody(
                recordId = item.recordId,
                label = item.label,
                tone = item.tone,
                x = x,
                y = y,
                vx = 0f,
                vy = 0f,
                radius = r,
                rotation = rot,
            )
        }
        if (preSettle) {
            repeat(180) {
                step(bodies, widthPx, heightPx, insetPx, gravityPx = heightPx * 3.4f, dt = 1f / 120f)
            }
        }
        return bodies
    }

    /** Returns true when all pebbles are essentially at rest (`|vx| + |vy| < sleepThreshold`). */
    internal fun step(
        bodies: List<PebbleBody>,
        widthPx: Float,
        heightPx: Float,
        insetPx: Float,
        gravityPx: Float,
        dt: Float,
        sleepThresholdPx: Float = 4f,
    ): Boolean {
        val restitution = 0.42f
        val damping = 0.88f
        val minX = insetPx
        val maxX = max(widthPx - insetPx, insetPx + 1f)
        val maxY = max(heightPx - insetPx, insetPx + 1f)

        for (b in bodies) {
            b.vy += gravityPx * dt
            b.x += b.vx * dt
            b.y += b.vy * dt
            if (!b.x.isFinite() || !b.y.isFinite() || !b.vx.isFinite() || !b.vy.isFinite()) {
                b.x = (minX + maxX) * 0.5f
                b.y = maxY - b.radius
                b.vx = 0f
                b.vy = 0f
            }
            if (b.x < minX + b.radius) {
                b.x = minX + b.radius
                b.vx = -b.vx * restitution
            } else if (b.x > maxX - b.radius) {
                b.x = maxX - b.radius
                b.vx = -b.vx * restitution
            }
            if (b.y > maxY - b.radius) {
                b.y = maxY - b.radius
                b.vy = -b.vy * restitution
                b.vx *= damping
            }
            if (b.y < minX + b.radius) {
                b.y = minX + b.radius
                b.vy = abs(b.vy) * restitution
            }
        }

        // Two positional relaxation passes to eliminate overlaps cleanly.
        repeat(2) {
            for (i in bodies.indices) {
                val a = bodies[i]
                for (j in i + 1 until bodies.size) {
                    val b = bodies[j]
                    val dx = b.x - a.x
                    val dy = b.y - a.y
                    val minDist = a.radius + b.radius
                    val distSq = dx * dx + dy * dy
                    if (distSq < minDist * minDist) {
                        val dist = sqrt(distSq).coerceAtLeast(0.001f)
                        val nx = dx / dist
                        val ny = dy / dist
                        val overlap = (minDist - dist) * 0.5f
                        a.x -= nx * overlap
                        a.y -= ny * overlap
                        b.x += nx * overlap
                        b.y += ny * overlap
                        val rvx = b.vx - a.vx
                        val rvy = b.vy - a.vy
                        val velAlongNormal = rvx * nx + rvy * ny
                        if (velAlongNormal < 0f) {
                            val impulse = -(1f + restitution) * velAlongNormal * 0.5f
                            a.vx -= impulse * nx
                            a.vy -= impulse * ny
                            b.vx += impulse * nx
                            b.vy += impulse * ny
                        }
                        a.x = a.x.coerceIn(minX + a.radius, maxX - a.radius)
                        b.x = b.x.coerceIn(minX + b.radius, maxX - b.radius)
                        a.y = a.y.coerceIn(minX + a.radius, maxY - a.radius)
                        b.y = b.y.coerceIn(minX + b.radius, maxY - b.radius)
                    }
                }
            }
        }

        return bodies.all { abs(it.vx) + abs(it.vy) < sleepThresholdPx }
    }
}

@Composable
fun HolmPebbleJar(
    items: List<PebbleItemModel>,
    modifier: Modifier = Modifier,
    title: String? = null,
    jarShape: String = "mason",
    overflowCount: Int = 0,
    shakeEnabled: Boolean = true,
    isEnglish: Boolean = false,
    onPebbleTap: ((PebbleItemModel) -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val context = LocalContext.current
    val density = LocalDensity.current
    val cardShape = RoundedCornerShape(theme.cornerRadius)

    val computedOverflow = max(overflowCount, (items.size - MAX_PEBBLES).coerceAtLeast(0))
    val visibleItems = remember(items) { items.take(MAX_PEBBLES) }
    var selectedItem by remember { mutableStateOf<PebbleItemModel?>(null) }
    var shakeSignal by remember { mutableIntStateOf(0) }
    var frameTick by remember { mutableIntStateOf(0) }

    // Pair SensorManager registration/unregistration cleanly in DisposableEffect.
    DisposableEffect(context, shakeEnabled, reduceMotion) {
        if (!shakeEnabled || reduceMotion) {
            onDispose {}
        } else {
            val sensorManager = context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
            val accelerometer = sensorManager?.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
            var lastTriggerMs = 0L
            val listener = object : SensorEventListener {
                override fun onSensorChanged(event: SensorEvent?) {
                    val values = event?.values ?: return
                    if (values.size < 3) return
                    val mag = sqrt(values[0] * values[0] + values[1] * values[1] + values[2] * values[2])
                    val now = System.currentTimeMillis()
                    if (mag > 15.5f && now - lastTriggerMs > 600L) {
                        lastTriggerMs = now
                        shakeSignal += 1
                    }
                }

                override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) = Unit
            }
            if (sensorManager != null && accelerometer != null) {
                sensorManager.registerListener(listener, accelerometer, SensorManager.SENSOR_DELAY_GAME)
            }
            onDispose {
                sensorManager?.unregisterListener(listener)
            }
        }
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(cardShape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, cardShape)
            .padding(theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = title?.takeIf { it.isNotBlank() } ?: if (isEnglish) "Pebble Jar" else "弹珠罐",
                style = MaterialTheme.typography.titleMedium,
                color = theme.textPrimary,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (computedOverflow > 0) {
                    val badgeShape = RoundedCornerShape(999.dp)
                    Box(
                        modifier = Modifier
                            .clip(badgeShape)
                            .background(theme.accent.copy(alpha = 0.14f))
                            .border(0.8.dp, theme.accent.copy(alpha = 0.4f), badgeShape)
                            .padding(horizontal = 8.dp, vertical = 2.dp),
                    ) {
                        Text(
                            text = "+$computedOverflow",
                            style = MaterialTheme.typography.labelSmall,
                            color = theme.accent,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
                if (shakeEnabled && !reduceMotion) {
                    Text(
                        text = if (isEnglish) "Shake" else "轻晃",
                        style = MaterialTheme.typography.labelSmall,
                        color = theme.accent,
                        modifier = Modifier
                            .clip(RoundedCornerShape(999.dp))
                            .clickable { shakeSignal += 1 }
                            .padding(horizontal = 6.dp, vertical = 2.dp),
                    )
                }
            }
        }

        BoxWithConstraints(
            modifier = Modifier
                .fillMaxWidth()
                .height(220.dp),
        ) {
            val widthPx = with(density) { maxWidth.toPx() }
            val heightPx = with(density) { maxHeight.toPx() }
            val insetPx = with(density) { 14.dp.toPx() }
            val minRPx = with(density) { 10.dp.toPx() }
            val maxRPx = with(density) { 15.dp.toPx() }
            val gravityPx = with(density) { 1280.dp.toPx() }
            val sleepThresholdPx = with(density) { 4.dp.toPx() }

            val bodies = remember(visibleItems, widthPx, heightPx, reduceMotion) {
                PebblePhysics.initialBodies(
                    items = visibleItems,
                    widthPx = widthPx,
                    heightPx = heightPx,
                    insetPx = insetPx,
                    minRadiusPx = minRPx,
                    maxRadiusPx = maxRPx,
                    preSettle = reduceMotion,
                )
            }

            // Apply shake impulse whenever triggered.
            LaunchedEffect(shakeSignal) {
                if (shakeSignal > 0 && !reduceMotion) {
                    val kick = with(density) { 380.dp.toPx() }
                    bodies.forEachIndexed { idx, b ->
                        val dir = if (idx % 2 == 0) 1f else -1f
                        b.vx += dir * kick * 0.45f
                        b.vy -= kick * (0.7f + (idx % 3) * 0.15f)
                    }
                    frameTick += 1
                }
            }

            // Active physics loop sleeps automatically after 0.4s of rest (0% idle CPU).
            LaunchedEffect(bodies, shakeSignal, reduceMotion) {
                if (reduceMotion || bodies.isEmpty()) return@LaunchedEffect
                var lastNanos = 0L
                var restAccumSec = 0f
                while (restAccumSec < 0.4f) {
                    withFrameNanos { nanos ->
                        if (lastNanos == 0L) {
                            lastNanos = nanos
                            return@withFrameNanos
                        }
                        val elapsed = ((nanos - lastNanos) / 1_000_000_000f).coerceIn(0f, 0.05f)
                        lastNanos = nanos
                        val subDt = 1f / 120f
                        val steps = ((elapsed / subDt).toInt()).coerceIn(1, 3)
                        var allResting = true
                        repeat(steps) {
                            allResting = PebblePhysics.step(
                                bodies = bodies,
                                widthPx = widthPx,
                                heightPx = heightPx,
                                insetPx = insetPx,
                                gravityPx = gravityPx,
                                dt = subDt,
                                sleepThresholdPx = sleepThresholdPx,
                            )
                        }
                        restAccumSec = if (allResting) restAccumSec + elapsed else 0f
                        frameTick += 1
                    }
                }
            }

            val jarCorner = when (jarShape.lowercase()) {
                "pill" -> with(density) { 88.dp.toPx() }
                "flask" -> with(density) { 42.dp.toPx() }
                else -> with(density) { 20.dp.toPx() }
            }

            Canvas(
                modifier = Modifier
                    .fillMaxSize()
                    .pointerInput(bodies) {
                        detectTapGestures { tap ->
                            val hit = bodies.minByOrNull { hypot(it.x - tap.x, it.y - tap.y) }
                            if (hit != null && hypot(hit.x - tap.x, hit.y - tap.y) <= hit.radius * 1.4f) {
                                val model = visibleItems.firstOrNull { it.recordId == hit.recordId }
                                if (model != null) {
                                    selectedItem = model
                                    onPebbleTap?.invoke(model)
                                }
                            }
                        }
                    },
            ) {
                // Read frameTick so Compose invalidates only while physics is awake.
                val unusedTick = frameTick
                if (unusedTick < 0) return@Canvas

                val glassBrush = Brush.verticalGradient(
                    colors = listOf(
                        theme.accent.copy(alpha = 0.04f),
                        theme.accent.copy(alpha = 0.09f),
                    ),
                )
                drawRoundRect(
                    brush = glassBrush,
                    topLeft = Offset(insetPx * 0.5f, insetPx * 0.5f),
                    size = Size(size.width - insetPx, size.height - insetPx),
                    cornerRadius = CornerRadius(jarCorner, jarCorner),
                )
                drawRoundRect(
                    color = theme.border.copy(alpha = 0.75f),
                    topLeft = Offset(insetPx * 0.5f, insetPx * 0.5f),
                    size = Size(size.width - insetPx, size.height - insetPx),
                    cornerRadius = CornerRadius(jarCorner, jarCorner),
                    style = Stroke(width = 1.6.dp.toPx()),
                )

                // Soft glass specular streak
                drawLine(
                    color = Color.White.copy(alpha = if (theme.isDark) 0.14f else 0.55f),
                    start = Offset(insetPx * 1.25f, insetPx * 2f),
                    end = Offset(insetPx * 1.25f, size.height - insetPx * 2f),
                    strokeWidth = 3.dp.toPx(),
                )

                bodies.forEach { b ->
                    val color = theme.toneColor(b.tone ?: "accent")
                    val highlight = Color.White.copy(alpha = 0.42f)
                    drawCircle(
                        color = color.copy(alpha = 0.88f),
                        radius = b.radius,
                        center = Offset(b.x, b.y),
                    )
                    drawCircle(
                        color = highlight,
                        radius = b.radius * 0.30f,
                        center = Offset(b.x - b.radius * 0.28f, b.y - b.radius * 0.28f),
                    )
                    drawCircle(
                        color = theme.bgCard.copy(alpha = 0.35f),
                        radius = b.radius,
                        center = Offset(b.x, b.y),
                        style = Stroke(width = 1.dp.toPx()),
                    )
                }

                // Jar rim highlight for mason/flask silhouettes
                if (jarShape.lowercase() != "pill") {
                    val rimW = min(size.width * 0.56f, with(density) { 180.dp.toPx() })
                    val rimLeft = (size.width - rimW) * 0.5f
                    drawRoundRect(
                        color = theme.border.copy(alpha = 0.85f),
                        topLeft = Offset(rimLeft, with(density) { 2.dp.toPx() }),
                        size = Size(rimW, with(density) { 8.dp.toPx() }),
                        cornerRadius = CornerRadius(with(density) { 4.dp.toPx() }, with(density) { 4.dp.toPx() }),
                    )
                }
            }

            if (visibleItems.isEmpty()) {
                Text(
                    text = if (isEnglish) "Add a note to drop your first pebble" else "记下一笔，落下第一颗彩珠",
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                    modifier = Modifier.align(Alignment.Center),
                )
            }
        }

        selectedItem?.let { sel ->
            Text(
                text = sel.label,
                style = MaterialTheme.typography.labelSmall,
                color = theme.textSecondary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
