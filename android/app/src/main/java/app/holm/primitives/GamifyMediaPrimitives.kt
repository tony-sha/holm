package app.holm.primitives

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AutoAwesome
import androidx.compose.material.icons.outlined.Casino
import androidx.compose.material.icons.outlined.Photo
import androidx.compose.material.icons.outlined.Verified
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.holm.R
import app.holm.theme.LocalHolmTheme
import app.holm.theme.ThemeStyle
import app.holm.ui.HolmSensoryCue
import app.holm.ui.rememberHolmReducedMotion
import app.holm.ui.rememberHolmSensoryEngine
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.sin
import kotlin.random.Random

// --- Standalone models mirroring FlatNodeKind::{StampGrid, RandomPicker, MediaGallery} ---

data class StampCellModel(
    val dateIso: String,
    val stamped: Boolean,
    val label: String,
)

data class StampGridModel(
    val title: String? = null,
    val islandId: String? = null,
    val targetCount: Int = 30,
    val currentStreak: Int = 0,
    val longestStreak: Int = 0,
    val stampIcon: String = "seal.fill",
    val tone: String? = null,
    val cells: List<StampCellModel>,
) {
    val clampedTargetCount: Int get() = targetCount.coerceIn(1, 366)
    val stampedCount: Int get() = cells.count { it.stamped }
}

enum class PickerStyleKind(val wireName: String) {
    WHEEL("wheel"),
    BLIND_BOX("blind_box"),
}

data class PickerCandidateModel(
    val id: String,
    val label: String,
    val value: String,
)

data class RandomPickerModel(
    val title: String? = null,
    val buttonLabel: String = "抽一个",
    val style: PickerStyleKind = PickerStyleKind.WHEEL,
    val tone: String? = null,
    val candidates: List<PickerCandidateModel>,
) {
    val boundedCandidates: List<PickerCandidateModel> get() = candidates.take(64)
}

data class MediaGalleryItemModel(
    val recordId: String,
    val attachmentId: String? = null,
    val caption: String? = null,
    val dateLabel: String? = null,
    val hasThumb: Boolean = false,
)

data class MediaGalleryModel(
    val columns: Int = 3,
    val items: List<MediaGalleryItemModel>,
) {
    val clampedColumns: Int get() = columns.coerceIn(2, 4)
}

// --- Shared v0.5.0 WS-F Celebration Confetti (<= 28 pieces, 1200ms, Reduce Motion aware) ---

object HolmCelebrationConstants {
    const val MAX_CONFETTI_PIECES = 28
    const val CONFETTI_DURATION_MS = 1_200
    const val STAMP_HOLD_CHARGE_MS = 450L
    const val STAMP_EARLY_RELEASE_FADE_MS = 220
}

private data class ConfettiPieceSpec(
    val angle: Double,
    val speedDp: Float,
    val spinDegPerSec: Float,
    val widthDp: Float,
    val heightDp: Float,
    val colorIndex: Int,
    val driftDp: Float,
)

private val CONFETTI_PIECES: List<ConfettiPieceSpec> = List(HolmCelebrationConstants.MAX_CONFETTI_PIECES) { i ->
    val frac = i.toDouble() / HolmCelebrationConstants.MAX_CONFETTI_PIECES.toDouble()
    val angle = -PI * 0.88 + frac * PI * 0.76 + ((i * 17) % 11) * 0.025
    val speedDp = 78f + ((i * 37) % 64).toFloat()
    val spinDeg = (if (i % 2 == 0) 1f else -1f) * (180f + ((i * 23) % 180).toFloat())
    val w = if (i % 3 == 0) 7f else 5.5f
    val h = if (i % 3 == 0) 3.5f else 5.5f
    val driftDp = ((i % 7) - 3) * 14f
    ConfettiPieceSpec(angle, speedDp, spinDeg, w, h, i % 5, driftDp)
}

/**
 * Lightweight pure-vector confetti celebration overlay (<= 28 pieces, 1.2s, non-blocking).
 * Shared by `HolmStampGrid` target completion and `HolmLiveTimer` completion.
 * Automatically degrades to a subtle zero-particle opacity fade when Reduce Motion is enabled.
 */
