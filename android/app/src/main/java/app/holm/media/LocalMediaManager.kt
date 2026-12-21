package app.holm.media

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Processed local-only media payload ready for Rust FFI `saveMediaAttachment`.
 * Re-encoding through [Bitmap.compress] strips all EXIF/GPS/camera metadata automatically.
 */
data class PreparedLocalMedia(
    val mainJpegBytes: ByteArray,
    val thumbJpegBytes: ByteArray,
    val width: Int,
    val height: Int,
)

/**
 * Processed transparent PNG sketch + white-backed JPEG thumbnail (<= 122_880 B)
 * with all PNG metadata chunks (`eXIf`, `tEXt`, `iTXt`, `zTXt`) stripped.
 */
data class PreparedSketchMedia(
    val mainPngBytes: ByteArray,
    val thumbJpegBytes: ByteArray,
    val width: Int,
    val height: Int,
)

/**
 * Pure local image validation, magic-byte sniffing, downscaling, and EXIF-stripping compression.
 * Strictly zero network access and zero Google Play Services dependencies.
 */
object LocalMediaProcessor {
    const val MAX_RAW_INPUT_BYTES: Int = 12 * 1024 * 1024
    const val MAX_MAIN_IMAGE_BYTES: Int = 1_572_864
    const val MAX_THUMB_IMAGE_BYTES: Int = 122_880
    const val MAX_MAIN_LONG_EDGE: Int = 1920
    const val MAX_THUMB_LONG_EDGE: Int = 512
    const val MAX_SKETCH_THUMB_LONG_EDGE: Int = 320

    private val PNG_SIGNATURE = byteArrayOf(
        0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
    )
    private val STRIPPED_PNG_CHUNKS = setOf("eXIf", "tEXt", "iTXt", "zTXt")

    private val HEX_64_REGEX = Regex("^[a-f0-9]{64}$")

    fun isValidAttachmentId(id: String): Boolean = HEX_64_REGEX.matches(id)

    /**
     * Checks strict magic-byte allowlist: JPEG, PNG, and WebP only (rejects SVG, GIF, HTML).
     */
    fun sniffAllowedMime(bytes: ByteArray): String? {
        if (bytes.size >= 3 &&
            (bytes[0].toInt() and 0xFF) == 0xFF &&
            (bytes[1].toInt() and 0xFF) == 0xD8 &&
            (bytes[2].toInt() and 0xFF) == 0xFF
        ) {
            return "image/jpeg"
        }
        if (bytes.size >= 8 &&
            (bytes[0].toInt() and 0xFF) == 0x89 &&
            (bytes[1].toInt() and 0xFF) == 0x50 &&
            (bytes[2].toInt() and 0xFF) == 0x4E &&
            (bytes[3].toInt() and 0xFF) == 0x47 &&
            (bytes[4].toInt() and 0xFF) == 0x0D &&
            (bytes[5].toInt() and 0xFF) == 0x0A &&
            (bytes[6].toInt() and 0xFF) == 0x1A &&
            (bytes[7].toInt() and 0xFF) == 0x0A
        ) {
            return "image/png"
        }
        if (bytes.size >= 12 &&
            bytes[0] == 'R'.code.toByte() &&
            bytes[1] == 'I'.code.toByte() &&
            bytes[2] == 'F'.code.toByte() &&
            bytes[3] == 'F'.code.toByte() &&
            bytes[8] == 'W'.code.toByte() &&
            bytes[9] == 'E'.code.toByte() &&
            bytes[10] == 'B'.code.toByte() &&
            bytes[11] == 'P'.code.toByte()
        ) {
            return "image/webp"
        }
        return null
    }

    /**
     * Reads up to [MAX_RAW_INPUT_BYTES] + 1 bytes from a picked content [Uri] without ever
     * exhausting memory on oversized inputs.
     */
    fun readAndPrepare(context: Context, uri: Uri): Result<PreparedLocalMedia> = runCatching {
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

        prepareImage(raw)
    }

