package app.holm.media

import app.holm.primitives.MediaGalleryModel
import app.holm.primitives.PickerCandidateModel
import app.holm.primitives.RandomPickerModel
import app.holm.primitives.StampCellModel
import app.holm.primitives.StampGridModel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GamifyMediaTest {
    @Test
    fun sniffAllowedMimeAcceptsJpegPngWebpAndRejectsSvgGifHtml() {
        val jpeg = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte())
        val png = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
        val webp = "RIFF\u0024\u0000\u0000\u0000WEBPVP8 ".toByteArray(Charsets.ISO_8859_1)

        assertEquals("image/jpeg", LocalMediaProcessor.sniffAllowedMime(jpeg))
        assertEquals("image/png", LocalMediaProcessor.sniffAllowedMime(png))
        assertEquals("image/webp", LocalMediaProcessor.sniffAllowedMime(webp))
        assertNull(LocalMediaProcessor.sniffAllowedMime("<svg></svg>".toByteArray()))
        assertNull(LocalMediaProcessor.sniffAllowedMime("GIF89a".toByteArray()))
        assertNull(LocalMediaProcessor.sniffAllowedMime("<!DOCTYPE html>".toByteArray()))
    }

    @Test
    fun attachmentIdValidationIsStrictLowercaseHex64() {
        assertTrue(LocalMediaProcessor.isValidAttachmentId("a".repeat(64)))
        assertFalse(LocalMediaProcessor.isValidAttachmentId("A".repeat(64)))
        assertFalse(LocalMediaProcessor.isValidAttachmentId("a".repeat(63)))
        assertFalse(LocalMediaProcessor.isValidAttachmentId("../escape"))
    }

    @Test
    fun scaledSizeAndSamplingKeepAspectRatioWithinBudget() {
        val (w, h) = LocalMediaProcessor.computeScaledSize(3840, 1920, 1920)
        assertEquals(1920, w)
        assertEquals(960, h)

        val (sw, sh) = LocalMediaProcessor.computeScaledSize(800, 600, 1920)
        assertEquals(800, sw)
        assertEquals(600, sh)

        assertEquals(2, LocalMediaProcessor.computeInSampleSize(4000, 2000, 1920))
        assertEquals(1, LocalMediaProcessor.computeInSampleSize(1200, 900, 1920))
    }

    @Test
    fun gamifyModelsClampBounds() {
        val stamp = StampGridModel(
            targetCount = 999,
            cells = listOf(StampCellModel("2026-01-01", true, "01/01")),
        )
        assertEquals(366, stamp.clampedTargetCount)
        assertEquals(1, stamp.stampedCount)

        val picker = RandomPickerModel(
            candidates = (0 until 80).map { PickerCandidateModel("$it", "Opt $it", "$it") },
        )
        assertEquals(64, picker.boundedCandidates.size)

        val gallery = MediaGalleryModel(columns = 9, items = emptyList())
        assertEquals(4, gallery.clampedColumns)
    }
}
