package app.holm.media

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import app.holm.core.HolmAndroidEngine
import app.holm.theme.HolmThemeCatalog
import app.holm.theme.LocalHolmTheme
import app.holm.theme.ThemeStyle
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.charset.StandardCharsets
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Generated local cover payload ready for `HolmAndroidEngine.saveCoverAttachment`.
 *
 * Guarantees:
 * - [mainPngBytes] is a clean PNG with `eXIf`, `tEXt`, `iTXt`, and `zTXt` chunks stripped.
 * - [thumbJpegBytes] is a white-background JPEG (`<= 320px` long edge, `<= 122_880 B`).
 */
data class GeneratedCoverResult(
    val mainPngBytes: ByteArray,
    val thumbJpegBytes: ByteArray,
    val width: Int,
    val height: Int,
    val seedHex: String,
    val tierUsed: CoverGenerationTier,
)

enum class CoverGenerationTier {
    PROCEDURAL_OFFLINE,
    MODEL_HUB_OPTIONAL,
}

/**
 * Explicit confirmation request for optional Tier 2 Model Hub image generation.
 *
 * Privacy invariant: [sanitizedPrompt] MUST only combine island title, theme label,
 * and optional user-typed visual keywords — NEVER any personal record contents.
 */
data class Tier2ImageGenRequest(
    val islandId: String,
    val islandTitle: String,
    val themeStyle: ThemeStyle,
    val visualKeywords: String,
    val sanitizedPrompt: String,
)

/**
 * Offline-first deterministic procedural cover generator (Android Tier 3 default)
 * plus optional privacy-gated Tier 2 confirmation helper.
 */
object LocalVisualGenerator {
    const val DEFAULT_WIDTH = 960
    const val DEFAULT_HEIGHT = 540
    const val MAX_THUMB_EDGE = 320

    private val PNG_SIGNATURE = byteArrayOf(
        0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
    )
    private val STRIPPED_PNG_CHUNKS = setOf("eXIf", "tEXt", "iTXt", "zTXt")

    /**
     * Deterministic FNV-1a 64-bit hash seed from `(title, themeStyle, accentHex, iconName)`.
     */
    fun computeSeed(
        title: String,
        themeStyle: ThemeStyle,
        accentHex: String?,
        iconName: String,
    ): Long {
        val raw = "${title.trim()}|${themeStyle.wireName}|${accentHex.orEmpty().trim().lowercase()}|${iconName.trim().lowercase()}"
        val bytes = raw.toByteArray(StandardCharsets.UTF_8)
        var hash = -0x340d631b7bdddcdbL // 0xcbf29ce484222325
        for (b in bytes) {
            hash = hash xor (b.toLong() and 0xFFL)
            hash *= 0x100000001b3L
        }
        return hash
    }

    /**
     * Builds a sanitized Tier 2 visual prompt containing ONLY title, theme name, and user visual
     * keywords. Never accepts or embeds island records.
     */
    fun buildSanitizedTier2Prompt(
        islandTitle: String,
        themeStyle: ThemeStyle,
        visualKeywords: String,
        isChinese: Boolean = true,
    ): String {
        val cleanTitle = islandTitle.trim().take(48)
        val cleanKeywords = visualKeywords.trim().replace(Regex("\\s+"), " ").take(120)
        val styleLabel = themeStyle.wireName.replace('_', ' ')
        return buildString {
            if (isChinese) {
                append("极简几何艺术封面，主题「$cleanTitle」，风格 $styleLabel，柔和留白，无文字")
            } else {
                append("Minimalist geometric editorial cover for \"$cleanTitle\", $styleLabel aesthetic, soft negative space, no text")
            }
            if (cleanKeywords.isNotEmpty()) {
                append(", ")
                append(cleanKeywords)
            }
        }
    }

