package app.holm.primitives

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.CutCornerShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.holm.theme.HolmPatternKind
import app.holm.theme.LocalHolmTheme
import app.holm.theme.ThemeDividerStyle
import app.holm.theme.ThemeElevationModel
import app.holm.theme.ThemeProgressStyle
import app.holm.theme.drawHolmPattern
import app.holm.ui.rememberHolmReducedMotion
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.sin

// ---------------------------------------------------------------------------
// 5 Macro Page Archetypes (IR v1.0)
// ---------------------------------------------------------------------------

enum class PageArchetype(val wireName: String) {
    HERO_COCKPIT("hero_cockpit"),
    EDITORIAL_MAGAZINE("editorial_magazine"),
    ARTIFACT_CARD("artifact_card"),
    JOURNEY_PATH("journey_path"),
    WORKBENCH_SPLIT("workbench_split"),
    ;

    companion object {
        fun fromWire(value: String?): PageArchetype =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: HERO_COCKPIT
    }
}

// ---------------------------------------------------------------------------
// Orthogonal NodeStyle (surface, emphasis, shape, span, rowSpan, pattern, motion)
// ---------------------------------------------------------------------------

enum class NodeSurface(val wireName: String) {
    INHERIT("inherit"),
    CARD("card"),
    TINTED("tinted"),
    TRANSLUCENT("translucent"),
    OUTLINED("outlined"),
    INVERTED("inverted"),
    ;

    companion object {
        fun fromWire(value: String?): NodeSurface =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: INHERIT
    }
}

enum class NodeEmphasis(val wireName: String) {
    SUBTLE("subtle"),
    DEFAULT("default"),
    ELEVATED("elevated"),
    HERO("hero"),
    ;

    companion object {
        fun fromWire(value: String?): NodeEmphasis =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: DEFAULT
    }
}

enum class NodeShape(val wireName: String) {
    THEME_DEFAULT("theme_default"),
    SHARP("sharp"),
    ROUNDED("rounded"),
    PILL("pill"),
    CHAMFER("chamfer"),
    ;

    companion object {
        fun fromWire(value: String?): NodeShape =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: THEME_DEFAULT
    }
}

enum class NodeSpan(val wireName: String) {
    ONE("1"),
    TWO("2"),
    FULL("full"),
    ;

    companion object {
        fun fromWire(value: String?): NodeSpan =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: ONE
    }
}

enum class NodeMotion(val wireName: String) {
    NONE("none"),
    SPRING("spring"),
    FLOAT("float"),
    PULSE("pulse"),
    ;

    companion object {
        fun fromWire(value: String?): NodeMotion =
            entries.firstOrNull { it.wireName.equals(value, ignoreCase = true) } ?: NONE
    }
}

@Immutable
data class NodeStyleSpec(
    val surface: NodeSurface = NodeSurface.INHERIT,
    val emphasis: NodeEmphasis = NodeEmphasis.DEFAULT,
    val shape: NodeShape = NodeShape.THEME_DEFAULT,
    val span: NodeSpan = NodeSpan.ONE,
    val rowSpan: Int = 1,
    val pattern: HolmPatternKind = HolmPatternKind.NONE,
    val motion: NodeMotion = NodeMotion.NONE,
)

fun resolveNodeShape(shape: NodeShape, themeRadius: Dp): Shape = when (shape) {
    NodeShape.THEME_DEFAULT -> RoundedCornerShape(themeRadius)
    NodeShape.SHARP -> RoundedCornerShape(2.dp)
    NodeShape.ROUNDED -> RoundedCornerShape(16.dp)
    NodeShape.PILL -> RoundedCornerShape(999.dp)
    NodeShape.CHAMFER -> CutCornerShape(10.dp)
}

