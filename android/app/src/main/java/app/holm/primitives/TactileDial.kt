package app.holm.primitives

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Remove
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.holm.theme.LocalHolmTheme
import app.holm.theme.ThemeStyle
import app.holm.ui.HolmSensoryCue
import app.holm.ui.rememberHolmReducedMotion
import app.holm.ui.rememberHolmSensoryEngine
import kotlinx.coroutines.delay
import java.math.BigDecimal
import java.util.Locale
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.round

/**
 * Pure Kotlin numeric helpers mirroring `crates/holm-runtime/src/primitives_tactile.rs`.
 */
object TactileDialMath {
    const val MAX_DECIMALS = 10
    const val FALLBACK_STEP = 1.0

    fun decimalPlaces(value: Double): Int {
        if (!value.isFinite() || value == 0.0) return 0
        val plain = BigDecimal.valueOf(abs(value)).stripTrailingZeros().toPlainString()
        val dotIdx = plain.indexOf('.')
        if (dotIdx < 0) return 0
        return (plain.length - dotIdx - 1).coerceIn(0, MAX_DECIMALS)
    }

    fun precision(min: Double, max: Double, step: Double): Int =
        maxOf(decimalPlaces(step), decimalPlaces(min), decimalPlaces(max)).coerceAtMost(MAX_DECIMALS)

    fun sanitizeBounds(min: Double, max: Double, step: Double): Triple<Double, Double, Double> {
        val safeMin = if (min.isFinite()) min else 0.0
        val safeMax = if (max.isFinite() && max >= safeMin) max else safeMin
        val safeStep = if (step.isFinite() && step > 0.0) step else FALLBACK_STEP
        return Triple(safeMin, safeMax, safeStep)
    }

    fun roundToDecimals(value: Double, decimals: Int): Double {
        if (!value.isFinite()) return 0.0
        val factor = 10.0.pow(decimals.coerceIn(0, MAX_DECIMALS))
        val rounded = round(value * factor) / factor
        return if (rounded == 0.0 || !rounded.isFinite()) 0.0 else rounded
    }

    fun quantize(raw: Double, min: Double, max: Double, step: Double): Double {
        val (safeMin, safeMax, safeStep) = sanitizeBounds(min, max, step)
        val decimals = precision(safeMin, safeMax, safeStep)
        if (!raw.isFinite()) return roundToDecimals(safeMin, decimals)
        val clamped = raw.coerceIn(safeMin, safeMax)
        val index = round((clamped - safeMin) / safeStep)
        val snapped = (safeMin + index * safeStep).coerceIn(safeMin, safeMax)
        val clean = roundToDecimals(snapped, decimals).coerceIn(safeMin, safeMax)
        return if (clean == 0.0) 0.0 else clean
    }

    fun stepValue(current: Double, deltaSteps: Int, min: Double, max: Double, step: Double): Double {
        val (safeMin, safeMax, safeStep) = sanitizeBounds(min, max, step)
        val base = quantize(current, safeMin, safeMax, safeStep)
        val baseIndex = round((base - safeMin) / safeStep).toLong()
        val nextIndex = try {
            Math.addExact(baseIndex, deltaSteps.toLong())
        } catch (_: ArithmeticException) {
            if (deltaSteps >= 0) Long.MAX_VALUE else Long.MIN_VALUE
        }
        val candidate = safeMin + nextIndex.toDouble() * safeStep
        return quantize(candidate, safeMin, safeMax, safeStep)
    }

    fun fraction(value: Double, min: Double, max: Double): Float {
        if (!value.isFinite() || !min.isFinite() || !max.isFinite() || max <= min) return 0f
        return ((value - min) / (max - min)).toFloat().coerceIn(0f, 1f)
    }

    fun format(value: Double, min: Double, max: Double, step: Double): String {
        val (safeMin, safeMax, safeStep) = sanitizeBounds(min, max, step)
        val decimals = precision(safeMin, safeMax, safeStep)
        val q = quantize(value, safeMin, safeMax, safeStep)
        return if (decimals == 0) {
            String.format(Locale.US, "%.0f", q)
        } else {
            String.format(Locale.US, "%.${decimals}f", q)
        }
    }

