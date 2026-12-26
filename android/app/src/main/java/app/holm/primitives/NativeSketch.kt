package app.holm.primitives

import android.graphics.Bitmap
import android.graphics.Canvas as AndroidCanvas
import android.graphics.Paint
import android.graphics.Path as AndroidPath
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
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
import androidx.compose.ui.unit.dp
import app.holm.media.LocalMediaProcessor
import app.holm.media.PreparedSketchMedia
import app.holm.theme.LocalHolmTheme

@Immutable
data class SketchStroke(
    val points: List<Offset>,
    val colorArgb: Int,
    val widthDp: Float,
    val isEraser: Boolean = false,
)

private val SKETCH_INK_PALETTE = listOf(
    Color(0xFF1E293B),
    Color(0xFFDC2626),
    Color(0xFF2563EB),
    Color(0xFF059669),
    Color(0xFFD97706),
    Color(0xFF7C3AED),
)

private val SKETCH_INK_NAMES_EN = listOf("Slate", "Red", "Blue", "Green", "Amber", "Violet")
private val SKETCH_INK_NAMES_ZH = listOf("墨灰", "朱红", "钴蓝", "松绿", "琥珀", "紫藤")
private val SKETCH_WIDTH_NAMES_EN = listOf("Fine", "Medium", "Bold")
private val SKETCH_WIDTH_NAMES_ZH = listOf("细", "中", "粗")

private val SKETCH_WIDTHS_DP = listOf(2.5f, 5f, 10f)

object NativeSketchExporter {
    /**
     * Rasterizes strokes into a transparent ARGB_8888 bitmap and encodes:
     * 1) metadata-free transparent PNG main bytes,
     * 2) white-backed JPEG thumbnail (<= 320px, <= 122_880 B).
     * Every allocated Bitmap is recycled inside nested `try/finally` blocks.
     */
    fun export(
        strokes: List<SketchStroke>,
        widthPx: Int,
        heightPx: Int,
        density: Float,
    ): PreparedSketchMedia {
        val safeW = widthPx.coerceIn(64, 1920)
        val safeH = heightPx.coerceIn(64, 1920)
        val bitmap = Bitmap.createBitmap(safeW, safeH, Bitmap.Config.ARGB_8888)
        return try {
            val canvas = AndroidCanvas(bitmap)
            strokes.forEach { stroke ->
                if (stroke.points.isEmpty()) return@forEach
                val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.STROKE
                    strokeCap = Paint.Cap.ROUND
                    strokeJoin = Paint.Join.ROUND
                    strokeWidth = (stroke.widthDp * density).coerceAtLeast(1f)
                    if (stroke.isEraser) {
                        xfermode = PorterDuffXfermode(PorterDuff.Mode.CLEAR)
                    } else {
                        color = stroke.colorArgb
                    }
                }
                val path = AndroidPath()
                stroke.points.forEachIndexed { idx, pt ->
                    if (idx == 0) path.moveTo(pt.x, pt.y) else path.lineTo(pt.x, pt.y)
                }
                if (stroke.points.size == 1) {
                    canvas.drawPoint(stroke.points[0].x, stroke.points[0].y, paint)
                } else {
                    canvas.drawPath(path, paint)
                }
            }
            LocalMediaProcessor.prepareTransparentSketch(bitmap)
        } finally {
            bitmap.recycle()
        }
    }
}