@Composable
fun Modifier.applyHolmNodeStyle(style: NodeStyleSpec?): Modifier {
    if (style == null) return this
    val theme = LocalHolmTheme.current
    val reduceMotion = rememberHolmReducedMotion()
    val density = LocalDensity.current
    val shape = resolveNodeShape(style.shape, theme.cornerRadius)

    val bg = when (style.surface) {
        NodeSurface.INHERIT -> Color.Transparent
        NodeSurface.CARD -> theme.bgCard
        NodeSurface.TINTED -> theme.accent.copy(alpha = if (theme.isDark) 0.16f else 0.10f)
        NodeSurface.TRANSLUCENT -> theme.bgCard.copy(alpha = 0.72f)
        NodeSurface.OUTLINED -> Color.Transparent
        NodeSurface.INVERTED -> theme.textPrimary
    }
    val borderColor = when (style.surface) {
        NodeSurface.OUTLINED -> theme.border
        NodeSurface.CARD, NodeSurface.TINTED, NodeSurface.TRANSLUCENT ->
            if (style.emphasis == NodeEmphasis.HERO) theme.accent.copy(alpha = 0.55f) else theme.border
        else -> Color.Transparent
    }
    val borderW = if (borderColor == Color.Transparent) 0.dp else {
        if (style.emphasis == NodeEmphasis.HERO) maxOf(theme.borderWidth, 1.5.dp) else theme.borderWidth
    }

    val motionModifier = when {
        reduceMotion || style.motion == NodeMotion.NONE -> Modifier
        style.motion == NodeMotion.FLOAT -> {
            val inf = rememberInfiniteTransition(label = "holm_float")
            val phase by inf.animateFloat(
                initialValue = 0f,
                targetValue = (Math.PI * 2.0).toFloat(),
                animationSpec = infiniteRepeatable(tween(3200, easing = LinearEasing), RepeatMode.Restart),
                label = "float_phase",
            )
            val ampPx = with(density) { 2.5.dp.toPx() }
            Modifier.graphicsLayer { translationY = sin(phase) * ampPx }
        }
        style.motion == NodeMotion.PULSE -> {
            val inf = rememberInfiniteTransition(label = "holm_pulse")
            val scale by inf.animateFloat(
                initialValue = 0.985f,
                targetValue = 1.015f,
                animationSpec = infiniteRepeatable(tween(1800), RepeatMode.Reverse),
                label = "pulse_scale",
            )
            Modifier.graphicsLayer {
                scaleX = scale
                scaleY = scale
            }
        }
        style.motion == NodeMotion.SPRING -> {
            val anim by androidx.compose.animation.core.animateFloatAsState(
                targetValue = 1f,
                animationSpec = spring(stiffness = Spring.StiffnessMediumLow, dampingRatio = Spring.DampingRatioMediumBouncy),
                label = "spring_in",
            )
            Modifier.graphicsLayer {
                scaleX = anim
                scaleY = anim
            }
        }
        else -> Modifier
    }

    val elevationModifier = when {
        style.emphasis == NodeEmphasis.SUBTLE -> Modifier.alpha(0.9f)
        theme.elevationModel == ThemeElevationModel.HARD_OFFSET && style.surface == NodeSurface.CARD -> {
            val offsetPx = with(density) { max(theme.hardShadowOffset.value, 3f).dp.toPx() }
            Modifier.drawBehind {
                drawRoundRect(
                    color = theme.border,
                    topLeft = Offset(offsetPx, offsetPx),
                    size = size,
                    cornerRadius = CornerRadius(theme.cornerRadius.toPx(), theme.cornerRadius.toPx()),
                )
            }
        }
        theme.elevationModel == ThemeElevationModel.SOFT_SHADOW &&
            (style.emphasis == NodeEmphasis.ELEVATED || style.emphasis == NodeEmphasis.HERO) -> {
            Modifier.shadow(elevation = if (style.emphasis == NodeEmphasis.HERO) 8.dp else 4.dp, shape = shape)
        }
        else -> Modifier
    }

    return this
        .then(motionModifier)
        .then(elevationModifier)
        .clip(shape)
        .background(bg)
        .then(
            if (style.pattern != HolmPatternKind.NONE) {
                Modifier.drawBehind { drawHolmPattern(style.pattern, theme.textSecondary) }
            } else {
                Modifier
            },
        )
        .then(
            if (borderW > 0.dp) Modifier.border(borderW, borderColor, shape) else Modifier,
        )
}

// ---------------------------------------------------------------------------
// Morphological ProgressBar & Divider (4 theme morphology tokens)
// ---------------------------------------------------------------------------

