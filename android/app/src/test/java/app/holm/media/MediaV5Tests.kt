package app.holm.media

import app.holm.primitives.MediaV5Math
import app.holm.primitives.PinEdgePlacement
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MediaV5Tests {
    private fun solidRgba(r: Int, g: Int, b: Int, a: Int = 255): ByteArray {
        val buf = ByteArray(32 * 32 * 4)
        for (i in 0 until 32 * 32) {
            val base = i * 4
            buf[base] = r.toByte()
            buf[base + 1] = g.toByte()
            buf[base + 2] = b.toByte()
            buf[base + 3] = a.toByte()
        }
        return buf
    }

    @Test
    fun ambientColorExtractsWarmOrangeAndHandlesFallbacksAndEink() {
        val orange = solidRgba(232, 112, 42)
        val out = AmbientColorExtractor.extractFromRgba(orange, "#3B82F6", einkMode = false)
        assertFalse(out.fellBackToDefault)
        assertFalse(out.grayscaleDegraded)
        val acc = AmbientColorExtractor.parseHexRgb(out.accentHex)!!
        val fg = AmbientColorExtractor.parseHexRgb(out.foregroundHex)!!
        assertTrue(AmbientColorExtractor.contrastRatio(acc, fg) >= 4.5)

        for (neutral in listOf(
            solidRgba(255, 255, 255),
            solidRgba(0, 0, 0),
            solidRgba(128, 128, 128),
        )) {
            val fb = AmbientColorExtractor.extractFromRgba(neutral, "#10B981", einkMode = false)
            assertTrue(fb.fellBackToDefault)
            assertEquals("#10B981", fb.accentHex)
        }

        val eink = AmbientColorExtractor.extractFromRgba(orange, "#3B82F6", einkMode = true)
        assertTrue(eink.grayscaleDegraded)
        val gray = AmbientColorExtractor.parseHexRgb(eink.accentHex)!!
        assertEquals(gray.r, gray.g)
        assertEquals(gray.g, gray.b)
    }

    @Test
    fun lightboxGestureMathClampsScaleAndDpOffsets() {
        assertEquals(1f, LightboxGestureMath.clampScale(0.3f), 0.0001f)
        assertEquals(3f, LightboxGestureMath.clampScale(5f), 0.0001f)
        assertEquals(0f to 0f, LightboxGestureMath.clampOffsetDp(120f, 80f, 1f, 400f, 300f))
        val (dx, dy) = LightboxGestureMath.clampOffsetDp(999f, -999f, 3f, 400f, 300f)
        assertEquals(400f, dx, 0.0001f)
        assertEquals(-300f, dy, 0.0001f)
        assertEquals(0, LightboxGestureMath.stepIndex(0, -1, 3))
        assertEquals(2, LightboxGestureMath.stepIndex(2, 1, 3))
    }

    @Test
    fun pinboardEdgeClassificationAndPrimaryKeyPrecedence() {
        assertEquals(PinEdgePlacement.FLIP_RIGHT, MediaV5Math.classifyPinEdge(0.05))
        assertEquals(PinEdgePlacement.CENTERED, MediaV5Math.classifyPinEdge(0.50))
        assertEquals(PinEdgePlacement.FLIP_LEFT, MediaV5Math.classifyPinEdge(0.95))
        assertEquals(
            "01ULID",
            MediaV5Math.resolveRecordId(mapOf("_id" to "01ULID", "record_id" to "legacy", "id" to "bad")),
        )
        assertEquals(
            "legacy",
            MediaV5Math.resolveRecordId(mapOf("record_id" to "legacy", "id" to "bad")),
        )
        assertEquals("fallback", MediaV5Math.resolveRecordId(mapOf("id" to "fallback")))
    }

    @Test
    fun compareCardExporterRejectsPathTraversalAndStripsMetadataChunks() {
        val tempDir = kotlin.io.path.createTempDirectory("holm-media-test").toFile()
        try {
            var threw = false
            try {
                CompareCardExporter.writePngSafely(byteArrayOf(1, 2, 3), "../escape.png", tempDir)
            } catch (_: IllegalArgumentException) {
                threw = true
            }
            assertTrue("Expected traversal rejection", threw)

            fun chunk(type: String, payload: ByteArray): ByteArray {
                val out = java.io.ByteArrayOutputStream()
                val len = payload.size
                out.write((len ushr 24) and 0xFF)
                out.write((len ushr 16) and 0xFF)
                out.write((len ushr 8) and 0xFF)
                out.write(len and 0xFF)
                out.write(type.toByteArray(Charsets.US_ASCII))
                out.write(payload)
                out.write(byteArrayOf(0, 0, 0, 0)) // dummy CRC for structural test
                return out.toByteArray()
            }

            val sig = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
            val synthetic = java.io.ByteArrayOutputStream().apply {
                write(sig)
                write(chunk("IHDR", ByteArray(13)))
                write(chunk("eXIf", byteArrayOf(1, 2, 3, 4)))
                write(chunk("tEXt", "gps=secret".toByteArray()))
                write(chunk("IDAT", byteArrayOf(9, 8, 7)))
                write(chunk("IEND", ByteArray(0)))
            }.toByteArray()

            val stripped = CompareCardExporter.stripMetadataChunks(synthetic)
            val asAscii = String(stripped, Charsets.ISO_8859_1)
            assertTrue(asAscii.contains("IHDR"))
            assertTrue(asAscii.contains("IDAT"))
            assertTrue(asAscii.contains("IEND"))
            assertFalse(asAscii.contains("eXIf"))
            assertFalse(asAscii.contains("tEXt"))
            assertFalse(asAscii.contains("gps=secret"))
        } finally {
            tempDir.deleteRecursively()
        }
    }
}