@Composable
fun HolmNativeSketch(
    modifier: Modifier = Modifier,
    title: String? = null,
    baseAttachmentId: String? = null,
    isEnglish: Boolean = false,
    fullImageLoader: (String) -> ImageBitmap? = { null },
    onSaveSketch: ((PreparedSketchMedia) -> Unit)? = null,
    onFocusHeader: (() -> Unit)? = null,
) {
    val theme = LocalHolmTheme.current
    val density = LocalDensity.current
    val shape = RoundedCornerShape(theme.cornerRadius)
    val canvasShape = RoundedCornerShape(12.dp)

    val strokes = remember { mutableStateListOf<SketchStroke>() }
    var currentPoints by remember { mutableStateOf<List<Offset>>(emptyList()) }
    var selectedColor by remember { mutableStateOf(SKETCH_INK_PALETTE.first()) }
    var selectedWidthIdx by remember { mutableIntStateOf(1) }
    var isEraser by remember { mutableStateOf(false) }
    var savedNotice by remember { mutableStateOf(false) }
    var lastCanvasW by remember { mutableIntStateOf(0) }
    var lastCanvasH by remember { mutableIntStateOf(0) }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(theme.bgCard)
            .border(theme.borderWidth, theme.border, shape)
            .padding(theme.cardPadding),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (!title.isNullOrBlank()) {
            HolmHeaderAiFocusWrapper(
                onFocusHeader = onFocusHeader,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleMedium,
                    color = theme.textPrimary,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.semantics { heading() },
                )
            }
        }

        val canvasTitle = title?.takeIf { it.isNotBlank() } ?: if (isEnglish) "Sketch canvas" else "手绘画布"
        val canvasStateText = if (isEnglish) {
            val tool = if (isEraser) "Eraser" else "Pen"
            "${strokes.size} strokes, tool: $tool, width: ${SKETCH_WIDTH_NAMES_EN.getOrElse(selectedWidthIdx) { "Medium" }}"
        } else {
            val tool = if (isEraser) "橡皮" else "画笔"
            "${strokes.size} 笔，当前工具：$tool，粗细：${SKETCH_WIDTH_NAMES_ZH.getOrElse(selectedWidthIdx) { "中" }}"
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(220.dp)
                .clip(canvasShape)
                .background(Color.White)
                .border(1.dp, theme.border, canvasShape)
                .semantics {
                    contentDescription = canvasTitle
                    stateDescription = canvasStateText
                }
                .pointerInput(selectedColor, selectedWidthIdx, isEraser) {
                    detectDragGestures(
                        onDragStart = { start ->
                            lastCanvasW = size.width
                            lastCanvasH = size.height
                            savedNotice = false
                            currentPoints = listOf(start)
                        },
                        onDrag = { change, _ ->
                            change.consume()
                            currentPoints = currentPoints + change.position
                        },
                        onDragEnd = {
                            if (currentPoints.isNotEmpty()) {
                                strokes.add(
                                    SketchStroke(
                                        points = currentPoints,
                                        colorArgb = selectedColor.toArgb(),
                                        widthDp = SKETCH_WIDTHS_DP[selectedWidthIdx],
                                        isEraser = isEraser,
                                    ),
                                )
                            }
                            currentPoints = emptyList()
                        },
                    )
                },
        ) {
            val baseBmp = baseAttachmentId?.let(fullImageLoader)
            if (baseBmp != null) {
                Image(
                    bitmap = baseBmp,
                    contentDescription = null,
                    contentScale = ContentScale.Fit,
                    modifier = Modifier.fillMaxSize(),
                )
            }

            Canvas(modifier = Modifier.fillMaxSize()) {
                fun drawStroke(stroke: SketchStroke) {
                    if (stroke.points.isEmpty()) return
                    val path = Path().apply {
                        stroke.points.forEachIndexed { idx, pt ->
                            if (idx == 0) moveTo(pt.x, pt.y) else lineTo(pt.x, pt.y)
                        }
                    }
                    val drawColor = if (stroke.isEraser) Color.White else Color(stroke.colorArgb)
                    drawPath(
                        path = path,
                        color = drawColor,
                        style = Stroke(
                            width = stroke.widthDp.dp.toPx(),
                            cap = StrokeCap.Round,
                            join = StrokeJoin.Round,
                        ),
                    )
                }
                strokes.forEach(::drawStroke)
                if (currentPoints.isNotEmpty()) {
                    drawStroke(
                        SketchStroke(
                            points = currentPoints,
                            colorArgb = selectedColor.toArgb(),
                            widthDp = SKETCH_WIDTHS_DP[selectedWidthIdx],
                            isEraser = isEraser,
                        ),
                    )
                }
            }
        }

        // Ink colors + stroke width selector (48dp touch targets inside horizontal scroll)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            SKETCH_INK_PALETTE.forEachIndexed { idx, ink ->
                val active = !isEraser && selectedColor == ink
                val colorName = if (isEnglish) {
                    SKETCH_INK_NAMES_EN.getOrElse(idx) { "Color ${idx + 1}" }
                } else {
                    SKETCH_INK_NAMES_ZH.getOrElse(idx) { "颜色 ${idx + 1}" }
                }
                Box(
                    modifier = Modifier
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .clip(CircleShape)
                        .clickable {
                            isEraser = false
                            selectedColor = ink
                        }
                        .semantics {
                            role = Role.RadioButton
                            selected = active
                            contentDescription = if (isEnglish) "$colorName ink" else "${colorName}画笔"
                            stateDescription = if (active) {
                                if (isEnglish) "Selected" else "已选中"
                            } else {
                                if (isEnglish) "Not selected" else "未选中"
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        modifier = Modifier
                            .size(22.dp)
                            .clip(CircleShape)
                            .background(ink)
                            .border(
                                width = if (active) 2.5.dp else 0.8.dp,
                                color = if (active) theme.accent else theme.border,
                                shape = CircleShape,
                            ),
                    )
                }
            }
            Box(
                modifier = Modifier
                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                    .clip(RoundedCornerShape(6.dp))
                    .clickable { isEraser = !isEraser }
                    .semantics {
                        role = Role.Button
                        selected = isEraser
                        contentDescription = if (isEnglish) "Eraser" else "橡皮"
                        stateDescription = if (isEraser) {
                            if (isEnglish) "Active" else "已启用"
                        } else {
                            if (isEnglish) "Off" else "未启用"
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    modifier = Modifier
                        .clip(RoundedCornerShape(6.dp))
                        .background(if (isEraser) theme.accent.copy(alpha = 0.16f) else theme.bgSurface)
                        .border(0.8.dp, if (isEraser) theme.accent else theme.border, RoundedCornerShape(6.dp))
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                ) {
                    Text(
                        text = if (isEnglish) "Erase" else "橡皮",
                        style = MaterialTheme.typography.labelSmall,
                        color = if (isEraser) theme.accent else theme.textSecondary,
                    )
                }
            }

            SKETCH_WIDTHS_DP.forEachIndexed { idx, wDp ->
                val active = idx == selectedWidthIdx
                val widthName = if (isEnglish) {
                    SKETCH_WIDTH_NAMES_EN.getOrElse(idx) { "${wDp}dp" }
                } else {
                    SKETCH_WIDTH_NAMES_ZH.getOrElse(idx) { "${wDp}dp" }
                }
                Box(
                    modifier = Modifier
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .clip(CircleShape)
                        .background(if (active) theme.accent.copy(alpha = 0.14f) else Color.Transparent)
                        .clickable { selectedWidthIdx = idx }
                        .semantics {
                            role = Role.RadioButton
                            selected = active
                            contentDescription = if (isEnglish) "$widthName stroke" else "${widthName}笔锋"
                            stateDescription = if (active) {
                                if (isEnglish) "Selected" else "已选中"
                            } else {
                                if (isEnglish) "Not selected" else "未选中"
                            }
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        modifier = Modifier
                            .size(wDp.dp.coerceIn(4.dp, 12.dp))
                            .clip(CircleShape)
                            .background(theme.textPrimary),
                    )
                }
            }
        }

        // Actions: undo / clear / save
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedButton(
                onClick = { if (strokes.isNotEmpty()) strokes.removeAt(strokes.lastIndex) },
                enabled = strokes.isNotEmpty(),
                modifier = Modifier
                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                    .semantics {
                        contentDescription = if (isEnglish) "Undo last stroke" else "撤销上一笔"
                        stateDescription = if (strokes.isNotEmpty()) {
                            if (isEnglish) "${strokes.size} strokes available" else "共 ${strokes.size} 笔"
                        } else {
                            if (isEnglish) "Nothing to undo" else "暂无笔画"
                        }
                    },
            ) {
                Text(if (isEnglish) "Undo" else "撤销")
            }
            OutlinedButton(
                onClick = { strokes.clear() },
                enabled = strokes.isNotEmpty(),
                modifier = Modifier
                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                    .semantics {
                        contentDescription = if (isEnglish) "Clear sketch" else "清空手绘"
                    },
            ) {
                Text(if (isEnglish) "Clear" else "清空")
            }
            Button(
                onClick = {
                    val w = if (lastCanvasW > 0) lastCanvasW else with(density) { 320.dp.roundToPx() }
                    val h = if (lastCanvasH > 0) lastCanvasH else with(density) { 220.dp.roundToPx() }
                    val media = NativeSketchExporter.export(strokes.toList(), w, h, density.density)
                    savedNotice = true
                    onSaveSketch?.invoke(media)
                },
                enabled = strokes.isNotEmpty(),
                modifier = Modifier
                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                    .semantics {
                        contentDescription = if (isEnglish) "Save sketch locally" else "保存手绘到本地"
                    },
            ) {
                Text(if (isEnglish) "Save" else "保存")
            }
        }

        if (savedNotice) {
            Text(
                text = if (isEnglish) "Sketch saved locally" else "手绘已保存至本地",
                style = MaterialTheme.typography.labelSmall,
                color = theme.positive,
            )
        }
    }
}