@Composable
fun HolmMorphProgressBar(
    progress: Float,
    color: Color,
    modifier: Modifier = Modifier,
    height: Dp = 8.dp,
) {
    val theme = LocalHolmTheme.current
    val clamped = progress.coerceIn(0f, 1f)
    val trackColor = theme.border.copy(alpha = if (theme.isDark) 0.45f else 0.55f)
    val style = theme.progressStyle

    val pct = (clamped * 100f).toInt()
    Canvas(
        modifier = modifier
            .fillMaxWidth()
            .height(height)
            .semantics {
                contentDescription = "Progress"
                stateDescription = "$pct%"
            },
    ) {
        val h = size.height
        val w = size.width
        when (style) {
            ThemeProgressStyle.BAR_SHARP -> {
                drawRect(trackColor, Offset.Zero, size)
                drawRect(color, Offset.Zero, Size(w * clamped, h))
            }
            ThemeProgressStyle.SEGMENTED -> {
                val segments = 12
                val gap = 3.dp.toPx()
                val segW = ((w - gap * (segments - 1)) / segments).coerceAtLeast(1.dp.toPx())
                val filled = (clamped * segments).toInt()
                for (i in 0 until segments) {
                    val x = i * (segW + gap)
                    drawRoundRect(
                        color = if (i < filled) color else trackColor,
                        topLeft = Offset(x, 0f),
                        size = Size(segW, h),
                        cornerRadius = CornerRadius(1.5.dp.toPx(), 1.5.dp.toPx()),
                    )
                }
            }
            ThemeProgressStyle.TICKS -> {
                val count = 20
                val step = w / count
                val tickW = 2.dp.toPx()
                for (i in 0 until count) {
                    val x = i * step + step * 0.5f
                    val active = (i + 1).toFloat() / count <= clamped + 0.001f
                    drawLine(
                        color = if (active) color else trackColor,
                        start = Offset(x, if (active) 0f else h * 0.25f),
                        end = Offset(x, if (active) h else h * 0.75f),
                        strokeWidth = tickW,
                        cap = StrokeCap.Round,
                    )
                }
            }
            ThemeProgressStyle.INK_BRUSH -> {
                drawLine(
                    color = trackColor,
                    start = Offset(0f, h * 0.5f),
                    end = Offset(w, h * 0.5f),
                    strokeWidth = h * 0.35f,
                    cap = StrokeCap.Round,
                )
                drawLine(
                    color = color,
                    start = Offset(0f, h * 0.5f),
                    end = Offset(w * clamped, h * 0.5f),
                    strokeWidth = h * 0.72f,
                    cap = StrokeCap.Round,
                )
                drawLine(
                    color = color.copy(alpha = 0.45f),
                    start = Offset(0f, h * 0.62f),
                    end = Offset(w * clamped * 0.92f, h * 0.56f),
                    strokeWidth = h * 0.25f,
                    cap = StrokeCap.Round,
                )
            }
            else -> {
                val r = h * 0.5f
                drawRoundRect(trackColor, Offset.Zero, size, CornerRadius(r, r))
                if (clamped > 0f) {
                    drawRoundRect(color, Offset.Zero, Size(w * clamped, h), CornerRadius(r, r))
                }
            }
        }
    }
}

@Composable
fun HolmMorphDivider(
    modifier: Modifier = Modifier,
    color: Color = LocalHolmTheme.current.border,
) {
    val style = LocalHolmTheme.current.dividerStyle
    when (style) {
        ThemeDividerStyle.SPACER -> Spacer(modifier = modifier.fillMaxWidth().height(10.dp))
        ThemeDividerStyle.DOUBLE_RULE -> Canvas(
            modifier = modifier
                .fillMaxWidth()
                .height(6.dp),
        ) {
            val stroke = 1.dp.toPx()
            drawLine(color, Offset(0f, 1.dp.toPx()), Offset(size.width, 1.dp.toPx()), stroke)
            drawLine(color, Offset(0f, 5.dp.toPx()), Offset(size.width, 5.dp.toPx()), stroke)
        }
        ThemeDividerStyle.DASHED -> Canvas(
            modifier = modifier
                .fillMaxWidth()
                .height(2.dp),
        ) {
            val dash = PathEffect.dashPathEffect(floatArrayOf(6.dp.toPx(), 4.dp.toPx()))
            drawLine(color, Offset(0f, size.height * 0.5f), Offset(size.width, size.height * 0.5f), 1.dp.toPx(), pathEffect = dash)
        }
        ThemeDividerStyle.DOTTED -> Canvas(
            modifier = modifier
                .fillMaxWidth()
                .height(2.dp),
        ) {
            val dash = PathEffect.dashPathEffect(floatArrayOf(2.dp.toPx(), 4.dp.toPx()))
            drawLine(
                color = color,
                start = Offset(0f, size.height * 0.5f),
                end = Offset(size.width, size.height * 0.5f),
                strokeWidth = 1.4.dp.toPx(),
                cap = StrokeCap.Round,
                pathEffect = dash,
            )
        }
        else -> Canvas(
            modifier = modifier
                .fillMaxWidth()
                .height(1.dp),
        ) {
            drawLine(color, Offset(0f, size.height * 0.5f), Offset(size.width, size.height * 0.5f), 0.8.dp.toPx())
        }
    }
}