    /** Formats a step/delta value without clamping it into `[min, max]` (Visual-P1-1). */
    fun formatPlain(value: Double): String {
        if (!value.isFinite()) return "1"
        val normalized = if (value == 0.0) 0.0 else value
        val decimals = decimalPlaces(normalized)
        return if (decimals == 0) {
            String.format(Locale.US, "%.0f", normalized)
        } else {
            String.format(Locale.US, "%.${decimals}f", normalized)
        }
    }

    fun humanizeBareField(raw: String): String {
        val trimmed = raw.trim().trim('_')
        if (trimmed.isEmpty()) return ""
        return trimmed
            .split('_', '-')
            .filter { it.isNotEmpty() }
            .joinToString(" ") { part ->
                part.replaceFirstChar { ch ->
                    if (ch.isLowerCase()) ch.titlecase(Locale.US) else ch.toString()
                }
            }
    }

    fun resolveLabel(
        label: String,
        field: String? = null,
        stateKey: String? = null,
    ): String {
        val trimmed = label.trim()
        if (trimmed.isNotEmpty()) return trimmed
        field?.let {
            val h = humanizeBareField(it)
            if (h.isNotEmpty()) return h
        }
        stateKey?.let {
            val h = humanizeBareField(it)
            if (h.isNotEmpty()) return h
        }
        return "数值调节"
    }
}

/**
 * Pure Kotlin model mirroring `FfiFlatNodeKind.TactileDial`.
 */
data class TactileDialModel(
    val field: String? = null,
    val stateKey: String? = null,
    val label: String,
    val value: Double,
    val min: Double,
    val max: Double,
    val step: Double,
    val unit: String? = null,
    val tone: String? = null,
) {
    val sanitizedBounds: Triple<Double, Double, Double> =
        TactileDialMath.sanitizeBounds(min, max, step)

    val quantizedValue: Double =
        TactileDialMath.quantize(value, sanitizedBounds.first, sanitizedBounds.second, sanitizedBounds.third)

    val resolvedLabel: String =
        TactileDialMath.resolveLabel(label, field, stateKey)
}

/**
 * Precision mechanical tick-wheel / ruler dial composable (INV-11 strict `dp` offsets;
 * `.toPx()` called only inside `Canvas` drawScope).
 *
 * Features:
 * - Drag & tap along the tick track with exact step snapping and zero float tails
 * - Keyboard `←` / `→` stepping when focused
 * - Tap monospace readout for inline direct numeric input
 * - TalkBack `setProgress` adjustable action
 * - 12-theme linkage + `HolmSensoryEngine` + `HolmReducedMotion`
 */
