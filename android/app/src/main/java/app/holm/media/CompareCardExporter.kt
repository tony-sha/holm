package app.holm.media

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.file.Files
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Pure-pixel before/after comparison PNG exporter with zero EXIF/GPS metadata.
 *
 * Renders directly onto a fresh ARGB_8888 [Bitmap] via [Canvas] and compresses with
 * [Bitmap.CompressFormat.PNG], guaranteeing zero source EXIF, GPS, or camera tags leak.
 */
object CompareCardExporter {
    const val DEFAULT_WIDTH = 1200
    const val DEFAULT_HEIGHT = 900

    fun renderPurePixelPng(
        beforeBitmap: Bitmap?,
        afterBitmap: Bitmap?,
        splitRatio: Float = 0.5f,
        width: Int = DEFAULT_WIDTH,
        height: Int = DEFAULT_HEIGHT,
    ): ByteArray {
        val safeW = width.coerceIn(64, 2400)
        val safeH = height.coerceIn(64, 2400)
        val split = (if (splitRatio.isFinite()) splitRatio else 0.5f).coerceIn(0.05f, 0.95f)
        val splitX = safeW * split

        val outBitmap = Bitmap.createBitmap(safeW, safeH, Bitmap.Config.ARGB_8888)
        try {
            val canvas = Canvas(outBitmap)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)

            // Base background
            canvas.drawColor(android.graphics.Color.rgb(240, 242, 245))

            // Draw "after" across entire frame
            val dst = RectF(0f, 0f, safeW.toFloat(), safeH.toFloat())
            if (afterBitmap != null && !afterBitmap.isRecycled) {
                drawCenterCrop(canvas, afterBitmap, dst, paint)
            } else {
                paint.color = android.graphics.Color.rgb(222, 230, 240)
                canvas.drawRect(dst, paint)
            }

            // Clip left portion for "before"
            canvas.save()
            canvas.clipRect(0f, 0f, splitX, safeH.toFloat())
            if (beforeBitmap != null && !beforeBitmap.isRecycled) {
                drawCenterCrop(canvas, beforeBitmap, dst, paint)
            } else {
                paint.color = android.graphics.Color.rgb(204, 219, 237)
                canvas.drawRect(dst, paint)
            }
            canvas.restore()

            // Crisp divider line
            val barW = max(2f, safeW * 0.003f)
            paint.color = android.graphics.Color.argb(245, 255, 255, 255)
            canvas.drawRect(splitX - barW / 2f, 0f, splitX + barW / 2f, safeH.toFloat(), paint)

            val stream = ByteArrayOutputStream()
            check(outBitmap.compress(Bitmap.CompressFormat.PNG, 100, stream)) {
                "生成对比卡片 PNG 失败，请重试。"
            }
            return stripMetadataChunks(stream.toByteArray())
        } finally {
            outBitmap.recycle()
        }
    }

    /**
     * Strips ancillary metadata chunks (`eXIf`, `tEXt`, `iTXt`, `zTXt`, `tIME`) so exported PNG
     * bytes contain strictly pure pixel data (TC-V050-33).
     */
    fun stripMetadataChunks(pngBytes: ByteArray): ByteArray {
        val signature = byteArrayOf(
            0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        )
        if (pngBytes.size < 8 || !pngBytes.copyOfRange(0, 8).contentEquals(signature)) {
            return pngBytes
        }
        val forbidden = setOf("eXIf", "tEXt", "iTXt", "zTXt", "tIME")
        val out = ByteArrayOutputStream(pngBytes.size)
        out.write(signature)
        var offset = 8
        while (offset + 12 <= pngBytes.size) {
            val length = ((pngBytes[offset].toInt() and 0xFF) shl 24) or
                ((pngBytes[offset + 1].toInt() and 0xFF) shl 16) or
                ((pngBytes[offset + 2].toInt() and 0xFF) shl 8) or
                (pngBytes[offset + 3].toInt() and 0xFF)
            val chunkEnd = offset + 12 + length
            if (length < 0 || chunkEnd > pngBytes.size) return pngBytes
            val type = String(pngBytes, offset + 4, 4, Charsets.US_ASCII)
            if (type !in forbidden) {
                out.write(pngBytes, offset, chunkEnd - offset)
            }
            offset = chunkEnd
            if (type == "IEND") break
        }
        return out.toByteArray()
    }

    /**
     * Safely writes PNG bytes strictly inside [directory], rejecting path traversal and symlinks.
     */
    fun writePngSafely(pngBytes: ByteArray, fileName: String, directory: File): File {
        require(
            fileName.isNotBlank() &&
                !fileName.contains('/') &&
                !fileName.contains('\\') &&
                !fileName.contains("..") &&
                !fileName.contains('\u0000'),
        ) {
            "导出路径无效，请选择本地安全目录。"
        }
        val safeName = if (fileName.endsWith(".png", ignoreCase = true)) fileName else "$fileName.png"
        val target = File(directory, safeName)
        if (Files.isSymbolicLink(target.toPath())) {
            throw SecurityException("安全限制：不允许写入符号链接目标。")
        }
        val rootCanonical = directory.canonicalFile
        val parentCanonical = target.parentFile?.canonicalFile
            ?: throw SecurityException("导出路径无效。")
        require(parentCanonical == rootCanonical || parentCanonical.path.startsWith(rootCanonical.path + File.separator)) {
            "导出路径超出允许目录。"
        }
        target.writeBytes(pngBytes)
        return target
    }

    private fun drawCenterCrop(canvas: Canvas, bitmap: Bitmap, dst: RectF, paint: Paint) {
        val srcW = bitmap.width.toFloat()
        val srcH = bitmap.height.toFloat()
        if (srcW <= 0f || srcH <= 0f) return
        val dstRatio = dst.width() / dst.height()
        val srcRatio = srcW / srcH
        val srcRect = if (srcRatio > dstRatio) {
            val cropW = (srcH * dstRatio).roundToInt()
            val left = ((srcW - cropW) / 2f).roundToInt().coerceAtLeast(0)
            Rect(left, 0, (left + cropW).coerceAtMost(bitmap.width), bitmap.height)
        } else {
            val cropH = (srcW / dstRatio).roundToInt()
            val top = ((srcH - cropH) / 2f).roundToInt().coerceAtLeast(0)
            Rect(0, top, bitmap.width, (top + cropH).coerceAtMost(bitmap.height))
        }
        canvas.drawBitmap(bitmap, srcRect, dst, paint)
    }
}
