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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.holm.theme.LocalHolmTheme
import app.holm.ui.rememberHolmReducedMotion
import kotlin.math.PI
import kotlin.math.roundToInt
import kotlin.math.sin

enum class LiveVectorPresetKind(val wireName: String) {
    LIQUID_CUP("liquid_cup"),
    SPROUT_POT("sprout_pot"),
    BUDGET_ORB("budget_orb"),
    ;

    companion object {
        fun fromWire(value: String?): LiveVectorPresetKind =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: LIQUID_CUP
    }
}

object LiveVectorMath {
    fun resolveRatio(value: Double, maxValue: Double): Float {
        if (!value.isFinite() || !maxValue.isFinite() || maxValue <= 0.0) return 0f
        return (value.coerceAtLeast(0.0) / maxValue).toFloat().coerceIn(0f, 1f)
    }

    /** Exact 6 stages matching `crates/holm-runtime/src/primitives_v10.rs`. */
    fun sproutStage(streakDays: Double): Int {
        val days = if (streakDays.isFinite()) streakDays.roundToInt() else 0
        return when {
            days <= 0 -> 0
            days <= 2 -> 1
            days <= 6 -> 2
            days <= 13 -> 3
            days <= 20 -> 4
            else -> 5
        }
    }
}

@Composable
fun HolmLiveVector(
    preset: LiveVectorPresetKind,
    value: Double,
    maxValue: Double,
    modifier: Modifier = Modifier,
    title: String? = null,
    caption: String? = null,
    tone: String? = null,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val ratio = LiveVectorMath.resolveRatio(value, maxValue)
    val rawRatio = if (maxValue.isFinite() && maxValue > 0.0 && value.isFinite()) value / maxValue else 0.0

    val semanticColor = when (preset) {
        LiveVectorPresetKind.LIQUID_CUP -> if (ratio > 0.8f) theme.warning else theme.toneColor(tone ?: "accent")
        LiveVectorPresetKind.SPROUT_POT -> theme.positive
        LiveVectorPresetKind.BUDGET_ORB -> when {
            rawRatio > 0.95 -> theme.danger
            rawRatio >= 0.70 -> theme.warning
            else -> theme.positive
        }
    }

    val phase = if (reduceMotion || preset == LiveVectorPresetKind.SPROUT_POT) {
        0f
    } else {
        val transition = rememberInfiniteTransition(label = "live_vector_wave")
        val anim by transition.animateFloat(
            initialValue = 0f,
            targetValue = (PI * 2.0).toFloat(),
            animationSpec = infiniteRepeatable(tween(2600, easing = LinearEasing), RepeatMode.Restart),
            label = "wave_phase",
        )
        anim
    }

    val percent = (ratio * 100f).roundToInt()
    val stateSummary = when (preset) {
        LiveVectorPresetKind.SPROUT_POT -> {
            val stage = LiveVectorMath.sproutStage(value)
            "Stage $stage of 5" + if (reduceMotion) ", static" else ""
        }
        LiveVectorPresetKind.LIQUID_CUP -> "$percent%" + if (reduceMotion) ", static" else ""
        LiveVectorPresetKind.BUDGET_ORB -> "$percent% used" + if (reduceMotion) ", static" else ""
    }
    val sceneDescription = buildString {
        append(title?.takeIf { it.isNotBlank() } ?: preset.wireName.replace('_', ' '))
        if (!caption.isNullOrBlank()) {
            append(", ")
            append(caption)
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
                contentDescription = sceneDescription
                stateDescription = stateSummary
            }
            .padding(theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (!title.isNullOrBlank() || onFocusHeader != null) {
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
                        text = title?.takeIf { it.isNotBlank() }
                            ?: preset.wireName.replace('_', ' '),
                        style = MaterialTheme.typography.titleMedium,
                        color = theme.textPrimary,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = "${(ratio * 100f).roundToInt()}%",
                        style = MaterialTheme.typography.labelLarge,
                        color = semanticColor,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
        }

        Canvas(
            modifier = Modifier
                .fillMaxWidth()
                .height(140.dp)
                .semantics {
                    contentDescription = sceneDescription
                    stateDescription = stateSummary
                },
        ) {
            val w = size.width
            val h = size.height
            val cx = w * 0.5f
            val cy = h * 0.5f
            val strokeW = 2.dp.toPx()

            when (preset) {
                LiveVectorPresetKind.LIQUID_CUP -> {
                    val cupW = minOf(w * 0.42f, 112.dp.toPx())
                    val cupH = h * 0.80f
                    val left = cx - cupW * 0.5f
                    val top = cy - cupH * 0.5f
                    val cupPath = Path().apply {
                        moveTo(left + 4.dp.toPx(), top)
                        lineTo(left + cupW - 4.dp.toPx(), top)
                        lineTo(left + cupW - 12.dp.toPx(), top + cupH)
                        lineTo(left + 12.dp.toPx(), top + cupH)
                        close()
                    }
                    clipPath(cupPath) {
                        val waterY = top + cupH * (1f - ratio)
                        val amp = if (reduceMotion) 0f else 4.dp.toPx()
                        val wave = Path().apply {
                            moveTo(left, top + cupH)
                            var x = left
                            val step = 6.dp.toPx()
                            while (x <= left + cupW + step) {
                                val t = (x - left) / cupW
                                val y = waterY + sin(t * PI * 2.0 + phase).toFloat() * amp
                                lineTo(x, y)
                                x += step
                            }
                            lineTo(left + cupW, top + cupH)
                            close()
                        }
                        drawPath(wave, color = semanticColor.copy(alpha = 0.82f))
                        if (!reduceMotion) {
                            val wave2 = Path().apply {
                                moveTo(left, top + cupH)
                                var x = left
                                val step = 6.dp.toPx()
                                while (x <= left + cupW + step) {
                                    val t = (x - left) / cupW
                                    val y = waterY + sin(t * PI * 2.0 + phase + 1.8f).toFloat() * amp * 0.7f
                                    lineTo(x, y)
                                    x += step
                                }
                                lineTo(left + cupW, top + cupH)
                                close()
                            }
                            drawPath(wave2, color = semanticColor.copy(alpha = 0.42f))
                        }
                    }
                    drawPath(cupPath, color = theme.border.copy(alpha = 0.85f), style = Stroke(width = strokeW))
                }

                LiveVectorPresetKind.SPROUT_POT -> {
                    val stage = LiveVectorMath.sproutStage(value)
                    val potW = 68.dp.toPx()
                    val potH = 38.dp.toPx()
                    val potTop = h - potH - 12.dp.toPx()
                    val potPath = Path().apply {
                        moveTo(cx - potW * 0.5f, potTop)
                        lineTo(cx + potW * 0.5f, potTop)
                        lineTo(cx + potW * 0.36f, potTop + potH)
                        lineTo(cx - potW * 0.36f, potTop + potH)
                        close()
                    }
                    drawPath(potPath, color = Color(0xFFB86B4B))
                    drawRoundRect(
                        color = Color(0xFF9F583B),
                        topLeft = Offset(cx - potW * 0.56f, potTop - 6.dp.toPx()),
                        size = Size(potW * 1.12f, 10.dp.toPx()),
                        cornerRadius = CornerRadius(3.dp.toPx(), 3.dp.toPx()),
                    )
                    // Seed dot always shown at stage 0
                    if (stage == 0) {
                        drawCircle(Color(0xFF6B4F35), radius = 4.dp.toPx(), center = Offset(cx, potTop - 8.dp.toPx()))
                    } else {
                        val stemH = when (stage) {
                            1 -> 18.dp.toPx()
                            2 -> 30.dp.toPx()
                            3 -> 44.dp.toPx()
                            4 -> 56.dp.toPx()
                            else -> 64.dp.toPx()
                        }
                        val stemTop = potTop - 6.dp.toPx() - stemH
                        drawLine(
                            color = semanticColor,
                            start = Offset(cx, potTop - 6.dp.toPx()),
                            end = Offset(cx, stemTop),
                            strokeWidth = 3.5.dp.toPx(),
                            cap = StrokeCap.Round,
                        )
                        if (stage >= 2) {
                            drawOval(
                                color = semanticColor,
                                topLeft = Offset(cx - 22.dp.toPx(), potTop - 26.dp.toPx()),
                                size = Size(20.dp.toPx(), 11.dp.toPx()),
                            )
                            drawOval(
                                color = semanticColor,
                                topLeft = Offset(cx + 2.dp.toPx(), potTop - 26.dp.toPx()),
                                size = Size(20.dp.toPx(), 11.dp.toPx()),
                            )
                        }
                        if (stage >= 3) {
                            drawOval(
                                color = semanticColor.copy(alpha = 0.9f),
                                topLeft = Offset(cx - 26.dp.toPx(), stemTop + 14.dp.toPx()),
                                size = Size(24.dp.toPx(), 12.dp.toPx()),
                            )
                            drawOval(
                                color = semanticColor.copy(alpha = 0.9f),
                                topLeft = Offset(cx + 2.dp.toPx(), stemTop + 14.dp.toPx()),
                                size = Size(24.dp.toPx(), 12.dp.toPx()),
                            )
                        }
                        if (stage == 4) {
                            drawCircle(Color(0xFFF59E0B), radius = 7.dp.toPx(), center = Offset(cx, stemTop))
                        }
                        if (stage >= 5) {
                            val petalR = 7.dp.toPx()
                            for (i in 0 until 5) {
                                val ang = (i * 72.0) * PI / 180.0
                                val px = cx + kotlin.math.cos(ang).toFloat() * 10.dp.toPx()
                                val py = stemTop + sin(ang).toFloat() * 10.dp.toPx()
                                drawCircle(Color(0xFFF472B6), radius = petalR, center = Offset(px, py))
                            }
                            drawCircle(Color(0xFFFBBF24), radius = 6.dp.toPx(), center = Offset(cx, stemTop))
                        }
                    }
                }

                LiveVectorPresetKind.BUDGET_ORB -> {
                    val r = minOf(w, h) * 0.40f
                    val orbPath = Path().apply {
                        addOval(androidx.compose.ui.geometry.Rect(cx - r, cy - r, cx + r, cy + r))
                    }
                    clipPath(orbPath) {
                        val waterY = cy + r - (r * 2f) * ratio
                        val amp = if (reduceMotion) 0f else 3.5.dp.toPx()
                        val wave = Path().apply {
                            moveTo(cx - r, cy + r)
                            var x = cx - r
                            val step = 6.dp.toPx()
                            while (x <= cx + r + step) {
                                val t = (x - (cx - r)) / (r * 2f)
                                val y = waterY + sin(t * PI * 2.0 + phase).toFloat() * amp
                                lineTo(x, y)
                                x += step
                            }
                            lineTo(cx + r, cy + r)
                            close()
                        }
                        drawPath(wave, color = semanticColor.copy(alpha = 0.78f))
                    }
                    drawCircle(theme.border.copy(alpha = 0.85f), radius = r, center = Offset(cx, cy), style = Stroke(width = strokeW))
                    drawCircle(
                        Color.White.copy(alpha = if (theme.isDark) 0.16f else 0.55f),
                        radius = r * 0.22f,
                        center = Offset(cx - r * 0.34f, cy - r * 0.34f),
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