@Composable
fun HolmTactileDial(
    model: TactileDialModel,
    isPreviewMode: Boolean = false,
    externalValue: Double? = null,
    onChange: (Double) -> Unit = {},
    onFocusHeader: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val sensory = rememberHolmSensoryEngine()
    val view = LocalView.current

    val (safeMin, safeMax, safeStep) = model.sanitizedBounds
    val isMono = theme.spec.style == ThemeStyle.EINK_MONO
    val tint = if (isMono) {
        theme.textPrimary
    } else if (model.tone != null) {
        theme.toneColor(model.tone)
    } else {
        theme.accent
    }
    val isSquareStyle = theme.spec.style == ThemeStyle.SWISS_BRUTAL ||
        theme.spec.style == ThemeStyle.RETRO_ARCADE ||
        theme.spec.style == ThemeStyle.BLUEPRINT_ARCH

    var currentValue by remember(safeMin, safeMax, safeStep) {
        mutableDoubleStateOf(
            TactileDialMath.quantize(externalValue ?: model.value, safeMin, safeMax, safeStep),
        )
    }
    var isEditingInline by remember { mutableStateOf(false) }
    var inlineText by remember { mutableStateOf("") }
    var bumpTargetDp by remember { mutableStateOf(0.dp) }
    var trackWidthPx by remember { mutableDoubleStateOf(1.0) }

    LaunchedEffect(externalValue, model.value, safeMin, safeMax, safeStep) {
        val next = TactileDialMath.quantize(externalValue ?: model.value, safeMin, safeMax, safeStep)
        if (abs(next - currentValue) > 1e-12) {
            currentValue = next
        }
    }

    LaunchedEffect(bumpTargetDp) {
        if (bumpTargetDp != 0.dp) {
            delay(70L)
            bumpTargetDp = 0.dp
        }
    }

    val bumpOffsetDp by animateDpAsState(
        targetValue = if (reduceMotion) 0.dp else bumpTargetDp,
        animationSpec = spring(dampingRatio = 0.55f, stiffness = 500f),
        label = "dialBoundaryBump",
    )

    val valueString = TactileDialMath.format(currentValue, safeMin, safeMax, safeStep)
    val minString = TactileDialMath.format(safeMin, safeMin, safeMax, safeStep)
    val maxString = TactileDialMath.format(safeMax, safeMin, safeMax, safeStep)
    val stepString = TactileDialMath.formatPlain(safeStep)
    val progress = TactileDialMath.fraction(currentValue, safeMin, safeMax)
    val unitSuffix = model.unit?.trim().orEmpty()
    val stateDesc = if (unitSuffix.isNotEmpty()) "$valueString $unitSuffix" else valueString

    fun commit(next: Double) {
        val quantized = TactileDialMath.quantize(next, safeMin, safeMax, safeStep)
        if (abs(quantized - currentValue) < 1e-12) return
        currentValue = quantized
        sensory.play(HolmSensoryCue.TICK, view)
        onChange(quantized)
    }

    fun stepBy(deltaSteps: Int) {
        val next = TactileDialMath.stepValue(currentValue, deltaSteps, safeMin, safeMax, safeStep)
        if (abs(next - currentValue) < 1e-12) {
            sensory.play(HolmSensoryCue.BOUNDARY, view)
            if (!reduceMotion) {
                bumpTargetDp = if (deltaSteps >= 0) 4.dp else (-4).dp
            }
            return
        }
        commit(next)
    }

    fun applyPointerX(xPx: Float) {
        val padPx = trackWidthPx * 0.04
        val usable = (trackWidthPx - padPx * 2.0).coerceAtLeast(1.0)
        val clampedX = (xPx.toDouble() - padPx).coerceIn(0.0, usable)
        val ratio = clampedX / usable
        val raw = safeMin + ratio * (safeMax - safeMin)
        val quantized = TactileDialMath.quantize(raw, safeMin, safeMax, safeStep)
        if (abs(quantized - currentValue) < 1e-12) {
            if (raw < safeMin - 1e-9 || raw > safeMax + 1e-9) {
                sensory.play(HolmSensoryCue.BOUNDARY, view)
            }
            return
        }
        commit(quantized)
    }

    fun commitInline() {
        val parsed = inlineText.trim().toDoubleOrNull()
        if (parsed != null && parsed.isFinite()) {
            commit(parsed)
        }
        isEditingInline = false
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(theme.cornerRadius))
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, RoundedCornerShape(theme.cornerRadius))
            .padding(14.dp)
            .focusable(enabled = !isPreviewMode && !isEditingInline)
            .onPreviewKeyEvent { event ->
                if (isPreviewMode || isEditingInline || event.type != KeyEventType.KeyDown) {
                    return@onPreviewKeyEvent false
                }
                when (event.key) {
                    Key.DirectionLeft -> {
                        stepBy(-1)
                        true
                    }
                    Key.DirectionRight -> {
                        stepBy(1)
                        true
                    }
                    else -> false
                }
            }
            .semantics(mergeDescendants = false) {
                contentDescription = model.resolvedLabel
                stateDescription = stateDesc
                setProgress { target ->
                    if (isPreviewMode) {
                        false
                    } else {
                        commit(target.toDouble())
                        true
                    }
                }
            },
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        // Header row: label, monospace readout (tap to edit inline), and - / + steppers.
        // A7: Mount header-only AI focus strictly on the label row, isolated from the ruler track.
        HolmHeaderAiFocusWrapper(
            onFocusHeader = onFocusHeader,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = model.resolvedLabel,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = theme.textPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Spacer(modifier = Modifier.width(8.dp))

                if (isEditingInline) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        BasicTextField(
                            value = inlineText,
                            onValueChange = { inlineText = it },
                            singleLine = true,
                            textStyle = TextStyle(
                                color = theme.textPrimary,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Bold,
                                fontFamily = FontFamily.Monospace,
                                textAlign = TextAlign.End,
                            ),
                            cursorBrush = SolidColor(tint),
                            keyboardOptions = KeyboardOptions(
                                keyboardType = KeyboardType.Decimal,
                                imeAction = ImeAction.Done,
                            ),
                            keyboardActions = KeyboardActions(onDone = { commitInline() }),
                            modifier = Modifier
                                .width(76.dp)
                                .clip(RoundedCornerShape(6.dp))
                                .background(theme.bgSurface)
                                .border(1.dp, tint, RoundedCornerShape(6.dp))
                                .padding(horizontal = 8.dp, vertical = 5.dp),
                        )
                        TextButton(onClick = { commitInline() }) {
                            Text("确定", color = tint)
                        }
                    }
                } else {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Row(
                            modifier = Modifier
                                .clip(RoundedCornerShape(if (isSquareStyle) 2.dp else 7.dp))
                                .background(tint.copy(alpha = 0.11f))
                                .clickable(enabled = !isPreviewMode) {
                                    inlineText = valueString
                                    isEditingInline = true
                                }
                                .padding(horizontal = 8.dp, vertical = 3.dp),
                            verticalAlignment = Alignment.Bottom,
                            horizontalArrangement = Arrangement.spacedBy(3.dp),
                        ) {
                            Text(
                                text = valueString,
                                fontSize = 19.sp,
                                fontWeight = FontWeight.Bold,
                                fontFamily = FontFamily.Monospace,
                                color = tint,
                                maxLines = 1,
                            )
                            if (unitSuffix.isNotEmpty()) {
                                Text(
                                    text = unitSuffix,
                                    fontSize = 11.sp,
                                    color = theme.textSecondary,
                                    maxLines = 1,
                                )
                            }
                        }

                        DialStepperButton(
                            isSquare = isSquareStyle,
                            enabled = !isPreviewMode && currentValue > safeMin + 1e-12,
                            contentDescription = "减少 ${model.resolvedLabel}",
                            onClick = { stepBy(-1) },
                            isIncrease = false,
                        )
                        DialStepperButton(
                            isSquare = isSquareStyle,
                            enabled = !isPreviewMode && currentValue < safeMax - 1e-12,
                            contentDescription = "增加 ${model.resolvedLabel}",
                            onClick = { stepBy(1) },
                            isIncrease = true,
                        )
                    }
                }
            }
        }

        // Precision graduated ruler track (all outer sizes/offsets in dp; toPx only inside Canvas).
        val trackShape = RoundedCornerShape(if (isSquareStyle) 2.dp else 10.dp)
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(44.dp)
                .clip(trackShape)
                .background(theme.bgSurface)
                .border(theme.borderWidth.coerceAtMost(1.25.dp), theme.border, trackShape)
                .onSizeChanged { trackWidthPx = it.width.toDouble().coerceAtLeast(1.0) }
                .pointerInput(isPreviewMode, isEditingInline, safeMin, safeMax, safeStep) {
                    if (isPreviewMode || isEditingInline) return@pointerInput
                    detectTapGestures { offset -> applyPointerX(offset.x) }
                }
                .pointerInput(isPreviewMode, isEditingInline, safeMin, safeMax, safeStep) {
                    if (isPreviewMode || isEditingInline) return@pointerInput
                    detectHorizontalDragGestures { change, _ ->
                        change.consume()
                        applyPointerX(change.position.x)
                    }
                },
        ) {
            val totalTicks = 36
            Canvas(
                modifier = Modifier
                    .fillMaxSize()
                    .offset(x = bumpOffsetDp),
            ) {
                val padX = 10.dp.toPx()
                val usable = (size.width - padX * 2f).coerceAtLeast(1f)
                val activeX = padX + usable * progress
                val centerY = size.height * 0.56f

                for (i in 0..totalTicks) {
                    val t = i.toFloat() / totalTicks.toFloat()
                    val x = padX + usable * t
                    val isMajor = i % 6 == 0
                    val isMedium = i % 3 == 0
                    val tickHeight = when {
                        isMajor -> 18.dp.toPx()
                        isMedium -> 12.dp.toPx()
                        else -> 7.dp.toPx()
                    }
                    val isActive = x <= activeX + 0.5f
                    val color = if (isActive) {
                        tint.copy(alpha = if (isMajor) 1f else 0.72f)
                    } else {
                        theme.textTertiary.copy(alpha = if (isMajor) 0.58f else 0.32f)
                    }
                    drawLine(
                        color = color,
                        start = Offset(x, centerY - tickHeight * 0.5f),
                        end = Offset(x, centerY + tickHeight * 0.5f),
                        strokeWidth = if (isMajor) 2.dp.toPx() else 1.1.dp.toPx(),
                        cap = StrokeCap.Round,
                    )
                }

                // Active needle
                val needleW = if (isSquareStyle) 4.dp.toPx() else 3.5.dp.toPx()
                val needleTop = 6.dp.toPx()
                val needleH = (size.height - 12.dp.toPx()).coerceAtLeast(10.dp.toPx())
                drawRoundRect(
                    color = tint,
                    topLeft = Offset(activeX - needleW * 0.5f, needleTop),
                    size = Size(needleW, needleH),
                    cornerRadius = if (isSquareStyle) CornerRadius.Zero else CornerRadius(2.dp.toPx()),
                )

                // Tactile cap dot / block
                val capRadius = 4.2.dp.toPx()
                val capCenter = Offset(activeX, 7.5.dp.toPx())
                if (isSquareStyle) {
                    drawRect(
                        color = tint,
                        topLeft = Offset(capCenter.x - capRadius, capCenter.y - capRadius),
                        size = Size(capRadius * 2f, capRadius * 2f),
                    )
                    drawRect(
                        color = theme.bgCard,
                        topLeft = Offset(capCenter.x - capRadius, capCenter.y - capRadius),
                        size = Size(capRadius * 2f, capRadius * 2f),
                        style = Stroke(width = 1.4.dp.toPx()),
                    )
                } else {
                    drawCircle(color = tint, radius = capRadius, center = capCenter)
                    drawCircle(
                        color = theme.bgCard,
                        radius = capRadius,
                        center = capCenter,
                        style = Stroke(width = 1.4.dp.toPx()),
                    )
                }
            }
        }

        // Bounds footer row
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = minString,
                fontSize = 10.sp,
                fontFamily = FontFamily.Monospace,
                color = theme.textSecondary,
            )
            Text(
                text = if (unitSuffix.isNotEmpty()) "步进 $stepString $unitSuffix" else "步进 $stepString",
                fontSize = 10.sp,
                fontFamily = FontFamily.Monospace,
                color = theme.textSecondary,
            )
            Text(
                text = maxString,
                fontSize = 10.sp,
                fontFamily = FontFamily.Monospace,
                color = theme.textSecondary,
            )
        }
    }
}

@Composable
private fun DialStepperButton(
    isSquare: Boolean,
    enabled: Boolean,
    contentDescription: String,
    isIncrease: Boolean,
    onClick: () -> Unit,
) {
    val theme = LocalHolmTheme.current
    val shape = RoundedCornerShape(if (isSquare) 2.dp else 7.dp)
    Box(
        modifier = Modifier
            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
            .clickable(enabled = enabled, onClick = onClick)
            .semantics {
                this.contentDescription = contentDescription
            },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .size(30.dp)
                .clip(shape)
                .background(theme.bgSurface)
                .border(theme.borderWidth.coerceAtMost(1.25.dp), theme.border, shape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = if (isIncrease) Icons.Outlined.Add else Icons.Outlined.Remove,
                contentDescription = null,
                tint = if (enabled) theme.textPrimary else theme.textTertiary.copy(alpha = 0.5f),
                modifier = Modifier.size(14.dp),
            )
        }
    }
}