    fun prepareImage(rawBytes: ByteArray): PreparedLocalMedia {
        require(rawBytes.isNotEmpty() && rawBytes.size <= MAX_RAW_INPUT_BYTES) {
            "图片大小必须在 1 字节到 12 MB 之间。"
        }
        requireNotNull(sniffAllowedMime(rawBytes)) {
            "仅支持 JPEG、PNG 或 WebP 图片。"
        }

        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(rawBytes, 0, rawBytes.size, bounds)
        require(bounds.outWidth > 0 && bounds.outHeight > 0) {
            "无法解析图片尺寸。"
        }

        val sampleSize = computeInSampleSize(bounds.outWidth, bounds.outHeight, MAX_MAIN_LONG_EDGE)
        val decodeOpts = BitmapFactory.Options().apply { inSampleSize = sampleSize }
        val orientation = runCatching {
            ExifInterface(ByteArrayInputStream(rawBytes))
                .getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_NORMAL)
        }.getOrDefault(ExifInterface.ORIENTATION_NORMAL)

        val rawDecoded = BitmapFactory.decodeByteArray(rawBytes, 0, rawBytes.size, decodeOpts)
            ?: error("无法解码所选图片。")
        val decoded = try {
            val rotated = applyExifOrientation(rawDecoded, orientation)
            if (rotated !== rawDecoded) {
                rawDecoded.recycle()
            }
            rotated
        } catch (t: Throwable) {
            if (!rawDecoded.isRecycled) {
                rawDecoded.recycle()
            }
            throw t
        }

        try {
            val mainBitmap = scaleDownIfNeeded(decoded, MAX_MAIN_LONG_EDGE)
            val thumbBitmap = scaleDownIfNeeded(mainBitmap, MAX_THUMB_LONG_EDGE)
            try {
                val mainBytes = compressWithinBudget(mainBitmap, MAX_MAIN_IMAGE_BYTES, intArrayOf(84, 72, 60, 48, 36))
                val thumbBytes = compressWithinBudget(thumbBitmap, MAX_THUMB_IMAGE_BYTES, intArrayOf(76, 62, 48, 36))
                return PreparedLocalMedia(
                    mainJpegBytes = mainBytes,
                    thumbJpegBytes = thumbBytes,
                    width = mainBitmap.width,
                    height = mainBitmap.height,
                )
            } finally {
                if (thumbBitmap !== mainBitmap && thumbBitmap !== decoded) thumbBitmap.recycle()
                if (mainBitmap !== decoded) mainBitmap.recycle()
            }
        } finally {
            decoded.recycle()
        }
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

    internal fun computeScaledSize(width: Int, height: Int, maxLongEdge: Int): Pair<Int, Int> {
        val longEdge = max(width, height)
        if (longEdge <= maxLongEdge || longEdge <= 0) return width to height
        val ratio = maxLongEdge.toFloat() / longEdge.toFloat()
        return max(1, (width * ratio).roundToInt()) to max(1, (height * ratio).roundToInt())
    }

    internal fun computeInSampleSize(width: Int, height: Int, targetLongEdge: Int): Int {
        var sample = 1
        val longEdge = max(width, height)
        while (longEdge / (sample * 2) >= targetLongEdge) {
            sample *= 2
        }
        return sample
    }

    private fun scaleDownIfNeeded(src: Bitmap, maxLongEdge: Int): Bitmap {
        val (targetW, targetH) = computeScaledSize(src.width, src.height, maxLongEdge)
        if (targetW == src.width && targetH == src.height) return src
        return Bitmap.createScaledBitmap(src, targetW, targetH, true)
    }

