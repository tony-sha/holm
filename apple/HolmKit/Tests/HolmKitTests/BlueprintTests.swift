import Foundation
import ImageIO
import Testing
@testable import HolmKit

@Suite("Blueprint URL Parser & Poster Renderer")
struct BlueprintTests {
    @Test("Parses Tier 1 gallery deep link with validated theme and accent")
    func parsesTier1GalleryLink() {
        let parsed = BlueprintURLParser.parse("holm://gallery/reading_notes?theme=editorial_paper&accent=brown")
        #expect(parsed == .galleryTemplate(slug: "reading_notes", theme: .editorialPaper, accent: "brown"))

        // Unknown theme / accent fall back to nil safely without failing slug parsing.
        let sanitized = BlueprintURLParser.parse("holm://gallery/minimal_habits?theme=evil_css&accent=not_a_color")
        #expect(sanitized == .galleryTemplate(slug: "minimal_habits", theme: nil, accent: nil))
    }

    @Test("Parses Tier 2 blueprint URI and rejects unsupported versions")
    func parsesTier2BlueprintUri() {
        let ok = BlueprintURLParser.parse("holm://blueprint?v=1&z=abcDEF_123-xyz")
        #expect(ok == .compactBlueprint(encodedDeflateBase64Url: "abcDEF_123-xyz", originalInput: "holm://blueprint?v=1&z=abcDEF_123-xyz"))

        let badVersion = BlueprintURLParser.parse("holm://blueprint?v=2&z=abcDEF")
        #expect(badVersion == nil)

        let badChars = BlueprintURLParser.parse("holm://blueprint?v=1&z=not+base64/url=")
        #expect(badChars == nil)
    }

    @Test("Parses clipboard holm-blueprint prefix and island reminder deep links")
    func parsesClipboardAndIslandLink() {
        let clip = BlueprintURLParser.parse("holm-blueprint:xyz_012-ABC")
        #expect(clip == .compactBlueprint(encodedDeflateBase64Url: "xyz_012-ABC", originalInput: "holm-blueprint:xyz_012-ABC"))

        let nav = BlueprintURLParser.parse("holm://island/reading_notes?view=home")
        #expect(nav == .islandDeepLink(islandId: "reading_notes", viewId: "home"))
    }

    @Test("Classifies three-tier QR threshold honestly at 1400 bytes")
    func classifiesThreeTiers() {
        #expect(BlueprintURLParser.classifyTier(isGalleryTemplate: true, uriByteLen: 64) == .tier1Gallery)
        #expect(BlueprintURLParser.classifyTier(isGalleryTemplate: false, uriByteLen: 1_400) == .tier2CompactQr)
        #expect(BlueprintURLParser.classifyTier(isGalleryTemplate: false, uriByteLen: 1_401) == .tier3Fallback)

        // BlueprintCardData strictly strips qrPayload when Tier 3 or > 1400 bytes.
        let card = BlueprintCardData(
            tier: .tier2CompactQr,
            islandId: "complex_island",
            islandName: "Complex",
            qrPayload: "holm://blueprint?v=1&z=should_be_dropped",
            clipboardPayload: "holm-blueprint:abc",
            uriByteLen: 1_850
        )
        #expect(card.qrPayload == nil)
    }

    @Test("Renders 1080x1440 PNG poster for Tier 1 QR and Tier 3 honest fallback")
    @MainActor
    func rendersPosterPNGs() {
        let tier1 = BlueprintCardData(
            tier: .tier1Gallery,
            islandId: "reading_notes",
            islandName: "纸墨志读书笔记",
            subtitle: "衬线排版与每日 21:00 节律提醒",
            themeStyle: .editorialPaper,
            accentName: "brown",
            qrPayload: "holm://gallery/reading_notes?theme=editorial_paper&accent=brown",
            clipboardPayload: "holm://gallery/reading_notes?theme=editorial_paper&accent=brown",
            uriByteLen: 68,
            entityCount: 1,
            viewCount: 3,
            reminderCount: 1
        )
        let tier1Png = BlueprintPosterRenderer.renderPNG(data: tier1, isEnglish: false)
        #expect(tier1Png != nil)
        if let png = tier1Png,
           let src = CGImageSourceCreateWithData(png as CFData, nil),
           let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any] {
            #expect(props[kCGImagePropertyPixelWidth] as? Int == 1080)
            #expect(props[kCGImagePropertyPixelHeight] as? Int == 1440)
        } else {
            Issue.record("Failed to inspect rendered Tier 1 poster PNG dimensions")
        }

        let tier3 = BlueprintCardData(
            tier: .tier3Fallback,
            islandId: "caffeine_tracker",
            islandName: "Caffeine Tracker",
            subtitle: "5h half-life decay",
            themeStyle: .cyberTelemetry,
            accentName: "teal",
            qrPayload: nil,
            clipboardPayload: "holm-blueprint:sample_payload",
            uriByteLen: 3_365,
            entityCount: 1,
            viewCount: 3,
            reminderCount: 1
        )
        let tier3Png = BlueprintPosterRenderer.renderPNG(data: tier3, isEnglish: true)
        #expect(tier3Png != nil)
        if let png = tier3Png,
           let src = CGImageSourceCreateWithData(png as CFData, nil),
           let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any] {
            #expect(props[kCGImagePropertyPixelWidth] as? Int == 1080)
            #expect(props[kCGImagePropertyPixelHeight] as? Int == 1440)
        } else {
            Issue.record("Failed to inspect rendered Tier 3 poster PNG dimensions")
        }
    }
}