    /**
     * Synthesizes a deterministic, metadata-free PNG cover plus white-background JPEG thumbnail
     * completely offline using pure Android Canvas primitives.
     */
    fun generateProceduralCover(
        title: String,
        themeStyle: ThemeStyle,
        accentHex: String? = null,
        iconName: String = "spark",
        isDark: Boolean = false,
        width: Int = DEFAULT_WIDTH,
        height: Int = DEFAULT_HEIGHT,
    ): GeneratedCoverResult {
        val w = width.coerceIn(160, 1280)
        val h = height.coerceIn(120, 960)
        val seed = computeSeed(title, themeStyle, accentHex, iconName)
        val seedHex = java.lang.Long.toUnsignedString(seed, 16).padStart(16, '0')
        val palette = HolmThemeCatalog.rawPalette(themeStyle, isDark)
        val baseColor = argbToColorInt(palette.bgSurface)
        val cardColor = argbToColorInt(palette.bgCard)
        val accentColor = resolveAccentColorInt(accentHex, argbToColorInt(palette.accent))
        val secondaryTint = blendColors(accentColor, baseColor, 0.72f)
        val deepTint = blendColors(accentColor, if (isDark) Color.BLACK else 0xFF1F2937.toInt(), 0.28f)

        val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        try {
            val canvas = Canvas(bitmap)
            drawGradientBackground(canvas, w, h, baseColor, secondaryTint, accentColor, seed)
            drawThemeComposition(canvas, w, h, themeStyle, accentColor, cardColor, deepTint, seed)
            drawCenterMonogram(canvas, w, h, title, accentColor, cardColor, isDark)

            val rawPng = ByteArrayOutputStream().use { out ->
                check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)) {
                    "Failed to encode procedural cover PNG"
                }
                out.toByteArray()
            }
            val cleanPng = stripPngMetadataChunks(rawPng)
            require(cleanPng.size <= LocalMediaProcessor.MAX_MAIN_IMAGE_BYTES) {
                "Generated cover PNG exceeds attachment limit"
            }