    /**
     * Re-encodes a transparent ARGB bitmap into a metadata-free PNG main asset
     * (0 `eXIf`/`tEXt`/`iTXt`/`zTXt` chunks) plus a white-backed JPEG thumbnail
     * (`<= 320px`, `<= MAX_THUMB_IMAGE_BYTES`) required by Rust `store_media_attachment_files`.
     */
    fun prepareTransparentSketch(source: Bitmap): PreparedSketchMedia {
        val mainBitmap = scaleDownIfNeeded(source, MAX_MAIN_LONG_EDGE)
        try {
            val cleanCopy = Bitmap.createBitmap(mainBitmap.width, mainBitmap.height, Bitmap.Config.ARGB_8888)
            try {
                Canvas(cleanCopy).drawBitmap(mainBitmap, 0f, 0f, null)
                val rawPngOut = ByteArrayOutputStream()
                check(cleanCopy.compress(Bitmap.CompressFormat.PNG, 100, rawPngOut)) {
                    "本地编码透明 PNG 失败。"
                }
                val cleanPngBytes = stripPngMetadataChunks(rawPngOut.toByteArray())
                check(cleanPngBytes.size <= MAX_MAIN_IMAGE_BYTES) {
                    "手绘图片大小超出限制。"
                }

                val (thumbW, thumbH) = computeScaledSize(cleanCopy.width, cleanCopy.height, MAX_SKETCH_THUMB_LONG_EDGE)
                val whiteThumb = Bitmap.createBitmap(thumbW, thumbH, Bitmap.Config.ARGB_8888)
                try {
                    val thumbCanvas = Canvas(whiteThumb)
                    thumbCanvas.drawColor(Color.WHITE)
                    val scaled = if (thumbW == cleanCopy.width && thumbH == cleanCopy.height) {
                        cleanCopy
                    } else {
                        Bitmap.createScaledBitmap(cleanCopy, thumbW, thumbH, true)
                    }
                    try {
                        thumbCanvas.drawBitmap(scaled, 0f, 0f, null)
                    } finally {
                        if (scaled !== cleanCopy) scaled.recycle()
                    }
                    val thumbBytes = compressWithinBudget(
                        whiteThumb,
                        MAX_THUMB_IMAGE_BYTES,
                        intArrayOf(80, 66, 52, 40, 30),
                    )
                    return PreparedSketchMedia(
                        mainPngBytes = cleanPngBytes,
                        thumbJpegBytes = thumbBytes,
                        width = cleanCopy.width,
                        height = cleanCopy.height,
                    )
                } finally {
                    whiteThumb.recycle()
                }
            } finally {
                cleanCopy.recycle()
            }
        } finally {
            if (mainBitmap !== source) mainBitmap.recycle()
        }
    }

    /**
     * Decodes raw PNG/image bytes and re-encodes as metadata-free transparent PNG + white-backed JPEG thumb.
     */
    fun reencodeTransparentPngBytes(rawBytes: ByteArray): PreparedSketchMedia {
        require(rawBytes.isNotEmpty() && rawBytes.size <= MAX_RAW_INPUT_BYTES) {
            "图片大小必须在 1 字节到 12 MB 之间。"
        }
        requireNotNull(sniffAllowedMime(rawBytes)) {
            "仅支持 JPEG、PNG 或 WebP 图片。"
        }
        val decoded = BitmapFactory.decodeByteArray(rawBytes, 0, rawBytes.size)
            ?: error("无法解码所选图片。")
        return try {
            prepareTransparentSketch(decoded)
        } finally {
            decoded.recycle()
        }
    }

    /**
     * Removes `eXIf`, `tEXt`, `iTXt`, and `zTXt` chunks from a PNG byte stream while preserving
     * image data, transparency, and chunk framing integrity.
     */
    fun stripPngMetadataChunks(pngBytes: ByteArray): ByteArray {
        if (pngBytes.size < 8) return pngBytes
        for (i in PNG_SIGNATURE.indices) {
            if (pngBytes[i] != PNG_SIGNATURE[i]) return pngBytes
        }
        val out = ByteArrayOutputStream(pngBytes.size)
        out.write(PNG_SIGNATURE)
        var offset = 8
        while (offset + 8 <= pngBytes.size) {
            val length = ((pngBytes[offset].toInt() and 0xFF) shl 24) or
                ((pngBytes[offset + 1].toInt() and 0xFF) shl 16) or
                ((pngBytes[offset + 2].toInt() and 0xFF) shl 8) or
                (pngBytes[offset + 3].toInt() and 0xFF)
            val totalChunkBytes = 4 + 4 + length + 4
            if (length < 0 || offset + totalChunkBytes > pngBytes.size) break
            val type = String(pngBytes, offset + 4, 4, Charsets.ISO_8859_1)
            if (type !in STRIPPED_PNG_CHUNKS) {
                out.write(pngBytes, offset, totalChunkBytes)
            }
            offset += totalChunkBytes
            if (type == "IEND") break
        }
        return out.toByteArray()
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