// ---------------------------------------------------------------------------
// Archetype Page Container
// ---------------------------------------------------------------------------

@Composable
fun HolmArchetypeLayout(
    archetype: PageArchetype,
    title: String?,
    subtitle: String?,
    modifier: Modifier = Modifier,
    content: @Composable (isWide: Boolean) -> Unit,
) {
    val theme = LocalHolmTheme.current
    BoxWithConstraints(modifier = modifier.fillMaxWidth()) {
        val isWide = maxWidth >= 600.dp
        val outerPadding = when (archetype) {
            PageArchetype.EDITORIAL_MAGAZINE -> if (isWide) 28.dp else 18.dp
            PageArchetype.ARTIFACT_CARD -> if (isWide) 24.dp else 14.dp
            else -> theme.cardPadding
        }
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = outerPadding, vertical = 10.dp),
            horizontalAlignment = if (archetype == PageArchetype.ARTIFACT_CARD || archetype == PageArchetype.EDITORIAL_MAGAZINE) {
                Alignment.CenterHorizontally
            } else {
                Alignment.Start
            },
            verticalArrangement = Arrangement.spacedBy(theme.sectionSpacing),
        ) {
            if (!title.isNullOrBlank() || !subtitle.isNullOrBlank()) {
                val maxHeaderW = when (archetype) {
                    PageArchetype.EDITORIAL_MAGAZINE -> 720.dp
                    PageArchetype.ARTIFACT_CARD -> 640.dp
                    else -> Dp.Unspecified
                }
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .then(if (maxHeaderW != Dp.Unspecified) Modifier.widthIn(max = maxHeaderW) else Modifier),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (!title.isNullOrBlank()) {
                        Text(
                            text = title,
                            style = when (archetype) {
                                PageArchetype.EDITORIAL_MAGAZINE -> MaterialTheme.typography.headlineMedium.copy(
                                    fontFamily = theme.titleFontFamily,
                                )
                                else -> MaterialTheme.typography.titleLarge.copy(
                                    fontFamily = theme.titleFontFamily,
                                )
                            },
                            color = theme.textPrimary,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.semantics { heading() },
                        )
                    }
                    if (!subtitle.isNullOrBlank()) {
                        Text(
                            text = subtitle,
                            style = MaterialTheme.typography.bodyMedium,
                            color = theme.textSecondary,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    if (archetype == PageArchetype.EDITORIAL_MAGAZINE) {
                        HolmMorphDivider(modifier = Modifier.padding(top = 6.dp))
                    }
                }
            }

            when (archetype) {
                PageArchetype.JOURNEY_PATH -> {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            modifier = Modifier.padding(top = 6.dp),
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(10.dp)
                                    .clip(CircleShape)
                                    .background(theme.accent),
                            )
                            Box(
                                modifier = Modifier
                                    .width(2.dp)
                                    .height(52.dp)
                                    .background(theme.border),
                            )
                        }
                        Column(modifier = Modifier.weight(1f)) {
                            content(isWide)
                        }
                    }
                }
                PageArchetype.ARTIFACT_CARD -> {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .widthIn(max = 640.dp),
                    ) {
                        content(isWide)
                    }
                }
                PageArchetype.EDITORIAL_MAGAZINE -> {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .widthIn(max = 720.dp),
                    ) {
                        content(isWide)
                    }
                }
                else -> {
                    Box(modifier = Modifier.fillMaxWidth()) {
                        content(isWide)
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// LayoutFrame (bento_grid | tabs | carousel)
// ---------------------------------------------------------------------------

@Immutable
data class FrameTabItem(
    val id: String,
    val label: String,
)

@Composable
fun HolmLayoutFrame(
    frameKind: String,
    columns: Int,
    tabs: List<FrameTabItem>,
    childCount: Int,
    modifier: Modifier = Modifier,
    spans: List<NodeSpan> = emptyList(),
    renderChild: @Composable (index: Int, childModifier: Modifier) -> Unit,
) {
    val theme = LocalHolmTheme.current
    val normalized = frameKind.lowercase()

    when (normalized) {
        "tabs" -> {
            var activeIdx by remember(childCount) { mutableIntStateOf(0) }
            val safeActive = activeIdx.coerceIn(0, (childCount - 1).coerceAtLeast(0))
            Column(
                modifier = modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    val tabCount = maxOf(tabs.size, childCount)
                    for (i in 0 until tabCount) {
                        val label = tabs.getOrNull(i)?.label ?: "${i + 1}"
                        val selected = i == safeActive
                        val pill = RoundedCornerShape(999.dp)
                        Box(
                            modifier = Modifier
                                .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                .clip(pill)
                                .background(if (selected) theme.accent else theme.bgCard)
                                .border(
                                    width = theme.borderWidth,
                                    color = if (selected) theme.accent else theme.border,
                                    shape = pill,
                                )
                                .clickable { activeIdx = i }
                                .semantics {
                                    role = Role.Tab
                                    this.selected = selected
                                    contentDescription = label
                                    stateDescription = if (selected) "Selected tab" else "Tab ${i + 1} of $tabCount"
                                }
                                .padding(horizontal = 14.dp, vertical = 7.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                text = label,
                                style = MaterialTheme.typography.labelLarge,
                                color = if (selected) theme.accentFg else theme.textSecondary,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
                if (childCount > 0) {
                    renderChild(safeActive, Modifier.fillMaxWidth())
                }
            }
        }
        "carousel" -> {
            Row(
                modifier = modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                for (i in 0 until childCount) {
                    renderChild(i, Modifier.width(264.dp))
                }
            }
        }
        "bento_grid" -> {
            BoxWithConstraints(modifier = modifier.fillMaxWidth()) {
                val effectiveCols = when {
                    maxWidth < 360.dp -> 1
                    maxWidth < 600.dp -> columns.coerceIn(1, 2)
                    else -> columns.coerceIn(2, 4)
                }
                val spacing = 10.dp
                Column(verticalArrangement = Arrangement.spacedBy(spacing)) {
                    if (effectiveCols == 1) {
                        for (i in 0 until childCount) {
                            renderChild(i, Modifier.fillMaxWidth())
                        }
                    } else {
                        var cursor = 0
                        while (cursor < childCount) {
                            val firstSpan = spans.getOrNull(cursor) ?: NodeSpan.ONE
                            if (firstSpan == NodeSpan.FULL) {
                                renderChild(cursor, Modifier.fillMaxWidth())
                                cursor += 1
                            } else {
                                val take = minOf(effectiveCols, childCount - cursor)
                                val rowCount = ceil(take.toDouble() / effectiveCols).toInt().coerceAtLeast(1)
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(spacing),
                                ) {
                                    var colUsed = 0
                                    for (j in 0 until take) {
                                        val idx = cursor + j
                                        val sp = spans.getOrNull(idx) ?: NodeSpan.ONE
                                        val weight = if (sp == NodeSpan.TWO && colUsed + 2 <= effectiveCols) 2f else 1f
                                        if (colUsed + weight.toInt() > effectiveCols) break
                                        renderChild(idx, Modifier.weight(weight))
                                        colUsed += weight.toInt()
                                    }
                                    while (colUsed < effectiveCols && rowCount >= 1) {
                                        Spacer(modifier = Modifier.weight(1f))
                                        colUsed += 1
                                    }
                                }
                                cursor += take
                            }
                        }
                    }
                }
            }
        }
        else -> {
            Column(
                modifier = modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(theme.sectionSpacing),
            ) {
                for (i in 0 until childCount) {
                    renderChild(i, Modifier.fillMaxWidth())
                }
            }
        }
    }
}