@Composable
fun HolmConfettiBurst(
    triggerToken: Int,
    tint: Color,
    message: String? = null,
    modifier: Modifier = Modifier,
) {
    val reduceMotion = rememberHolmReducedMotion()
    val progress = remember { Animatable(0f) }
    val fadeAlpha = remember { Animatable(0f) }
    var isVisible by remember { mutableStateOf(false) }

    LaunchedEffect(triggerToken) {
        if (triggerToken <= 0) return@LaunchedEffect
        isVisible = true
        if (reduceMotion) {
            fadeAlpha.snapTo(0f)
            fadeAlpha.animateTo(1f, tween(180))
            delay(850L)
            fadeAlpha.animateTo(0f, tween(240))
            isVisible = false
        } else {
            progress.snapTo(0f)
            progress.animateTo(
                targetValue = 1f,
                animationSpec = tween(
                    durationMillis = HolmCelebrationConstants.CONFETTI_DURATION_MS,
                    easing = LinearEasing,
                ),
            )
            isVisible = false
        }
    }

    if (!isVisible) return

    Box(modifier = modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        if (reduceMotion) {
            if (!message.isNullOrBlank()) {
                Surface(
                    color = tint.copy(alpha = 0.16f),
                    shape = CircleShape,
                    modifier = Modifier
                        .alpha(fadeAlpha.value)
                        .border(1.dp, tint.copy(alpha = 0.5f), CircleShape),
                ) {
                    Text(
                        text = message,
                        color = tint,
                        style = MaterialTheme.typography.labelMedium,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                    )
                }
            }
        } else {
            val t = progress.value
            val elapsedSec = t * (HolmCelebrationConstants.CONFETTI_DURATION_MS / 1000f)
            val alpha = (1f - t.pow(1.8f)).coerceIn(0f, 1f)
            Canvas(modifier = Modifier.fillMaxSize()) {
                val originX = size.width * 0.5f
                val originY = size.height * 0.42f
                val gravityPx = 195.dp.toPx()

                for (piece in CONFETTI_PIECES) {
                    val paletteColor = when (piece.colorIndex) {
                        0 -> tint
                        1 -> Color(0xFFF59E0B)
                        2 -> Color(0xFF10B981)
                        3 -> Color(0xFFFACC15)
                        else -> Color(0xFFEC4899)
                    }
                    val speedPx = piece.speedDp.dp.toPx()
                    val driftPx = piece.driftDp.dp.toPx()
                    val vx = cos(piece.angle).toFloat() * speedPx
                    val vy = sin(piece.angle).toFloat() * speedPx
                    val x = originX + vx * elapsedSec + driftPx * t
                    val y = originY + vy * elapsedSec + 0.5f * gravityPx * elapsedSec * elapsedSec
                    val wPx = piece.widthDp.dp.toPx()
                    val hPx = piece.heightDp.dp.toPx()
                    rotate(degrees = piece.spinDegPerSec * elapsedSec, pivot = Offset(x, y)) {
                        drawRect(
                            color = paletteColor.copy(alpha = alpha),
                            topLeft = Offset(x - wPx * 0.5f, y - hPx * 0.5f),
                            size = Size(wPx, hPx),
                        )
                    }
                }
            }
        }
    }
}

// --- StampGrid Composable ---