            val thumbJpeg = encodeWhiteBackgroundJpegThumb(bitmap, MAX_THUMB_EDGE)
            return GeneratedCoverResult(
                mainPngBytes = cleanPng,
                thumbJpegBytes = thumbJpeg,
                width = w,
                height = h,
                seedHex = seedHex,
                tierUsed = CoverGenerationTier.PROCEDURAL_OFFLINE,
            )
        } finally {
            bitmap.recycle()
        }
    }

    /**
     * Saves a generated cover into local media storage and updates `IslandMeta.cover_attachment_id`
     * on HEAD `revisions.ir_json` (protected from 7-day GC). Must be called on `Dispatchers.IO`.
     */
    fun saveCoverToEngine(
        engine: HolmAndroidEngine,
        islandId: String,
        cover: GeneratedCoverResult,
        nowMs: Long = System.currentTimeMillis(),
    ): Result<String> = runCatching {
        val meta = engine.saveCoverAttachment(
            mainBytes = cover.mainPngBytes,
            thumbBytes = cover.thumbJpegBytes,
            width = cover.width,
            height = cover.height,
            nowMs = nowMs,
        ) ?: error("Could not persist cover attachment locally")
        val updated = engine.updateIslandCoverAttachmentId(islandId, meta.attachmentId, nowMs)
        if (!updated) {
            error("Could not persist cover_attachment_id on island HEAD revision")
        }
        meta.attachmentId
    }

    /**
     * Removes `eXIf`, `tEXt`, `iTXt`, and `zTXt` chunks from a PNG byte stream while preserving
     * structural chunks and original CRC integrity.
     */
    fun stripPngMetadataChunks(pngBytes: ByteArray): ByteArray {
        if (pngBytes.size < 8 || !pngBytes.sliceArray(0..7).contentEquals(PNG_SIGNATURE)) {
            return pngBytes
        }
        val out = ByteArrayOutputStream(pngBytes.size)
        out.write(PNG_SIGNATURE)
        var offset = 8
        while (offset + 12 <= pngBytes.size) {
            val length = ByteBuffer.wrap(pngBytes, offset, 4).int
            if (length < 0 || offset + 12 + length > pngBytes.size) break
            val typeStr = String(pngBytes, offset + 4, 4, StandardCharsets.US_ASCII)
            val totalChunkLen = 12 + length
            if (typeStr !in STRIPPED_PNG_CHUNKS) {
                out.write(pngBytes, offset, totalChunkLen)
            }
            offset += totalChunkLen
            if (typeStr == "IEND") break
        }
        return out.toByteArray()
    }

    private fun encodeWhiteBackgroundJpegThumb(src: Bitmap, maxEdge: Int): ByteArray {
        val (tw, th) = LocalMediaProcessor.computeScaledSize(src.width, src.height, maxEdge)
        val thumb = Bitmap.createBitmap(tw, th, Bitmap.Config.ARGB_8888)
        try {
            val c = Canvas(thumb)
            c.drawColor(Color.WHITE)
            c.drawBitmap(src, null, RectF(0f, 0f, tw.toFloat(), th.toFloat()), Paint(Paint.FILTER_BITMAP_FLAG))
            val out = ByteArrayOutputStream()
            for (quality in intArrayOf(82, 70, 56, 42)) {
                out.reset()
                check(thumb.compress(Bitmap.CompressFormat.JPEG, quality, out)) {
                    "Failed to encode cover JPEG thumbnail"
                }
                if (out.size() <= LocalMediaProcessor.MAX_THUMB_IMAGE_BYTES) {
                    return out.toByteArray()
                }
            }
            error("Cover thumbnail exceeded byte budget")
        } finally {
            thumb.recycle()
        }
    }

    private fun drawGradientBackground(
        canvas: Canvas,
        w: Int,
        h: Int,
        baseColor: Int,
        tintColor: Int,
        accentColor: Int,
        seed: Long,
    ) {
        val angle = (((seed ushr 8) and 0xFFL).toFloat() / 255f) * (PI.toFloat() * 0.6f)
        val x1 = (w * 0.5f) - cos(angle) * w * 0.5f
        val y1 = (h * 0.5f) - sin(angle) * h * 0.5f
        val x2 = (w * 0.5f) + cos(angle) * w * 0.5f
        val y2 = (h * 0.5f) + sin(angle) * h * 0.5f
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = LinearGradient(
                x1,
                y1,
                x2,
                y2,
                intArrayOf(baseColor, tintColor, blendColors(accentColor, baseColor, 0.52f)),
                floatArrayOf(0f, 0.58f, 1f),
                Shader.TileMode.CLAMP,
            )
        }
        canvas.drawRect(0f, 0f, w.toFloat(), h.toFloat(), paint)
    }

    private fun drawThemeComposition(
        canvas: Canvas,
        w: Int,
        h: Int,
        style: ThemeStyle,
        accentColor: Int,
        cardColor: Int,
        deepTint: Int,
        seed: Long,
    ) {
        val fw = w.toFloat()
        val fh = h.toFloat()
        val unit = max(1f, minOf(fw, fh))
        val rng = DeterministicRng(seed)

        val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG)
        val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            this.style = Paint.Style.STROKE
        }

        when (style) {
            ThemeStyle.SWISS_BRUTAL, ThemeStyle.BLUEPRINT_ARCH -> {
                val step = unit / 10f
                strokePaint.color = withAlpha(deepTint, 40)
                strokePaint.strokeWidth = max(1f, unit * 0.003f)
                var x = step
                while (x < fw) {
                    canvas.drawLine(x, 0f, x, fh, strokePaint)
                    x += step
                }
                var y = step
                while (y < fh) {
                    canvas.drawLine(0f, y, fw, y, strokePaint)
                    y += step
                }
                fillPaint.color = withAlpha(accentColor, 185)
                val rx = fw * (0.14f + rng.nextFloat() * 0.25f)
                val ry = fh * 0.2f
                canvas.drawRect(rx, ry, rx + unit * 0.42f, ry + unit * 0.42f, fillPaint)
                fillPaint.color = withAlpha(deepTint, 160)
                canvas.drawCircle(fw * 0.72f, fh * 0.62f, unit * 0.22f, fillPaint)
            }

            ThemeStyle.EDITORIAL_PAPER, ThemeStyle.WASHI_JOURNAL -> {
                // Soft concentric horizon rings + ruled editorial lines
                strokePaint.color = withAlpha(accentColor, 72)
                strokePaint.strokeWidth = max(1.5f, unit * 0.005f)
                val cx = fw * (0.28f + rng.nextFloat() * 0.44f)
                val cy = fh * 0.56f
                for (i in 1..4) {
                    canvas.drawCircle(cx, cy, unit * (0.18f + i * 0.14f), strokePaint)
                }
                strokePaint.color = withAlpha(deepTint, 30)
                strokePaint.strokeWidth = max(1f, unit * 0.0025f)
                for (i in 1..6) {
                    val y = fh * (i / 7f)
                    canvas.drawLine(fw * 0.08f, y, fw * 0.92f, y, strokePaint)
                }
            }

            ThemeStyle.CYBER_TELEMETRY, ThemeStyle.RETRO_ARCADE -> {
                // Crisp diagonal telemetry bars & dot matrix
                fillPaint.color = withAlpha(accentColor, 48)
                val dotGap = unit * 0.09f
                val dotR = max(1.5f, unit * 0.008f)
                var dx = dotGap
                while (dx < fw) {
                    var dy = dotGap
                    while (dy < fh) {
                        canvas.drawCircle(dx, dy, dotR, fillPaint)
                        dy += dotGap
                    }
                    dx += dotGap
                }
                val path = Path()
                path.moveTo(0f, fh * 0.76f)
                for (i in 1..7) {
                    val px = fw * (i / 7f)
                    val py = fh * (0.34f + rng.nextFloat() * 0.42f)
                    path.lineTo(px, py)
                }
                strokePaint.color = withAlpha(accentColor, 200)
                strokePaint.strokeWidth = max(2f, unit * 0.01f)
                canvas.drawPath(path, strokePaint)
            }

            else -> {
                // Layered organic bento circles & rounded pills
                for (i in 0 until 5) {
                    val cx = fw * (0.12f + rng.nextFloat() * 0.76f)
                    val cy = fh * (0.14f + rng.nextFloat() * 0.72f)
                    val r = unit * (0.14f + rng.nextFloat() * 0.24f)
                    fillPaint.color = if (i % 2 == 0) {
                        withAlpha(accentColor, 58 + i * 16)
                    } else {
                        withAlpha(cardColor, 115)
                    }
                    canvas.drawCircle(cx, cy, r, fillPaint)
                }
                fillPaint.color = withAlpha(accentColor, 130)
                val pill = RectF(fw * 0.10f, fh * 0.72f, fw * 0.46f, fh * 0.80f)
                canvas.drawRoundRect(pill, unit * 0.04f, unit * 0.04f, fillPaint)
            }
        }
    }

    private fun drawCenterMonogram(
        canvas: Canvas,
        w: Int,
        h: Int,
        title: String,
        accentColor: Int,
        cardColor: Int,
        isDark: Boolean,
    ) {
        val cx = w / 2f
        val cy = h / 2f
        val badgeR = minOf(w, h) * 0.17f

        val bgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = withAlpha(cardColor, if (isDark) 215 else 232)
        }
        canvas.drawCircle(cx, cy, badgeR, bgPaint)

        val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = max(2f, badgeR * 0.07f)
            color = withAlpha(accentColor, 175)
        }
        canvas.drawCircle(cx, cy, badgeR, ringPaint)

        val glyph = title.trim().firstOrNull()?.uppercaseChar()?.toString() ?: "H"
        val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = accentColor
            textSize = badgeR * 0.92f
            textAlign = Paint.Align.CENTER
            isFakeBoldText = true
        }
        val baseline = cy - (textPaint.descent() + textPaint.ascent()) / 2f
        canvas.drawText(glyph, cx, baseline, textPaint)
    }

    private fun resolveAccentColorInt(accentHex: String?, fallback: Int): Int {
        if (accentHex.isNullOrBlank()) return fallback
        return when (accentHex.lowercase()) {
            "blue" -> Color.parseColor("#2563EB")
            "amber" -> Color.parseColor("#D97706")
            "emerald" -> Color.parseColor("#059669")
            "rose" -> Color.parseColor("#E11D48")
            "indigo" -> Color.parseColor("#4F46E5")
            "teal" -> Color.parseColor("#0D9488")
            "purple" -> Color.parseColor("#7C3AED")
            else -> runCatching { Color.parseColor(accentHex) }.getOrDefault(fallback)
        }
    }

    private fun argbToColorInt(argb: Long): Int = argb.toInt()

    private fun withAlpha(color: Int, alpha: Int): Int =
        Color.argb(alpha.coerceIn(0, 255), Color.red(color), Color.green(color), Color.blue(color))

    private fun blendColors(c1: Int, c2: Int, ratioC2: Float): Int {
        val t = ratioC2.coerceIn(0f, 1f)
        val r = (Color.red(c1) * (1f - t) + Color.red(c2) * t).roundToInt()
        val g = (Color.green(c1) * (1f - t) + Color.green(c2) * t).roundToInt()
        val b = (Color.blue(c1) * (1f - t) + Color.blue(c2) * t).roundToInt()
        return Color.rgb(r, g, b)
    }

    private class DeterministicRng(seed: Long) {
        private var state = seed xor 0x5DEECE66DL
        fun nextFloat(): Float {
            state = (state * 6364136223846793005L + 1442695040888963407L)
            return ((state ushr 40).toInt() and 0xFFFFFF).toFloat() / 0x1000000.toFloat()
        }
    }
}

