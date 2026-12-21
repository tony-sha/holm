package app.holm.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DeepLinkParserTest {
    @Test
    fun parsesTier1GalleryShortLink() {
        val parsed = DeepLinkParser.parse("holm://gallery/reading_notes?theme=editorial_paper&accent=rose")
        assertTrue(parsed is HolmDeepLink.GalleryTemplate)
        val g = parsed as HolmDeepLink.GalleryTemplate
        assertEquals("reading_notes", g.slug)
        assertEquals("editorial_paper", g.themeStyle)
        assertEquals("rose", g.accent)
        assertTrue(DeepLinkParser.isQrEncodableBlueprint("holm://gallery/reading_notes?theme=editorial_paper&accent=rose"))
    }

    @Test
    fun detectsTier2AndTier3BlueprintLimits() {
        val smallUri = "holm://blueprint?v=1&z=" + "a".repeat(200)
        val small = DeepLinkParser.parse(smallUri) as HolmDeepLink.BlueprintPayload
        assertFalse(small.exceedsQrLimit)
        assertTrue(DeepLinkParser.isQrEncodableBlueprint(smallUri))

        val hugeUri = "holm://blueprint?v=1&z=" + "a".repeat(MAX_QR_BLUEPRINT_URI_BYTES)
        val huge = DeepLinkParser.parse(hugeUri) as HolmDeepLink.BlueprintPayload
        assertTrue(huge.exceedsQrLimit)
        assertFalse(DeepLinkParser.isQrEncodableBlueprint(hugeUri))
    }

    @Test
    fun parsesClipboardBlueprintPrefix() {
        val parsed = DeepLinkParser.parse("holm-blueprint:abc123")
        assertTrue(parsed is HolmDeepLink.BlueprintPayload)
        val bp = parsed as HolmDeepLink.BlueprintPayload
        assertEquals("abc123", bp.compressedBase64Url)
        assertFalse(bp.exceedsQrLimit)
    }

    @Test
    fun parsesIslandAndPairingLinks() {
        val island = DeepLinkParser.parse("holm://island/caffeine_tracker?view=history") as HolmDeepLink.OpenIsland
        assertEquals("caffeine_tracker", island.islandId)
        assertEquals("history", island.viewId)

        val pair = DeepLinkParser.parse("holm://pair/v1?k=sample_key_token") as HolmDeepLink.SyncPairing
        assertEquals("holm://pair/v1?k=sample_key_token", pair.rawUri)
    }

    @Test
    fun rejectsMalformedOrUnsupportedScheme() {
        assertTrue(DeepLinkParser.parse("https://example.com") is HolmDeepLink.Unknown)
        assertTrue(DeepLinkParser.parse("holm://blueprint?v=1") is HolmDeepLink.Unknown)
        assertTrue(DeepLinkParser.parse("") is HolmDeepLink.Unknown)
    }
}