@Composable
fun HolmStampGrid(
    model: StampGridModel,
    isPreviewMode: Boolean = false,
    onStamp: (StampCellModel) -> Unit = {},
    onFocusHeader: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val sensory = rememberHolmSensoryEngine()
    val view = LocalView.current
    val scope = rememberCoroutineScope()

    val stampWallTitle = stringResource(R.string.stamp_grid_title_default)
    val streakBadgeText = stringResource(R.string.stamp_grid_streak_badge, model.currentStreak)
    val longestHintText = stringResource(R.string.stamp_grid_longest_hint, model.longestStreak)
    val stampedStateText = stringResource(R.string.stamp_grid_state_stamped)
    val unstampedStateText = stringResource(R.string.stamp_grid_state_unstamped)
    val goalReachedText = stringResource(R.string.stamp_grid_goal_reached)

    val isMono = theme.spec.style == ThemeStyle.EINK_MONO
    val tint = if (isMono) {
        theme.textPrimary
    } else if (model.tone != null) {
        theme.toneColor(model.tone)
    } else {
        theme.accent
    }

    // F-3: scope optimistic stamps to the island. The same StampGrid slot is
    // reused across island switches in one process; keying the overlay by
    // island id recreates it on switch so A's marks never bleed onto B's
    // same-ISO-date cells. Rules live in the pure StampOptimisticState reducer.
    var optimistic by remember(model.islandId) {
        mutableStateOf(StampOptimisticState().forIsland(model.islandId))
    }
    var chargingDate by remember { mutableStateOf<String?>(null) }
    val chargeAnim = remember { Animatable(0f) }
    var impactDate by remember { mutableStateOf<String?>(null) }
    val impactScale = remember { Animatable(1f) }
    val haloProgress = remember { Animatable(0f) }
    var celebrationToken by remember { mutableIntStateOf(0) }

    val totalStamped = optimistic.effectiveCount(model.cells)
    val stampSummaryText = stringResource(
        R.string.stamp_grid_state_summary,
        totalStamped,
        model.clampedTargetCount,
        model.currentStreak,
    )

    fun commitStamp(cell: StampCellModel) {
        val wasUnderTarget = totalStamped < model.clampedTargetCount
        optimistic = optimistic.stamp(cell.dateIso)
        impactDate = cell.dateIso
        sensory.play(HolmSensoryCue.STAMP, view)

        if (!reduceMotion) {
            scope.launch {
                // Slow ritual stamp rebound: 1.18 -> 0.96 -> 1.0 (Design v2 §4.2 (2))
                impactScale.snapTo(1.18f)
                impactScale.animateTo(0.96f, tween(95))
                impactScale.animateTo(1.0f, spring(dampingRatio = 0.58f, stiffness = 420f))
            }
            scope.launch {
                haloProgress.snapTo(0f)
                haloProgress.animateTo(1f, tween(420))
                if (impactDate == cell.dateIso) {
                    impactDate = null
                }
            }
        } else {
            impactDate = null
        }

        onStamp(cell)

        val newCount = optimistic.effectiveCount(model.cells)
        if (wasUnderTarget && newCount >= model.clampedTargetCount) {
            celebrationToken += 1
            sensory.play(HolmSensoryCue.CHIME, view)
        }
    }

    Box(modifier = modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(theme.cornerRadius))
                .background(theme.bgCard)
                .border(theme.borderWidth, theme.border, RoundedCornerShape(theme.cornerRadius))
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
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
                        text = model.title ?: stampWallTitle,
                        style = MaterialTheme.typography.titleMedium,
                        color = theme.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier
                            .weight(1f)
                            .semantics {
                                heading()
                                contentDescription = model.title ?: stampWallTitle
                                stateDescription = stampSummaryText
                            },
                    )
                    Spacer(modifier = Modifier.width(8.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        StampBadge(
                            text = streakBadgeText,
                            bg = (if (isMono) theme.textPrimary else theme.positive).copy(alpha = 0.14f),
                            fg = if (isMono) theme.textPrimary else theme.positive,
                        )
                        StampBadge(
                            text = "$totalStamped/${model.clampedTargetCount}",
                            bg = tint.copy(alpha = 0.14f),
                            fg = tint,
                        )
                    }
                }
            }

            if (model.longestStreak > 0) {
                Text(
                    text = longestHintText,
                    style = MaterialTheme.typography.labelSmall,
                    color = theme.textSecondary,
                )
            }

            val cols = 6
            val rows = model.cells.chunked(cols)
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                rows.forEach { rowCells ->
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        rowCells.forEach { cell ->
                            val isActive = optimistic.isCellStamped(cell)
                            val isCharging = chargingDate == cell.dateIso
                            val isImpacting = impactDate == cell.dateIso
                            val chargeFrac = if (isCharging) chargeAnim.value.coerceIn(0f, 1f) else 0f
                            val paperDepressionScale = if (isCharging && !reduceMotion) {
                                1f - 0.015f * chargeFrac
                            } else {
                                1f
                            }
                            val chargingInkAlpha = 0.22f + 0.78f * chargeFrac
                            val a11yText = if (isActive) {
                                stringResource(R.string.stamp_grid_cell_stamped, cell.dateIso)
                            } else {
                                stringResource(R.string.stamp_grid_cell_unstamped, cell.dateIso)
                            }

                            Box(
                                modifier = Modifier
                                    .weight(1f)
                                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                    .aspectRatio(1f)
                                    .scale(paperDepressionScale)
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(
                                        when {
                                            isActive -> tint.copy(alpha = 0.16f)
                                            isCharging -> tint.copy(alpha = 0.06f + 0.20f * chargeFrac)
                                            else -> theme.bgSurface
                                        },
                                    )
                                    .border(
                                        width = if (isActive || isCharging) 1.5.dp else 1.dp,
                                        color = when {
                                            isActive -> tint.copy(alpha = 0.70f)
                                            isCharging -> tint.copy(alpha = chargingInkAlpha)
                                            else -> theme.border
                                        },
                                        shape = RoundedCornerShape(10.dp),
                                    )
                                    .semantics {
                                        role = Role.Button
                                        selected = isActive
                                        contentDescription = a11yText
                                        stateDescription = if (isActive) stampedStateText else unstampedStateText
                                        if (!isPreviewMode && !isActive) {
                                            onClick {
                                                commitStamp(cell)
                                                true
                                            }
                                        }
                                    }
                                    .pointerInput(isPreviewMode, isActive, cell.dateIso, reduceMotion) {
                                        if (isPreviewMode || isActive) return@pointerInput
                                        val touchSlop = viewConfiguration.touchSlop
                                        awaitEachGesture {
                                            val down = awaitFirstDown(requireUnconsumed = false)
                                            val startPos = down.position
                                            if (reduceMotion) {
                                                // Reduce Motion falls back to instant stamp on clean tap (within touchSlop).
                                                var movedBeyondSlop = false
                                                while (true) {
                                                    val event = awaitPointerEvent()
                                                    val ch = event.changes.firstOrNull { it.id == down.id } ?: break
                                                    if (HolmInteractiveGestureIsolation.shouldCancelStampHold(
                                                            ch.position.x - startPos.x,
                                                            ch.position.y - startPos.y,
                                                            touchSlop,
                                                        )
                                                    ) {
                                                        movedBeyondSlop = true
                                                        break
                                                    }
                                                    if (!ch.pressed) {
                                                        if (!movedBeyondSlop) {
                                                            ch.consume()
                                                            commitStamp(cell)
                                                        }
                                                        break
                                                    }
                                                }
                                                return@awaitEachGesture
                                            }

                                            var completed = false
                                            val chargeJob = scope.launch {
                                                chargingDate = cell.dateIso
                                                sensory.play(HolmSensoryCue.TICK, view)
                                                chargeAnim.snapTo(0f)
                                                chargeAnim.animateTo(
                                                    1f,
                                                    tween(
                                                        HolmCelebrationConstants.STAMP_HOLD_CHARGE_MS.toInt(),
                                                        easing = LinearEasing,
                                                    ),
                                                )
                                                completed = true
                                                chargingDate = null
                                                commitStamp(cell)
                                            }
                                            try {
                                                while (!completed) {
                                                    val event = awaitPointerEvent()
                                                    val ch = event.changes.firstOrNull { it.id == down.id } ?: break
                                                    if (HolmInteractiveGestureIsolation.shouldCancelStampHold(
                                                            ch.position.x - startPos.x,
                                                            ch.position.y - startPos.y,
                                                            touchSlop,
                                                        )
                                                    ) {
                                                        // Exceeded touchSlop: cancel hold immediately and leave event unconsumed for parent ScrollView!
                                                        break
                                                    }
                                                    if (!ch.pressed) {
                                                        break
                                                    }
                                                }
                                            } catch (_: CancellationException) {
                                            } finally {
                                                if (!completed) {
                                                    chargeJob.cancel()
                                                    // Early release (< 0.45s) or scroll cancel: fade smoothly back to idle with 0 DB writes.
                                                    scope.launch {
                                                        chargeAnim.animateTo(
                                                            0f,
                                                            tween(
                                                                HolmCelebrationConstants.STAMP_EARLY_RELEASE_FADE_MS,
                                                                easing = LinearEasing,
                                                            ),
                                                        )
                                                        if (chargingDate == cell.dateIso) {
                                                            chargingDate = null
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    },
                                contentAlignment = Alignment.Center,
                            ) {
                                // Long-press 0.35s charge ring (Canvas uses toPx inside drawScope only).
                                if (isCharging && !reduceMotion) {
                                    Canvas(modifier = Modifier.fillMaxSize().padding(4.dp)) {
                                        drawArc(
                                            color = tint,
                                            startAngle = -90f,
                                            sweepAngle = 360f * chargeAnim.value,
                                            useCenter = false,
                                            style = Stroke(width = 2.4.dp.toPx(), cap = StrokeCap.Round),
                                        )
                                    }
                                }

                                // Ink-bloom halo & 6 radial sparks on impact.
                                if (isImpacting && !reduceMotion) {
                                    Canvas(modifier = Modifier.fillMaxSize()) {
                                        val p = haloProgress.value
                                        val fade = (1f - p).coerceIn(0f, 1f)
                                        val center = Offset(size.width * 0.5f, size.height * 0.44f)
                                        drawCircle(
                                            color = tint.copy(alpha = fade * 0.36f),
                                            radius = (8.dp.toPx() + p * 18.dp.toPx()),
                                            center = center,
                                            style = Stroke(width = 2.dp.toPx()),
                                        )
                                        for (i in 0 until 6) {
                                            val angle = i * (2.0 * PI / 6.0) + 0.3
                                            val r1 = 10.dp.toPx() + p * 12.dp.toPx()
                                            val r2 = r1 + 4.dp.toPx() * fade
                                            drawLine(
                                                color = tint.copy(alpha = fade * 0.85f),
                                                start = Offset(
                                                    center.x + cos(angle).toFloat() * r1,
                                                    center.y + sin(angle).toFloat() * r1,
                                                ),
                                                end = Offset(
                                                    center.x + cos(angle).toFloat() * r2,
                                                    center.y + sin(angle).toFloat() * r2,
                                                ),
                                                strokeWidth = 1.6.dp.toPx(),
                                                cap = StrokeCap.Round,
                                            )
                                        }
                                    }
                                }

                                // Centered icon + date label with zero clipping (INV-11).
                                Column(
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                    verticalArrangement = Arrangement.spacedBy(2.dp),
                                    modifier = Modifier.padding(horizontal = 2.dp),
                                ) {
                                    Icon(
                                        imageVector = if (isActive) Icons.Outlined.Verified else Icons.Outlined.Add,
                                        contentDescription = null,
                                        tint = if (isActive) tint else theme.textSecondary.copy(alpha = 0.55f),
                                        modifier = Modifier
                                            .size(16.dp)
                                            .scale(if (isImpacting && !reduceMotion) impactScale.value else 1f)
                                            .rotate(if (isImpacting && !reduceMotion) -10f else 0f),
                                    )
                                    Text(
                                        text = cell.label,
                                        fontSize = 9.sp,
                                        fontFamily = FontFamily.Monospace,
                                        color = if (isActive) tint else theme.textSecondary,
                                        maxLines = 1,
                                        textAlign = TextAlign.Center,
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                }
                            }
                        }
                        repeat(cols - rowCells.size) {
                            Spacer(modifier = Modifier.weight(1f))
                        }
                    }
                }
            }
        }

        HolmConfettiBurst(
            triggerToken = celebrationToken,
            tint = tint,
            message = goalReachedText,
            modifier = Modifier.matchParentSize(),
        )
    }
}

@Composable
private fun StampBadge(
    text: String,
    bg: Color,
    fg: Color,
) {
    Surface(
        color = bg,
        shape = CircleShape,
    ) {
        Text(
            text = text,
            color = fg,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
        )
    }
}

// --- RandomPicker Composable ---

@Composable
fun HolmRandomPicker(
    model: RandomPickerModel,
    isPreviewMode: Boolean = false,
    onPick: ((PickerCandidateModel) -> Unit)? = null,
    modifier: Modifier = Modifier,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val sensory = rememberHolmSensoryEngine()
    val view = LocalView.current
    val density = LocalDensity.current.density

    val isMono = theme.spec.style == ThemeStyle.EINK_MONO
    val tint = if (isMono) {
        theme.textPrimary
    } else if (model.tone != null) {
        theme.toneColor(model.tone)
    } else {
        theme.accent
    }
    val candidates = model.boundedCandidates
    val scope = rememberCoroutineScope()

    var isSpinning by remember { mutableStateOf(false) }
    var spinStep by remember { mutableIntStateOf(0) }
    var picked by remember { mutableStateOf<PickerCandidateModel?>(null) }
    var showRevealedFace by remember { mutableStateOf(false) }
    val flipAnim = remember { Animatable(0f) }

    LaunchedEffect(candidates) {
        if (picked != null && candidates.none { it.id == picked?.id }) {
            picked = null
            showRevealedFace = false
            flipAnim.snapTo(0f)
        }
    }

    val stageLabel = when {
        candidates.isEmpty() -> "先添加候选选项"
        isSpinning -> candidates[spinStep % candidates.size].label
        picked != null -> picked!!.label
        else -> "点击下方开始抽取"
    }

    val wheelIconRotation by animateFloatAsState(
        targetValue = if (isSpinning && !reduceMotion) 18f else 0f,
        animationSpec = spring(dampingRatio = Spring.DampingRatioMediumBouncy),
        label = "wheelSpinIcon",
    )

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(theme.cornerRadius))
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, RoundedCornerShape(theme.cornerRadius))
            .padding(14.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        HolmHeaderAiFocusWrapper(
            onFocusHeader = onFocusHeader,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = model.title ?: "随机抽签",
                        style = MaterialTheme.typography.titleMedium,
                        color = theme.textPrimary,
                    )
                    Text(
                        text = "共 ${candidates.size} 个候选",
                        style = MaterialTheme.typography.labelSmall,
                        color = theme.textSecondary,
                    )
                }
                StampBadge(
                    text = if (model.style == PickerStyleKind.BLIND_BOX) "盲盒" else "转盘",
                    bg = tint.copy(alpha = 0.14f),
                    fg = tint,
                )
            }
        }

        if (model.style == PickerStyleKind.BLIND_BOX) {
            // Y-axis 3D card flip reveal for blind_box mode; degrades to fade when Reduce Motion is on.
            val currentRotation = if (reduceMotion) 0f else flipAnim.value
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .graphicsLayer {
                        rotationY = currentRotation
                        cameraDistance = 12f * density
                    }
                    .clip(RoundedCornerShape(12.dp))
                    .background(tint.copy(alpha = if (showRevealedFace) 0.15f else 0.08f))
                    .border(
                        width = if (showRevealedFace) 1.5.dp else 1.dp,
                        color = tint.copy(alpha = if (showRevealedFace) 0.62f else 0.25f),
                        shape = RoundedCornerShape(12.dp),
                    )
                    .semantics {
                        contentDescription = model.title ?: "随机盲盒"
                        stateDescription = when {
                            candidates.isEmpty() -> "暂无候选"
                            isSpinning -> "翻牌揭晓中"
                            showRevealedFace && picked != null -> "已抽中 ${picked!!.label}"
                            else -> "待抽取，共 ${candidates.size} 个候选"
                        }
                    }
                    .padding(horizontal = 16.dp, vertical = 22.dp),
                contentAlignment = Alignment.Center,
            ) {
                if (showRevealedFace && picked != null) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                        modifier = Modifier.graphicsLayer {
                            // Un-mirror back face after 180° Y-axis rotation.
                            scaleX = if (reduceMotion) 1f else -1f
                        },
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.AutoAwesome,
                            contentDescription = null,
                            tint = tint,
                            modifier = Modifier.size(18.dp),
                        )
                        Text(
                            text = picked!!.label,
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.Bold,
                            color = theme.textPrimary,
                            textAlign = TextAlign.Center,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                } else {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Outlined.Casino,
                            contentDescription = null,
                            tint = tint,
                        )
                        Text(
                            text = when {
                                candidates.isEmpty() -> "先添加候选选项"
                                isSpinning -> "翻牌揭晓中…"
                                else -> "点击下方翻开盲盒"
                            },
                            style = MaterialTheme.typography.titleMedium,
                            color = theme.textSecondary,
                            textAlign = TextAlign.Center,
                        )
                    }
                }
            }
        } else {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(12.dp))
                    .background(tint.copy(alpha = if (picked != null) 0.14f else 0.06f))
                    .border(1.dp, tint.copy(alpha = if (picked != null) 0.55f else 0.2f), RoundedCornerShape(12.dp))
                    .semantics {
                        contentDescription = model.title ?: "随机抽签"
                        stateDescription = stageLabel
                    }
                    .padding(horizontal = 16.dp, vertical = 22.dp),
                contentAlignment = Alignment.Center,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Outlined.AutoAwesome,
                        contentDescription = null,
                        tint = tint,
                        modifier = Modifier.rotate(wheelIconRotation),
                    )
                    Text(
                        text = stageLabel,
                        style = MaterialTheme.typography.titleLarge,
                        color = theme.textPrimary,
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Button(
                onClick = {
                    if (isSpinning || candidates.isEmpty()) return@Button
                    val winner = candidates[Random.nextInt(candidates.size)]
                    isSpinning = true
                    scope.launch {
                        if (model.style == PickerStyleKind.BLIND_BOX) {
                            sensory.play(HolmSensoryCue.FLIP, view)
                            if (reduceMotion) {
                                picked = winner
                                showRevealedFace = true
                                isSpinning = false
                                sensory.play(HolmSensoryCue.CHIME, view)
                                return@launch
                            }
                            if (showRevealedFace) {
                                flipAnim.animateTo(90f, tween(140))
                                showRevealedFace = false
                                flipAnim.snapTo(0f)
                            }
                            flipAnim.animateTo(90f, tween(210))
                            picked = winner
                            showRevealedFace = true
                            flipAnim.animateTo(180f, spring(dampingRatio = 0.72f, stiffness = 280f))
                            isSpinning = false
                            sensory.play(HolmSensoryCue.CHIME, view)
                        } else {
                            if (reduceMotion) {
                                picked = winner
                                isSpinning = false
                                sensory.play(HolmSensoryCue.CHIME, view)
                                return@launch
                            }
                            for (tick in 0 until 8) {
                                spinStep = tick
                                sensory.play(HolmSensoryCue.TICK, view)
                                delay(55L + tick * 18L)
                            }
                            picked = winner
                            isSpinning = false
                            sensory.play(HolmSensoryCue.CHIME, view)
                        }
                    }
                },
                enabled = !isPreviewMode && !isSpinning && candidates.isNotEmpty(),
                colors = ButtonDefaults.buttonColors(
                    containerColor = tint,
                    contentColor = if (isMono) theme.bgSurface else Color.White,
                ),
                modifier = Modifier
                    .weight(1f)
                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                    .semantics {
                        contentDescription = model.buttonLabel
                        stateDescription = if (isSpinning) "抽取中" else "共 ${candidates.size} 个候选"
                    },
            ) {
                Text(text = if (isSpinning) "抽取中…" else model.buttonLabel)
            }
            if (picked != null && onPick != null) {
                OutlinedButton(
                    onClick = { picked?.let(onPick) },
                    enabled = !isPreviewMode,
                    modifier = Modifier
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .semantics {
                            contentDescription = "记录抽中结果 ${picked!!.label}"
                        },
                ) {
                    Text(text = "记录")
                }
            }
        }
    }
}

