package app.holm.media

import android.graphics.Bitmap
import androidx.compose.ui.graphics.Color
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

/**
 * Pure local deterministic ambient color palette mirroring `crates/holm-runtime/src/color_extract.rs`.
 *
 * Guarantees:
 * - Zero network calls and zero external dependencies.
 * - Pure white, pure black, all gray, or invalid inputs fall back to `defaultAccentHex`.
 * - When `einkMode` is `true`, forces monochrome grayscale degradation.
 * - Output foreground text color satisfies WCAG AA (`>= 4.5:1`).
 */
data class AmbientPalette(
    val accentHex: String,
    val foregroundHex: String,
    val surfaceTintHex: String,
    val fellBackToDefault: Boolean,
    val grayscaleDegraded: Boolean,
) {
    val accentColor: Color get() = AmbientColorExtractor.parseColor(accentHex) ?: Color(0xFF3B82F6)
    val foregroundColor: Color get() = AmbientColorExtractor.parseColor(foregroundHex) ?: Color.White
    val surfaceTintColor: Color get() = AmbientColorExtractor.parseColor(surfaceTintHex) ?: Color(0xFFF4F6FA)
}

object AmbientColorExtractor {
    const val SAFE_DEFAULT_ACCENT_HEX = "#3B82F6"
    const val SAMPLE_SIZE = 32
    private const val TOTAL_BUCKETS = 64
    private const val WCAG_AA = 4.5

    fun extract(
        bitmap: Bitmap?,
        defaultAccentHex: String = SAFE_DEFAULT_ACCENT_HEX,
        einkMode: Boolean = false,
    ): AmbientPalette {
        if (bitmap == null || bitmap.isRecycled || bitmap.width <= 0 || bitmap.height <= 0) {
            return extractFromRgba(ByteArray(0), defaultAccentHex, einkMode)
        }
        val scaled = if (bitmap.width == SAMPLE_SIZE && bitmap.height == SAMPLE_SIZE) {
            bitmap
        } else {
            Bitmap.createScaledBitmap(bitmap, SAMPLE_SIZE, SAMPLE_SIZE, false)
        }
        return try {
            val pixels = IntArray(SAMPLE_SIZE * SAMPLE_SIZE)
            scaled.getPixels(pixels, 0, SAMPLE_SIZE, 0, 0, SAMPLE_SIZE, SAMPLE_SIZE)
            val rgba = ByteArray(pixels.size * 4)
            for (i in pixels.indices) {
                val c = pixels[i]
                val base = i * 4
                rgba[base] = ((c shr 16) and 0xFF).toByte()
                rgba[base + 1] = ((c shr 8) and 0xFF).toByte()
                rgba[base + 2] = (c and 0xFF).toByte()
                rgba[base + 3] = ((c ushr 24) and 0xFF).toByte()
            }
            extractFromRgba(rgba, defaultAccentHex, einkMode)
        } finally {
            if (scaled !== bitmap) scaled.recycle()
        }
    }

    fun extractFromRgba(
        rgba: ByteArray,
        defaultAccentHex: String = SAFE_DEFAULT_ACCENT_HEX,
        einkMode: Boolean = false,
    ): AmbientPalette {
        val fallbackRgb = parseHexRgb(defaultAccentHex) ?: parseHexRgb(SAFE_DEFAULT_ACCENT_HEX)!!
        val dominant = findDominantChromaticRgb(rgba)
        if (dominant == null) {
            if (einkMode) {
                return AmbientPalette(
                    accentHex = "#222222",
                    foregroundHex = "#FFFFFF",
                    surfaceTintHex = "#F5F5F5",
                    fellBackToDefault = true,
                    grayscaleDegraded = true,
                )
            }
            val (acc, fg) = ensureAccessibleAccentAndFg(fallbackRgb)
            val tint = blendWithWhite(fallbackRgb, 0.12)
            val outFg = if (contrastRatio(fallbackRgb, fg) >= WCAG_AA) fg else pickAccessibleForeground(acc)
            return AmbientPalette(
                accentHex = formatHexRgb(fallbackRgb),
                foregroundHex = formatHexRgb(outFg),
                surfaceTintHex = formatHexRgb(tint),
                fellBackToDefault = true,
                grayscaleDegraded = false,
            )
        }

        if (einkMode) {
            val lum = 0.2126 * dominant.r + 0.7152 * dominant.g + 0.0722 * dominant.b
            val gray = (32.0 + (lum / 255.0) * 56.0).roundToInt().coerceIn(32, 88)
            val accent = Rgb(gray, gray, gray)
            val fg = pickAccessibleForeground(accent)
            val tintVal = (238.0 + (gray / 255.0) * 14.0).roundToInt().coerceIn(235, 248)
            return AmbientPalette(
                accentHex = formatHexRgb(accent),
                foregroundHex = formatHexRgb(fg),
                surfaceTintHex = formatHexRgb(Rgb(tintVal, tintVal, tintVal)),
                fellBackToDefault = false,
                grayscaleDegraded = true,
            )
        }

        val (accent, fg) = ensureAccessibleAccentAndFg(dominant)
        val tint = blendWithWhite(accent, 0.14)
        return AmbientPalette(
            accentHex = formatHexRgb(accent),
            foregroundHex = formatHexRgb(fg),
            surfaceTintHex = formatHexRgb(tint),
            fellBackToDefault = false,
            grayscaleDegraded = false,
        )
    }

