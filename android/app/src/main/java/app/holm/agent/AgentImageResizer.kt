package app.holm.agent

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import android.util.Base64
import app.holm.media.LocalMediaProcessor
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Agent image resizer strictly enforcing Design v3 §2.1 & P2-4 limits:
 * - Long edge `<= 1280px` JPEG
 * - Main image `<= 1_572_864` bytes (1.5 MiB)
 * - Thumbnail `<= 122_880` bytes (120 KiB)
 * - Applies EXIF rotation then strips ALL EXIF/GPS metadata via JPEG re-encoding
 * - Guarantees exception-safe `Bitmap.recycle()` on every branch
 */
object AgentImageResizer {
    const val MAX_RAW_INPUT_BYTES: Int = 12 * 1024 * 1024
    const val MAX_LONG_EDGE_PX: Int = 1280
    const val MAX_THUMB_LONG_EDGE_PX: Int = 384
    const val MAX_MAIN_IMAGE_BYTES: Int = 1_572_864
    const val MAX_THUMB_IMAGE_BYTES: Int = 122_880

    fun readAndPrepare(context: Context, uri: Uri): Result<AgentPendingImage> = runCatching {
        val raw = context.contentResolver.openInputStream(uri)?.use { stream ->
            val buf = ByteArrayOutputStream()
            val chunk = ByteArray(16 * 1024)
            var total = 0
            while (true) {
                val read = stream.read(chunk)
                if (read <= 0) break
                total += read
                require(total <= MAX_RAW_INPUT_BYTES) {
                    "图片大小超出 12 MB 上限。"
                }
                buf.write(chunk, 0, read)
            }
            buf.toByteArray()
        } ?: error("无法读取所选图片。")

        prepareBytes(raw)
    }

    fun prepareBytes(rawBytes: ByteArray): AgentPendingImage {
        require(rawBytes.isNotEmpty() && rawBytes.size <= MAX_RAW_INPUT_BYTES) {
            "图片大小必须在 1 字节到 12 MB 之间。"
        }
        requireNotNull(LocalMediaProcessor.sniffAllowedMime(rawBytes)) {
            "仅支持 JPEG、PNG 或 WebP 图片。"
        }

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(rawBytes, 0, rawBytes.size, bounds)
        require(bounds.outWidth > 0 && bounds.outHeight > 0) {
            "无法解析图片尺寸。"
        }

        val orientation = runCatching {
            ExifInterface(ByteArrayInputStream(rawBytes))
                .getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
        }.getOrDefault(ExifInterface.ORIENTATION_NORMAL)

        val sampleSize = computeInSampleSize(bounds.outWidth, bounds.outHeight, MAX_LONG_EDGE_PX)
        val decodeOpts = BitmapFactory.Options().apply { inSampleSize = sampleSize }

        val rawDecoded = BitmapFactory.decodeByteArray(rawBytes, 0, rawBytes.size, decodeOpts)
            ?: error("无法解码所选图片。")
        val rotated = try {
            val out = applyExifOrientation(rawDecoded, orientation)
            if (out !== rawDecoded) rawDecoded.recycle()
            out
        } catch (t: Throwable) {
            if (!rawDecoded.isRecycled) rawDecoded.recycle()
            throw t
        }

        try {
            val mainBitmap = scaleDownIfNeeded(rotated, MAX_LONG_EDGE_PX)
            try {
                val thumbBitmap = scaleDownIfNeeded(mainBitmap, MAX_THUMB_LONG_EDGE_PX)
                try {
                    val mainJpeg = compressWithinBudget(
                        bitmap = mainBitmap,
                        maxBytes = MAX_MAIN_IMAGE_BYTES,
                        qualities = intArrayOf(82, 70, 58, 46, 34),
                    )
                    val thumbJpeg = compressWithinBudget(
                        bitmap = thumbBitmap,
                        maxBytes = MAX_THUMB_IMAGE_BYTES,
                        qualities = intArrayOf(72, 58, 44, 32),
                    )
                    val base64 = Base64.encodeToString(mainJpeg, Base64.NO_WRAP)
                    return AgentPendingImage(
                        attachmentId = null,
                        mainJpegBytes = mainJpeg,
                        thumbJpegBytes = thumbJpeg,
                        width = mainBitmap.width,
                        height = mainBitmap.height,
                        dataUrl = "data:image/jpeg;base64,$base64",
                    )
                } finally {
                    if (thumbBitmap !== mainBitmap && thumbBitmap !== rotated && !thumbBitmap.isRecycled) {
                        thumbBitmap.recycle()
                    }
                }
            } finally {
                if (mainBitmap !== rotated && !mainBitmap.isRecycled) {
                    mainBitmap.recycle()
                }
            }
        } finally {
            if (!rotated.isRecycled) rotated.recycle()
        }
    }

    internal fun computeScaledSize(width: Int, height: Int, maxLongEdge: Int = MAX_LONG_EDGE_PX): Pair<Int, Int> {
        val longEdge = max(width, height)
        if (longEdge <= maxLongEdge || longEdge <= 0) return width to height
        val ratio = maxLongEdge.toFloat() / longEdge.toFloat()
        return max(1, (width * ratio).roundToInt()) to max(1, (height * ratio).roundToInt())
    }

    internal fun computeInSampleSize(width: Int, height: Int, targetLongEdge: Int = MAX_LONG_EDGE_PX): Int {
        var sample = 1
        val longEdge = max(width, height)
        while (longEdge / (sample * 2) >= targetLongEdge) {
            sample *= 2
        }
        return sample
    }

    private fun applyExifOrientation(src: Bitmap, orientation: Int): Bitmap {
        val matrix = Matrix()
        when (orientation) {
            ExifInterface.ORIENTATION_ROTATE_90 -> matrix.postRotate(90f)
            ExifInterface.ORIENTATION_ROTATE_180 -> matrix.postRotate(180f)
            ExifInterface.ORIENTATION_ROTATE_270 -> matrix.postRotate(270f)
            ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> matrix.postScale(-1f, 1f)
            ExifInterface.ORIENTATION_FLIP_VERTICAL -> matrix.postScale(1f, -1f)
            ExifInterface.ORIENTATION_TRANSPOSE -> {
                matrix.postRotate(90f)
                matrix.postScale(-1f, 1f)
            }
            ExifInterface.ORIENTATION_TRANSVERSE -> {
                matrix.postRotate(270f)
                matrix.postScale(-1f, 1f)
            }
            else -> return src
        }
        return Bitmap.createBitmap(src, 0, 0, src.width, src.height, matrix, true)
    }

    private fun scaleDownIfNeeded(src: Bitmap, maxLongEdge: Int): Bitmap {
        val (targetW, targetH) = computeScaledSize(src.width, src.height, maxLongEdge)
        if (targetW == src.width && targetH == src.height) return src
        return Bitmap.createScaledBitmap(src, targetW, targetH, true)
    }

    private fun compressWithinBudget(bitmap: Bitmap, maxBytes: Int, qualities: IntArray): ByteArray {
        val out = ByteArrayOutputStream()
        for (q in qualities) {
            out.reset()
            check(bitmap.compress(Bitmap.CompressFormat.JPEG, q, out)) {
                "本地压缩图片失败。"
            }
            if (out.size() <= maxBytes) {
                return out.toByteArray()
            }
        }
        error("压缩后图片体积仍超出限制。")
    }
}