// --- MediaGallery Composable ---

@Composable
fun HolmMediaGallery(
    model: MediaGalleryModel,
    isPreviewMode: Boolean = false,
    thumbnailLoader: (String) -> ImageBitmap? = { null },
    fullImageLoader: (String) -> ImageBitmap? = thumbnailLoader,
    onTapItem: (MediaGalleryItemModel) -> Unit = {},
    onAddPhoto: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
    title: String? = null,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val cols = model.clampedColumns
    var lightboxItem by remember { mutableStateOf<MediaGalleryItemModel?>(null) }

    lightboxItem?.let { selected ->
        val fullBmp = remember(selected.attachmentId) {
            selected.attachmentId?.let(fullImageLoader)
        }
        androidx.compose.ui.window.Dialog(onDismissRequest = { lightboxItem = null }) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(16.dp))
                    .background(theme.bgCard)
                    .padding(12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (fullBmp != null) {
                    androidx.compose.foundation.Image(
                        bitmap = fullBmp,
                        contentDescription = selected.caption ?: "本地照片",
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .fillMaxWidth()
                            .aspectRatio(4f / 3f)
                            .clip(RoundedCornerShape(10.dp)),
                    )
                }
                if (!selected.caption.isNullOrBlank()) {
                    Text(selected.caption, style = MaterialTheme.typography.titleMedium, color = theme.textPrimary)
                }
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                    androidx.compose.material3.TextButton(
                        onClick = { lightboxItem = null },
                        modifier = Modifier
                            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                            .semantics {
                                contentDescription = "关闭照片预览"
                            },
                    ) {
                        Text("关闭")
                    }
                }
            }
        }
    }

    if (model.items.isEmpty()) {
        Column(
            modifier = modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(theme.cornerRadius))
                .background(theme.bgCard)
                .border(theme.borderWidth, theme.border, RoundedCornerShape(theme.cornerRadius))
                .padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            HolmModuleAiHeaderRow(
                title = title?.takeIf { it.isNotBlank() } ?: "媒体画廊",
                onFocusHeader = onFocusHeader,
            )
            Icon(
                imageVector = Icons.Outlined.Photo,
                contentDescription = null,
                tint = theme.textSecondary,
                modifier = Modifier.size(28.dp),
            )
            Text(
                text = "还没有本地照片",
                style = MaterialTheme.typography.titleMedium,
                color = theme.textPrimary,
            )
            Text(
                text = "照片仅保存在当前设备，不会上传云端。",
                style = MaterialTheme.typography.bodyMedium,
                color = theme.textSecondary,
                textAlign = TextAlign.Center,
            )
            if (onAddPhoto != null && !isPreviewMode) {
                Spacer(modifier = Modifier.height(4.dp))
                Button(
                    onClick = onAddPhoto,
                    modifier = Modifier
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .semantics {
                            contentDescription = "添加本地照片"
                        },
                ) {
                    Text(text = "添加照片")
                }
            }
        }
        return
    }

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        HolmModuleAiHeaderRow(
            title = title?.takeIf { it.isNotBlank() } ?: "媒体画廊",
            onFocusHeader = onFocusHeader,
        )
        model.items.chunked(cols).forEach { rowItems ->
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                rowItems.forEach { item ->
                    val bitmap = remember(item.attachmentId) {
                        item.attachmentId?.let(thumbnailLoader)
                    }
                    Column(
                        modifier = Modifier
                            .weight(1f)
                            .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                            .clip(RoundedCornerShape(theme.cornerRadius))
                            .background(theme.bgCard)
                            .border(theme.borderWidth, theme.border, RoundedCornerShape(theme.cornerRadius))
                            .clickable(enabled = !isPreviewMode) {
                                if (bitmap != null) {
                                    lightboxItem = item
                                } else {
                                    onTapItem(item)
                                }
                            }
                            .semantics {
                                role = Role.Button
                                contentDescription = item.caption?.takeIf { it.isNotBlank() } ?: "本地照片"
                                stateDescription = when {
                                    bitmap != null -> item.dateLabel ?: "可放大查看"
                                    item.attachmentId == null -> "暂无图片"
                                    else -> "仅原设备可见"
                                }
                            },
                    ) {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .aspectRatio(4f / 3f)
                                .clip(RoundedCornerShape(topStart = theme.cornerRadius, topEnd = theme.cornerRadius))
                                .background(theme.bgSurface),
                            contentAlignment = Alignment.Center,
                        ) {
                            if (bitmap != null) {
                                androidx.compose.foundation.Image(
                                    bitmap = bitmap,
                                    contentDescription = item.caption ?: "本地照片",
                                    contentScale = ContentScale.Crop,
                                    modifier = Modifier.matchParentSize(),
                                )
                            } else {
                                Column(
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                    verticalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Icon(
                                        imageVector = Icons.Outlined.Photo,
                                        contentDescription = null,
                                        tint = theme.textSecondary,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Text(
                                        text = if (item.attachmentId == null) "暂无图片" else "仅原设备可见",
                                        fontSize = 10.sp,
                                        color = theme.textSecondary,
                                        maxLines = 1,
                                    )
                                }
                            }
                        }
                        if (!item.caption.isNullOrBlank() || !item.dateLabel.isNullOrBlank()) {
                            Column(modifier = Modifier.padding(8.dp)) {
                                if (!item.caption.isNullOrBlank()) {
                                    Text(
                                        text = item.caption,
                                        style = MaterialTheme.typography.labelLarge,
                                        color = theme.textPrimary,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                if (!item.dateLabel.isNullOrBlank()) {
                                    Text(
                                        text = item.dateLabel,
                                        fontSize = 10.sp,
                                        fontFamily = FontFamily.Monospace,
                                        color = theme.textSecondary,
                                        maxLines = 1,
                                    )
                                }
                            }
                        }
                    }
                }
                repeat(cols - rowItems.size) {
                    Spacer(modifier = Modifier.weight(1f))
                }
            }
        }
    }
}