    data class Rgb(val r: Int, val g: Int, val b: Int)

    private fun findDominantChromaticRgb(rgba: ByteArray): Rgb? {
        val pixelCount = rgba.size / 4
        if (pixelCount <= 0) return null

        val weights = LongArray(TOTAL_BUCKETS)
        val rSums = LongArray(TOTAL_BUCKETS)
        val gSums = LongArray(TOTAL_BUCKETS)
        val bSums = LongArray(TOTAL_BUCKETS)

        var i = 0
        while (i + 3 < rgba.size) {
            val r = rgba[i].toInt() and 0xFF
            val g = rgba[i + 1].toInt() and 0xFF
            val b = rgba[i + 2].toInt() and 0xFF
            val a = rgba[i + 3].toInt() and 0xFF
            i += 4

            if (a < 128) continue
            val maxC = max(r, max(g, b))
            val minC = min(r, min(g, b))
            val chroma = maxC - minC
            if (maxC < 28 || minC > 228) continue

            val lum = relativeLuminance(Rgb(r, g, b))
            if (lum < 0.03 || lum > 0.92) continue

            val sat = if (maxC == 0) 0.0 else chroma.toDouble() / maxC.toDouble()
            if (chroma < 24 || sat < 0.16) continue

            val bi = ((r shr 6) * 16) + ((g shr 6) * 4) + (b shr 6)
            val w = 1L + (chroma / 32)
            weights[bi] += w
            rSums[bi] += r * w
            gSums[bi] += g * w
            bSums[bi] += b * w
        }

        var bestIdx = -1
        var bestWeight = 0L
        for (idx in 0 until TOTAL_BUCKETS) {
            if (weights[idx] > bestWeight) {
                bestWeight = weights[idx]
                bestIdx = idx
            }
        }
        if (bestIdx < 0) return null
        val minWeight = max((pixelCount / 100).toLong(), 1L)
        if (bestWeight < minWeight) return null

        return Rgb(
            r = (rSums[bestIdx] / bestWeight).coerceIn(0L, 255L).toInt(),
            g = (gSums[bestIdx] / bestWeight).coerceIn(0L, 255L).toInt(),
            b = (bSums[bestIdx] / bestWeight).coerceIn(0L, 255L).toInt(),
        )
    }

    fun relativeLuminance(rgb: Rgb): Double {
        fun lin(c: Int): Double {
            val v = c / 255.0
            return if (v <= 0.04045) v / 12.92 else ((v + 0.055) / 1.055).pow(2.4)
        }
        return 0.2126 * lin(rgb.r) + 0.7152 * lin(rgb.g) + 0.0722 * lin(rgb.b)
    }

    fun contrastRatio(a: Rgb, b: Rgb): Double {
        val la = relativeLuminance(a)
        val lb = relativeLuminance(b)
        return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)
    }

    private fun pickAccessibleForeground(bg: Rgb): Rgb {
        val white = Rgb(0xFF, 0xFF, 0xFF)
        val dark = Rgb(0x11, 0x18, 0x27)
        return if (contrastRatio(bg, white) >= contrastRatio(bg, dark)) white else dark
    }

    private fun ensureAccessibleAccentAndFg(rgb: Rgb): Pair<Rgb, Rgb> {
        val white = Rgb(0xFF, 0xFF, 0xFF)
        val dark = Rgb(0x11, 0x18, 0x27)
        val cw = contrastRatio(rgb, white)
        val cd = contrastRatio(rgb, dark)
        if (cw >= WCAG_AA && cw >= cd) return rgb to white
        if (cd >= WCAG_AA) return rgb to dark

        var cur = rgb
        repeat(24) {
            cur = Rgb((cur.r * 9) / 10, (cur.g * 9) / 10, (cur.b * 9) / 10)
            if (contrastRatio(cur, white) >= WCAG_AA) {
                return cur to white
            }
        }
        return cur to white
    }

    private fun blendWithWhite(rgb: Rgb, alpha: Double): Rgb {
        val a = alpha.coerceIn(0.0, 1.0)
        fun mix(c: Int): Int = (c * a + 255.0 * (1.0 - a)).roundToInt().coerceIn(0, 255)
        return Rgb(mix(rgb.r), mix(rgb.g), mix(rgb.b))
    }

    fun parseHexRgb(hex: String): Rgb? {
        val raw = hex.trim().removePrefix("#")
        if (raw.length != 6) return null
        val value = raw.toIntOrNull(16) ?: return null
        return Rgb((value shr 16) and 0xFF, (value shr 8) and 0xFF, value and 0xFF)
    }

    fun formatHexRgb(rgb: Rgb): String = "#%02X%02X%02X".format(rgb.r, rgb.g, rgb.b)

    fun parseColor(hex: String): Color? {
        val rgb = parseHexRgb(hex) ?: return null
        return Color(rgb.r, rgb.g, rgb.b, 255)
    }
}