/**
 * Privacy confirmation gate required before any optional Tier 2 Model Hub image generation call.
 * Displays the exact outgoing visual prompt and explicitly guarantees zero record content is sent.
 */
@Composable
fun Tier2ImageConfirmDialog(
    request: Tier2ImageGenRequest,
    isChinese: Boolean,
    onConfirmSend: (Tier2ImageGenRequest) -> Unit,
    onUseOfflineInstead: () -> Unit,
    onDismiss: () -> Unit,
) {
    val theme = LocalHolmTheme.current
    AlertDialog(
        onDismissRequest = onDismiss,
        title = {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(
                    imageVector = Icons.Outlined.Lock,
                    contentDescription = null,
                    tint = theme.accent,
                    modifier = Modifier.size(20.dp),
                )
                Text(
                    text = if (isChinese) "确认发送封面描述" else "Confirm cover prompt",
                    fontWeight = FontWeight.SemiBold,
                )
            }
        },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    text = if (isChinese) {
                        "仅将下方标题与风格词发送给你配置的生图服务，绝不包含任何小岛记录内容。"
                    } else {
                        "Only the title and style keywords below will be sent to your configured image endpoint. No island entries are ever included."
                    },
                    style = MaterialTheme.typography.bodySmall,
                    color = theme.textSecondary,
                )
                Surface(
                    shape = RoundedCornerShape(10.dp),
                    color = theme.bgSurface,
                    border = BorderStroke(1.dp, theme.border),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = request.sanitizedPrompt,
                        style = MaterialTheme.typography.bodyMedium,
                        color = theme.textPrimary,
                        modifier = Modifier.padding(10.dp),
                    )
                }
            }
        },
        dismissButton = {
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                TextButton(onClick = onUseOfflineInstead) {
                    Text(if (isChinese) "改用离线生成" else "Use offline")
                }
                TextButton(onClick = onDismiss) {
                    Text(if (isChinese) "取消" else "Cancel")
                }
            }
        },
        confirmButton = {
            Button(onClick = { onConfirmSend(request) }) {
                Text(if (isChinese) "确认生成" else "Generate")
            }
        },
    )
}
