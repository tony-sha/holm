package app.holm.primitives

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.LocalHolmTheme
import app.holm.ui.rememberHolmReducedMotion
import java.util.Calendar

@Immutable
data class DioramaSceneState(
    val dayPhase: String = "day", // dawn | day | dusk | night
    val weather: String = "sunny", // sunny | cloudy | rainy | breezy
    val flourishLevel: Int = 2, // 0..4
    val beaconLit: Boolean = false,
) {
    companion object {
        fun fromLocalClock(): DioramaSceneState {
            val hour = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
            val phase = when (hour) {
                in 5..7 -> "dawn"
                in 8..16 -> "day"
                in 17..19 -> "dusk"
                else -> "night"
            }
            return DioramaSceneState(dayPhase = phase, beaconLit = phase == "night" || phase == "dusk")
        }
    }
}

@Composable
fun HolmLivingDiorama(
    state: DioramaSceneState,
    modifier: Modifier = Modifier,
    title: String? = null,
    caption: String? = null,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val drift = if (reduceMotion || state.weather == "sunny") {
        0f
    } else {
        val inf = rememberInfiniteTransition(label = "diorama_drift")
        val anim by inf.animateFloat(
            initialValue = 0f,
            targetValue = 1f,
            animationSpec = infiniteRepeatable(tween(4000, easing = LinearEasing), RepeatMode.Restart),
            label = "drift_t",
        )
        anim
    }

    val skyColors = when (state.dayPhase.lowercase()) {
        "dawn" -> listOf(Color(0xFF4A5A8C), Color(0xFFF3B28C))
        "dusk" -> listOf(Color(0xFF2D2B55), Color(0xFFE07A5F))
        "night" -> listOf(Color(0xFF0F172A), Color(0xFF1E293B))
        else -> listOf(Color(0xFF7DD3FC), Color(0xFFE0F2FE))
    }
    val hillColor = when (state.dayPhase.lowercase()) {
        "night" -> Color(0xFF1E3A2F)
        "dusk" -> Color(0xFF3E5641)
        else -> Color(0xFF4D7C55)
    }
    val flourish = state.flourishLevel.coerceIn(0, 4)
    val sceneDesc = buildString {
        append(title?.takeIf { it.isNotBlank() } ?: "Living Diorama")
        if (!caption.isNullOrBlank()) {
            append(", ")
            append(caption)
        }
    }
    val sceneState = buildString {
        append("${state.dayPhase}, ${state.weather}, flourish $flourish/4")
        if (state.beaconLit || state.dayPhase.lowercase() == "night") {
            append(", beacon lit")
        }
        if (reduceMotion) {
            append(", static")
        }
    }
    val shape = RoundedCornerShape(theme.cornerRadius)

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .semantics {
                contentDescription = sceneDesc
                stateDescription = sceneState
            }
            .padding(theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (!title.isNullOrBlank() || onFocusHeader != null) {
            HolmHeaderAiFocusWrapper(
                onFocusHeader = onFocusHeader,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    text = title?.takeIf { it.isNotBlank() } ?: "Living Diorama",
                    style = MaterialTheme.typography.titleMedium,
                    color = theme.textPrimary,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }

        Canvas(
            modifier = Modifier
                .fillMaxWidth()
                .height(150.dp)
                .clip(RoundedCornerShape(12.dp))
                .semantics {
                    contentDescription = sceneDesc
                    stateDescription = sceneState
                },
        ) {
            val w = size.width
            val h = size.height

            // Sky gradient
            drawRect(brush = Brush.verticalGradient(skyColors), size = size)

            // Celestial bodies
            if (state.dayPhase.lowercase() == "night") {
                val moonX = w * 0.80f
                val moonY = h * 0.24f
                drawCircle(Color(0xFFFEF3C7), radius = 14.dp.toPx(), center = Offset(moonX, moonY))
                drawCircle(skyColors.first(), radius = 11.dp.toPx(), center = Offset(moonX + 6.dp.toPx(), moonY - 3.dp.toPx()))
                val starCoords = listOf(0.14f to 0.18f, 0.28f to 0.12f, 0.48f to 0.22f, 0.62f to 0.14f, 0.90f to 0.34f)
                starCoords.forEach { (sx, sy) ->
                    drawCircle(Color.White.copy(alpha = 0.8f), radius = 1.6.dp.toPx(), center = Offset(w * sx, h * sy))
                }
            } else {
                val sunColor = if (state.dayPhase.lowercase() == "dusk" || state.dayPhase.lowercase() == "dawn") {
                    Color(0xFFFBBF24)
                } else {
                    Color(0xFFFDE047)
                }
                drawCircle(sunColor.copy(alpha = 0.28f), radius = 24.dp.toPx(), center = Offset(w * 0.78f, h * 0.26f))
                drawCircle(sunColor, radius = 14.dp.toPx(), center = Offset(w * 0.78f, h * 0.26f))
            }

            // Clouds for cloudy/rainy/breezy
            if (state.weather.lowercase() != "sunny") {
                val cloudShift = if (reduceMotion) 0f else (drift * 24.dp.toPx())
                val cloudColor = if (state.dayPhase.lowercase() == "night") Color(0xFF64748B) else Color.White.copy(alpha = 0.85f)
                val cx1 = ((w * 0.26f + cloudShift) % w)
                drawCircle(cloudColor, radius = 12.dp.toPx(), center = Offset(cx1, h * 0.26f))
                drawCircle(cloudColor, radius = 15.dp.toPx(), center = Offset(cx1 + 14.dp.toPx(), h * 0.23f))
                drawCircle(cloudColor, radius = 11.dp.toPx(), center = Offset(cx1 + 28.dp.toPx(), h * 0.27f))
            }

            // Ground hills
            val hillPath = Path().apply {
                moveTo(0f, h)
                lineTo(0f, h * 0.68f)
                quadraticTo(w * 0.30f, h * 0.48f, w * 0.62f, h * 0.66f)
                quadraticTo(w * 0.84f, h * 0.56f, w, h * 0.66f)
                lineTo(w, h)
                close()
            }
            drawPath(hillPath, color = hillColor)

            // Cottage / Lighthouse silhouette
            val houseX = w * 0.54f
            val houseBaseY = h * 0.66f
            val houseW = 28.dp.toPx()
            val houseH = 22.dp.toPx()
            drawRoundRect(
                color = if (state.dayPhase.lowercase() == "night") Color(0xFF334155) else Color(0xFFF8FAFC),
                topLeft = Offset(houseX, houseBaseY - houseH),
                size = Size(houseW, houseH),
                cornerRadius = CornerRadius(2.dp.toPx(), 2.dp.toPx()),
            )
            val roofPath = Path().apply {
                moveTo(houseX - 4.dp.toPx(), houseBaseY - houseH)
                lineTo(houseX + houseW * 0.5f, houseBaseY - houseH - 13.dp.toPx())
                lineTo(houseX + houseW + 4.dp.toPx(), houseBaseY - houseH)
                close()
            }
            drawPath(roofPath, color = Color(0xFF9A3412))
            if (state.beaconLit || state.dayPhase.lowercase() == "night") {
                drawRoundRect(
                    color = Color(0xFFFDE047),
                    topLeft = Offset(houseX + houseW * 0.35f, houseBaseY - houseH * 0.65f),
                    size = Size(8.dp.toPx(), 8.dp.toPx()),
                    cornerRadius = CornerRadius(1.5.dp.toPx(), 1.5.dp.toPx()),
                )
            }

            // Vegetation scaled by flourishLevel (0..4)
            val treePositions = listOf(0.16f, 0.28f, 0.40f, 0.78f).take(flourish)
            treePositions.forEachIndexed { idx, fx ->
                val tx = w * fx
                val ty = h * (if (idx == 1) 0.62f else 0.67f)
                val crownR = (9 + idx * 2).dp.toPx()
                drawRect(
                    color = Color(0xFF5C4033),
                    topLeft = Offset(tx - 2.dp.toPx(), ty - 12.dp.toPx()),
                    size = Size(4.dp.toPx(), 14.dp.toPx()),
                )
                drawCircle(
                    color = if (state.dayPhase.lowercase() == "night") Color(0xFF2E5940) else Color(0xFF22C55E),
                    radius = crownR,
                    center = Offset(tx, ty - 16.dp.toPx()),
                )
            }

            // Rain streaks (static when reduceMotion is on)
            if (state.weather.lowercase() == "rainy") {
                val rainColor = Color.White.copy(alpha = 0.55f)
                for (i in 0 until 12) {
                    val rx = w * ((i + 0.5f) / 12f)
                    val offsetY = if (reduceMotion) 0f else ((drift * 48.dp.toPx() + i * 9.dp.toPx()) % (h * 0.6f))
                    val ry = h * 0.24f + offsetY
                    drawLine(
                        color = rainColor,
                        start = Offset(rx, ry),
                        end = Offset(rx - 4.dp.toPx(), ry + 12.dp.toPx()),
                        strokeWidth = 1.4.dp.toPx(),
                        cap = StrokeCap.Round,
                    )
                }
            }
        }

        if (!caption.isNullOrBlank()) {
            Text(
                text = caption,
                style = MaterialTheme.typography.labelSmall,
                color = theme.textSecondary,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
