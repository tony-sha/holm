import CoreGraphics
import Foundation
import ImageIO
import SwiftUI
import UniformTypeIdentifiers

#if canImport(ImagePlayground)
import ImagePlayground
#endif

// MARK: - Cover Request & Tier Result Models

/// Sanitized inputs for generating an island cover image across all 3 tiers.
/// Strictly NEVER includes real island record content.
public struct IslandCoverRequest: Sendable, Equatable, Hashable {
    public let title: String
    public let themeStyle: HolmThemeStyle
    public let accentName: String
    public let iconName: String
    /// Optional user-approved visual keywords (only used for Tier 1/2 after explicit confirmation).
    public let visualKeywords: String

    public init(
        title: String,
        themeStyle: HolmThemeStyle = .native,
        accentName: String = "blue",
        iconName: String = "sparkles",
        visualKeywords: String = ""
    ) {
        self.title = title.trimmingCharacters(in: .whitespacesAndNewlines)
        self.themeStyle = themeStyle
        self.accentName = accentName
        self.iconName = iconName
        self.visualKeywords = visualKeywords.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Builds a privacy-safe visual prompt containing ONLY title, theme aesthetic, and user keywords.
    public func sanitizedVisualPrompt() -> String {
        var parts: [String] = []
        if !title.isEmpty {
            parts.append("Minimalist cover illustration inspired by \"\(title)\"")
        } else {
            parts.append("Minimalist calm abstract cover illustration")
        }
        parts.append("\(themeStyle.englishName) aesthetic")
        parts.append("accent color \(accentName)")
        if !visualKeywords.isEmpty {
            parts.append(visualKeywords)
        }
        parts.append("no text overlay, clean composition")
        return parts.joined(separator: ", ")
    }
}

public enum CoverGenerationTier: String, Sendable, Equatable {
    case appleImagePlayground
    case modelHubImageApi
    case proceduralOffline
}

public struct GeneratedIslandCover: Sendable, Equatable {
    public let tier: CoverGenerationTier
    public let mainPngBytes: Data
    public let thumbJpegBytes: Data
    public let width: Int
    public let height: Int

    public init(
        tier: CoverGenerationTier,
        mainPngBytes: Data,
        thumbJpegBytes: Data,
        width: Int,
        height: Int
    ) {
        self.tier = tier
        self.mainPngBytes = mainPngBytes
        self.thumbJpegBytes = thumbJpegBytes
        self.width = width
        self.height = height
    }
}

public enum LocalVisualGeneratorError: Error, LocalizedError, Sendable, Equatable {
    case privacyConfirmationRequired
    case encodingFailed
    case modelHubUnavailable
    case exceedsBudget

    public var errorDescription: String? {
        switch self {
        case .privacyConfirmationRequired:
            return HolmKitL10n.isEnglish()
                ? "Please confirm before sending a visual description to your image service."
                : "调用外部生图前需要你先确认；不会发送任何小岛记录内容。"
        case .encodingFailed:
            return HolmKitL10n.isEnglish()
                ? "Couldn't render the cover image locally."
                : "本地生成封面失败，请重试。"
        case .modelHubUnavailable:
            return HolmKitL10n.isEnglish()
                ? "Image service is not configured — using offline cover instead."
                : "未配置生图服务，已自动切换为离线专属封面。"
        case .exceedsBudget:
            return HolmKitL10n.isEnglish()
                ? "Generated image exceeded the local size limit."
                : "生成的封面体积超出本地上限。"
        }
    }
}

/// Optional callback for Tier 2 Model Hub image generation.
/// Receives ONLY the sanitized prompt from `IslandCoverRequest.sanitizedVisualPrompt()`.
public typealias ModelHubImageGenerator = @Sendable (_ sanitizedPrompt: String) async throws -> Data

// MARK: - 3-Tier Zero-Crash Local Visual Generator

/// Generates EXIF-free island cover images and stores them locally for `IslandMeta.cover_attachment_id`.
///
/// 3-tier zero-crash degradation chain (keeps Rust core 100% zero-network):
/// 1. **Tier 1 (Apple native local)**: `#if canImport(ImagePlayground)` + `@available(macOS 15.1, iOS 18.1, *)`
///    + runtime `supportsImagePlayground == true`.
/// 2. **Tier 2 (Optional Model Hub API)**: strictly gated by explicit user privacy confirmation,
///    never passes real island record text — only title, theme style, and approved keywords.
/// 3. **Tier 3 (Offline procedural generator, default)**: deterministic zero-cost CoreGraphics
///    cover synthesized from title, theme style, accent color, and icon motif.
public enum LocalVisualGenerator {
    public static let defaultWidth: Int = 960
    public static let defaultHeight: Int = 540
    public static let maxMainBytes: Int = LocalMediaProcessor.maxMainImageBytes
    public static let maxThumbBytes: Int = LocalMediaProcessor.maxThumbImageBytes
    public static let maxThumbLongEdge: Int = 320

    /// Returns `true` when the current binary was built with `ImagePlayground` and runs on OS 18.1+/15.1+.
    /// Note: hardware capability (`Environment(\.supportsImagePlayground)`) must still be checked in SwiftUI.
    public static var isImagePlaygroundFrameworkAvailable: Bool {
        #if canImport(ImagePlayground)
        if #available(macOS 15.1, iOS 18.1, *) {
            return true
        }
        #endif
        return false
    }

    /// Runs the safe 3-tier fallback chain and returns metadata-free PNG + JPEG thumbnail bytes.
    public static func generateCover(
        request: IslandCoverRequest,
        tier1ImageData: Data? = nil,
        tier2Generator: ModelHubImageGenerator? = nil,
        tier2PrivacyConfirmed: Bool = false
    ) async -> GeneratedIslandCover {
        // Tier 1: bytes returned by native Apple ImagePlayground sheet (if supported and accepted).
        if let tier1ImageData,
           let sanitized = try? sanitizeAndPackage(rawImageData: tier1ImageData, tier: .appleImagePlayground)
        {
            return sanitized
        }

        // Tier 2: Optional Model Hub API — ONLY when user explicitly confirmed privacy card.
        if let tier2Generator, tier2PrivacyConfirmed {
            let safePrompt = request.sanitizedVisualPrompt()
            if let raw = try? await tier2Generator(safePrompt),
               let sanitized = try? sanitizeAndPackage(rawImageData: raw, tier: .modelHubImageApi)
            {
                return sanitized
            }
        }

        // Tier 3: Always-available offline deterministic procedural cover.
        return generateProceduralCover(request: request)
    }

    /// Invokes Tier 2 directly while enforcing the mandatory privacy confirmation guard.
    public static func generateTier2Cover(
        request: IslandCoverRequest,
        privacyConfirmed: Bool,
        generator: ModelHubImageGenerator
    ) async throws -> GeneratedIslandCover {
        guard privacyConfirmed else {
            throw LocalVisualGeneratorError.privacyConfirmationRequired
        }
        let safePrompt = request.sanitizedVisualPrompt()
        let raw = try await generator(safePrompt)
        return try sanitizeAndPackage(rawImageData: raw, tier: .modelHubImageApi)
    }

    /// Generates an EXIF-free procedural cover deterministically from `(title, themeStyle, accentName, iconName)`.
    public static func generateProceduralCover(
        request: IslandCoverRequest,
        width: Int = defaultWidth,
        height: Int = defaultHeight
    ) -> GeneratedIslandCover {
        let clampedW = max(160, min(width, 1280))
        let clampedH = max(120, min(height, 1280))
        let seed = stableHash("\(request.title)|\(request.themeStyle.rawValue)|\(request.accentName)|\(request.iconName)")
        let palette = paletteColors(theme: request.themeStyle, accentName: request.accentName)

        guard let ctx = CGContext(
            data: nil,
            width: clampedW,
            height: clampedH,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            // Ultra-safe minimal fallback bytes
            return fallbackTinyCover()
        }

        let w = CGFloat(clampedW)
        let h = CGFloat(clampedH)
        let bounds = CGRect(x: 0, y: 0, width: w, height: h)

        // 1. Base gradient
        if let gradient = CGGradient(
            colorsSpace: CGColorSpaceCreateDeviceRGB(),
            colors: [palette.start, palette.end] as CFArray,
            locations: [0.0, 1.0]
        ) {
            ctx.drawLinearGradient(
                gradient,
                start: CGPoint(x: 0, y: h),
                end: CGPoint(x: w, y: 0),
                options: []
            )
        } else {
            ctx.setFillColor(palette.start)
            ctx.fill(bounds)
        }

        // 2. Deterministic atmospheric orbs
        var rng = seed
        for i in 0..<3 {
            let rx = CGFloat(nextUnit(&rng)) * w
            let ry = CGFloat(nextUnit(&rng)) * h
            let radius = min(w, h) * CGFloat(0.28 + nextUnit(&rng) * 0.34)
            let orbColor = (i == 0 ? palette.accent : palette.highlight).copy(alpha: i == 0 ? 0.28 : 0.16)
            if let orbColor,
               let radial = CGGradient(
                   colorsSpace: CGColorSpaceCreateDeviceRGB(),
                   colors: [orbColor, orbColor.copy(alpha: 0.0) ?? orbColor] as CFArray,
                   locations: [0.0, 1.0]
               )
            {
                ctx.drawRadialGradient(
                    radial,
                    startCenter: CGPoint(x: rx, y: ry),
                    startRadius: 0,
                    endCenter: CGPoint(x: rx, y: ry),
                    endRadius: radius,
                    options: []
                )
            }
        }

        // 3. Theme-matched subtle geometric pattern
        ctx.saveGState()
        let patternMode = Int(seed % 4)
        let lineColor = palette.ink.copy(alpha: 0.10) ?? palette.accent
        ctx.setStrokeColor(lineColor)
        ctx.setFillColor(lineColor)
        if patternMode == 0 || request.themeStyle == .blueprintArch || request.themeStyle == .cyberTelemetry {
            let step: CGFloat = 36
            ctx.setLineWidth(1)
            var x: CGFloat = 0
            while x <= w {
                ctx.move(to: CGPoint(x: x, y: 0))
                ctx.addLine(to: CGPoint(x: x, y: h))
                x += step
            }
            var y: CGFloat = 0
            while y <= h {
                ctx.move(to: CGPoint(x: 0, y: y))
                ctx.addLine(to: CGPoint(x: w, y: y))
                y += step
            }
            ctx.strokePath()
        } else if patternMode == 1 || request.themeStyle == .editorialPaper || request.themeStyle == .washiJournal {
            let step: CGFloat = 28
            var y: CGFloat = step / 2
            while y < h {
                var x: CGFloat = step / 2
                while x < w {
                    ctx.fillEllipse(in: CGRect(x: x - 1.5, y: y - 1.5, width: 3, height: 3))
                    x += step
                }
                y += step
            }
        } else if patternMode == 2 {
            // Layered calm horizon arcs
            for layer in 0..<3 {
                let offsetY = h * CGFloat(0.18 + Double(layer) * 0.14)
                let waveAmp = h * CGFloat(0.05 + Double(layer) * 0.015)
                let phase = Double(nextUnit(&rng)) * .pi * 2
                ctx.beginPath()
                ctx.move(to: CGPoint(x: 0, y: 0))
                var px: CGFloat = 0
                while px <= w {
                    let t = Double(px / w) * .pi * 2 + phase
                    let py = offsetY + CGFloat(sin(t)) * waveAmp
                    ctx.addLine(to: CGPoint(x: px, y: py))
                    px += 16
                }
                ctx.addLine(to: CGPoint(x: w, y: 0))
                ctx.closePath()
                let fill = (layer == 2 ? palette.accent : palette.ink).copy(alpha: 0.07 + CGFloat(layer) * 0.03)
                ctx.setFillColor(fill ?? lineColor)
                ctx.fillPath()
            }
        } else {
            // Crisp diagonal drafting lines
            ctx.setLineWidth(1.2)
            let step: CGFloat = 34
            var x: CGFloat = -h
            while x <= w + h {
                ctx.move(to: CGPoint(x: x, y: 0))
                ctx.addLine(to: CGPoint(x: x + h * 0.7, y: h))
                x += step
            }
            ctx.strokePath()
        }
        ctx.restoreGState()

        // 4. Minimal geometric center emblem keyed by icon hash
        let emblemSize = min(w, h) * 0.24
        let center = CGPoint(x: w / 2, y: h / 2)
        ctx.saveGState()
        let ringRect = CGRect(
            x: center.x - emblemSize,
            y: center.y - emblemSize,
            width: emblemSize * 2,
            height: emblemSize * 2
        )
        ctx.setFillColor((palette.accent.copy(alpha: 0.18)) ?? palette.accent)
        ctx.fillEllipse(in: ringRect)
        ctx.setStrokeColor((palette.ink.copy(alpha: 0.24)) ?? palette.ink)
        ctx.setLineWidth(2)
        ctx.strokeEllipse(in: ringRect.insetBy(dx: 10, dy: 10))
        ctx.restoreGState()

        guard let cgImage = ctx.makeImage(),
              let pngData = encodeMetadataFreePng(image: cgImage),
              let thumbData = encodeWhiteBackedJpegThumbnail(image: cgImage, maxLongEdge: maxThumbLongEdge)
        else {
            return fallbackTinyCover()
        }

        return GeneratedIslandCover(
            tier: .proceduralOffline,
            mainPngBytes: pngData,
            thumbJpegBytes: thumbData,
            width: cgImage.width,
            height: cgImage.height
        )
    }

    /// Re-encodes any raw image into a metadata-free PNG + white-backed JPEG thumbnail
    /// compatible with Rust `store_media_attachment_files`.
    public static func sanitizeAndPackage(
        rawImageData: Data,
        tier: CoverGenerationTier
    ) throws -> GeneratedIslandCover {
        guard !rawImageData.isEmpty,
              let source = CGImageSourceCreateWithData(rawImageData as CFData, nil),
              CGImageSourceGetCount(source) > 0
        else {
            throw LocalVisualGeneratorError.encodingFailed
        }
        let thumbOpts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: 1280,
        ]
        guard let mainImage = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOpts as CFDictionary),
              let pngData = encodeMetadataFreePng(image: mainImage),
              pngData.count <= maxMainBytes,
              let thumbData = encodeWhiteBackedJpegThumbnail(image: mainImage, maxLongEdge: maxThumbLongEdge),
              thumbData.count <= maxThumbBytes
        else {
            throw LocalVisualGeneratorError.exceedsBudget
        }
        return GeneratedIslandCover(
            tier: tier,
            mainPngBytes: pngData,
            thumbJpegBytes: thumbData,
            width: mainImage.width,
            height: mainImage.height
        )
    }

    /// Stores a generated cover into local `media_attachments` and returns its 64-hex `attachmentId`
    /// (for persistence inside `IslandMeta.cover_attachment_id`).
    public static func saveCoverAttachment(
        _ cover: GeneratedIslandCover,
        attachmentsRoot: String,
        engine: any HolmEngineClient,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws -> String {
        let meta = try await engine.saveMediaAttachment(
            attachmentsRoot: attachmentsRoot,
            mainBytes: cover.mainPngBytes,
            thumbBytes: cover.thumbJpegBytes,
            width: UInt32(cover.width),
            height: UInt32(cover.height),
            nowMs: nowMs
        )
        return meta.attachmentId
    }

    /// Produces a deterministic `meta.update` patch operation writing `IslandMeta.cover_attachment_id`.
    public static func makeCoverAttachmentMetaPatchJson(attachmentId: String) -> String? {
        guard LocalMediaProcessor.isValidAttachmentId(attachmentId) else { return nil }
        let op: [String: Any] = [
            "op": "meta.update",
            "patch": [
                "cover_attachment_id": attachmentId,
            ],
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: op, options: [.sortedKeys]),
              let str = String(data: data, encoding: .utf8)
        else {
            return nil
        }
        return str
    }

    // MARK: - Metadata-Free ImageIO Encoding

    private static func encodeMetadataFreePng(image: CGImage) -> Data? {
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(
            output,
            UTType.png.identifier as CFString,
            1,
            nil
        ) else {
            return nil
        }
        // Deliberately pass nil properties, then strip any synthetic metadata chunks
        // (macOS 15 ImageIO may still emit an `eXIf` chunk even with nil properties).
        CGImageDestinationAddImage(destination, image, nil)
        guard CGImageDestinationFinalize(destination) else { return nil }
        return stripPngMetadataChunks(output as Data)
    }

    /// Removes `eXIf`, `tEXt`, `iTXt`, and `zTXt` chunks from a PNG byte stream while preserving
    /// image data, color profile, transparency, and framing chunks intact.
    private static func stripPngMetadataChunks(_ data: Data) -> Data {
        let signature: [UInt8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
        let bytes = [UInt8](data)
        guard bytes.count >= signature.count, Array(bytes.prefix(8)) == signature else {
            return data
        }
        let forbidden: Set<String> = ["eXIf", "tEXt", "iTXt", "zTXt"]
        var out = Data()
        out.reserveCapacity(bytes.count)
        out.append(contentsOf: signature)

        var offset = 8
        while offset + 12 <= bytes.count {
            let length = (Int(bytes[offset]) << 24)
                | (Int(bytes[offset + 1]) << 16)
                | (Int(bytes[offset + 2]) << 8)
                | Int(bytes[offset + 3])
            let chunkEnd = offset + 12 + length
            guard length >= 0, chunkEnd <= bytes.count else {
                return data
            }
            let typeBytes = bytes[(offset + 4)..<(offset + 8)]
            let chunkType = String(bytes: typeBytes, encoding: .ascii) ?? ""
            if !forbidden.contains(chunkType) {
                out.append(contentsOf: bytes[offset..<chunkEnd])
            }
            offset = chunkEnd
            if chunkType == "IEND" {
                break
            }
        }
        return out
    }

    private static func encodeWhiteBackedJpegThumbnail(image: CGImage, maxLongEdge: Int) -> Data? {
        let longEdge = max(image.width, image.height)
        guard longEdge > 0 else { return nil }
        let scale = min(1.0, CGFloat(maxLongEdge) / CGFloat(longEdge))
        let targetW = max(1, Int((CGFloat(image.width) * scale).rounded()))
        let targetH = max(1, Int((CGFloat(image.height) * scale).rounded()))

        guard let ctx = CGContext(
            data: nil,
            width: targetW,
            height: targetH,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
        ) else {
            return nil
        }

        // White background guarantees clean JPEG even if source PNG has alpha transparency.
        ctx.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: targetW, height: targetH))
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: targetW, height: targetH))
        guard let flattened = ctx.makeImage() else { return nil }

        for quality in [0.76, 0.62, 0.48, 0.36] as [CGFloat] {
            let output = NSMutableData()
            guard let destination = CGImageDestinationCreateWithData(
                output,
                UTType.jpeg.identifier as CFString,
                1,
                nil
            ) else {
                return nil
            }
            let props: [CFString: Any] = [
                kCGImageDestinationLossyCompressionQuality: quality,
            ]
            CGImageDestinationAddImage(destination, flattened, props as CFDictionary)
            guard CGImageDestinationFinalize(destination) else { return nil }
            if output.length <= maxThumbBytes {
                return output as Data
            }
        }
        return nil
    }

    // MARK: - Deterministic Palette & PRNG Helpers

    private struct CoverPalette {
        let start: CGColor
        let end: CGColor
        let accent: CGColor
        let highlight: CGColor
        let ink: CGColor
    }

    private static func rgb(_ r: CGFloat, _ g: CGFloat, _ b: CGFloat, _ a: CGFloat = 1.0) -> CGColor {
        CGColor(colorSpace: CGColorSpaceCreateDeviceRGB(), components: [r, g, b, a])
            ?? CGColor(red: r, green: g, blue: b, alpha: a)
    }

    private static func accentRgb(_ name: String) -> CGColor {
        switch name.lowercased() {
        case "amber", "orange", "terracotta": return rgb(0.90, 0.52, 0.22)
        case "emerald", "green", "sage", "moss": return rgb(0.18, 0.62, 0.44)
        case "rose", "pink", "coral": return rgb(0.84, 0.34, 0.44)
        case "violet", "purple", "indigo": return rgb(0.42, 0.34, 0.80)
        case "teal", "cyan", "mint": return rgb(0.12, 0.58, 0.62)
        case "slate", "gray", "mono": return rgb(0.36, 0.40, 0.46)
        default: return rgb(0.20, 0.48, 0.88)
        }
    }

    private static func paletteColors(theme: HolmThemeStyle, accentName: String) -> CoverPalette {
        let accent = accentRgb(accentName)
        switch theme {
        case .cyberTelemetry, .filmStudio:
            return CoverPalette(
                start: rgb(0.08, 0.10, 0.14),
                end: rgb(0.14, 0.17, 0.24),
                accent: accent,
                highlight: rgb(0.90, 0.94, 1.0),
                ink: rgb(0.92, 0.95, 0.98)
            )
        case .editorialPaper, .washiJournal, .warmClay:
            return CoverPalette(
                start: rgb(0.97, 0.94, 0.88),
                end: rgb(0.91, 0.87, 0.79),
                accent: accent,
                highlight: rgb(1.0, 0.98, 0.94),
                ink: rgb(0.22, 0.18, 0.14)
            )
        case .blueprintArch:
            return CoverPalette(
                start: rgb(0.09, 0.24, 0.44),
                end: rgb(0.14, 0.34, 0.58),
                accent: rgb(0.68, 0.88, 1.0),
                highlight: rgb(1.0, 1.0, 1.0),
                ink: rgb(0.90, 0.96, 1.0)
            )
        case .botanicalZen:
            return CoverPalette(
                start: rgb(0.91, 0.95, 0.91),
                end: rgb(0.82, 0.89, 0.83),
                accent: accent,
                highlight: rgb(0.98, 1.0, 0.96),
                ink: rgb(0.16, 0.24, 0.18)
            )
        case .einkMono:
            return CoverPalette(
                start: rgb(0.95, 0.95, 0.94),
                end: rgb(0.87, 0.87, 0.85),
                accent: rgb(0.20, 0.20, 0.20),
                highlight: rgb(1.0, 1.0, 1.0),
                ink: rgb(0.10, 0.10, 0.10)
            )
        default:
            return CoverPalette(
                start: rgb(0.94, 0.96, 0.99),
                end: rgb(0.86, 0.90, 0.96),
                accent: accent,
                highlight: rgb(1.0, 1.0, 1.0),
                ink: rgb(0.16, 0.20, 0.28)
            )
        }
    }

    private static func stableHash(_ text: String) -> UInt64 {
        var hash: UInt64 = 14_695_981_039_346_656_037
        for b in text.utf8 {
            hash ^= UInt64(b)
            hash &*= 1_099_511_628_211
        }
        return hash
    }

    private static func nextUnit(_ state: inout UInt64) -> Double {
        state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
        return Double((state >> 33) & 0x7FFF_FFFF) / Double(0x7FFF_FFFF)
    }

    private static func fallbackTinyCover() -> GeneratedIslandCover {
        GeneratedIslandCover(
            tier: .proceduralOffline,
            mainPngBytes: Data(),
            thumbJpegBytes: Data(),
            width: 0,
            height: 0
        )
    }
}

// MARK: - SwiftUI Bridge (Triple-Guarded ImagePlayground + Tier 2 Privacy Confirmation)

/// Renders the cover creation controls with compile-time, availability, and runtime checks for
/// `ImagePlayground`, plus a mandatory privacy confirmation prompt before any Tier 2 API call.
public struct IslandCoverGeneratorControls: View {
    public let request: IslandCoverRequest
    public let hasTier2ImageApi: Bool
    public let onGenerateProcedural: () -> Void
    public let onTier1ImageReady: ((Data) -> Void)?
    public let onTier2Confirmed: ((IslandCoverRequest) -> Void)?

    @State private var isPrivacySheetPresented: Bool = false

    public init(
        request: IslandCoverRequest,
        hasTier2ImageApi: Bool = false,
        onGenerateProcedural: @escaping () -> Void,
        onTier1ImageReady: ((Data) -> Void)? = nil,
        onTier2Confirmed: ((IslandCoverRequest) -> Void)? = nil
    ) {
        self.request = request
        self.hasTier2ImageApi = hasTier2ImageApi
        self.onGenerateProcedural = onGenerateProcedural
        self.onTier1ImageReady = onTier1ImageReady
        self.onTier2Confirmed = onTier2Confirmed
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            #if canImport(ImagePlayground)
            if #available(macOS 15.1, iOS 18.1, *), let onTier1ImageReady {
                ImagePlaygroundCoverButton(
                    prompt: request.sanitizedVisualPrompt(),
                    onImageReady: onTier1ImageReady
                )
            }
            #endif

            if hasTier2ImageApi, onTier2Confirmed != nil {
                Button {
                    isPrivacySheetPresented = true
                } label: {
                    Label(
                        isEnglish ? "Generate with Image Service…" : "使用生图服务生成…",
                        systemImage: "wand.and.stars"
                    )
                }
                .buttonStyle(.bordered)
            }

            Button {
                onGenerateProcedural()
            } label: {
                Label(
                    isEnglish ? "Generate Offline Cover" : "生成离线专属封面",
                    systemImage: "paintpalette"
                )
            }
            .buttonStyle(.bordered)
        }
        .sheet(isPresented: $isPrivacySheetPresented) {
            Tier2CoverPrivacySheet(
                request: request,
                onConfirm: {
                    isPrivacySheetPresented = false
                    onTier2Confirmed?(request)
                },
                onCancel: {
                    isPrivacySheetPresented = false
                }
            )
        }
    }
}

#if canImport(ImagePlayground)
@available(macOS 15.1, iOS 18.1, *)
private struct ImagePlaygroundCoverButton: View {
    let prompt: String
    let onImageReady: (Data) -> Void

    @Environment(\.supportsImagePlayground) private var supportsImagePlayground
    @State private var isPresented: Bool = false

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    var body: some View {
        if supportsImagePlayground {
            Button {
                isPresented = true
            } label: {
                Label(
                    isEnglish ? "Create Local Cover" : "本机生成专属封面",
                    systemImage: "sparkles.rectangle.stack"
                )
            }
            .buttonStyle(.borderedProminent)
            .imagePlaygroundSheet(isPresented: $isPresented, concept: prompt) { url in
                if let data = try? Data(contentsOf: url) {
                    onImageReady(data)
                }
            }
        }
    }
}
#endif

/// Mandatory privacy gate before calling any Tier 2 image API.
/// Clearly guarantees zero real island record text is transmitted.
public struct Tier2CoverPrivacySheet: View {
    public let request: IslandCoverRequest
    public let onConfirm: () -> Void
    public let onCancel: () -> Void

    public init(
        request: IslandCoverRequest,
        onConfirm: @escaping () -> Void,
        onCancel: @escaping () -> Void
    ) {
        self.request = request
        self.onConfirm = onConfirm
        self.onCancel = onCancel
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    public var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    Image(systemName: "hand.raised.fill")
                        .font(.title2)
                        .foregroundStyle(DesignTokens.toneColor(.warning))
                    Text(isEnglish ? "Privacy Check" : "隐私确认")
                        .font(.headline)
                }

                Text(
                    isEnglish
                        ? "Only the style description below will be sent. None of your island records, notes, or photos are ever included."
                        : "仅会发送下方画面描述词，绝不会发送任何小岛记录、备注或照片。"
                )
                .font(.callout)
                .foregroundStyle(.secondary)

                Text(request.sanitizedVisualPrompt())
                    .font(.callout)
                    .padding(DesignTokens.Spacing.md)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
                    .overlay(
                        RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                            .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                    )

                Spacer(minLength: 0)

                HStack {
                    Button(isEnglish ? "Cancel" : "取消") {
                        onCancel()
                    }
                    .buttonStyle(.bordered)
                    Spacer()
                    Button(isEnglish ? "Confirm & Generate" : "确认并生成") {
                        onConfirm()
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
            .padding(DesignTokens.Spacing.lg)
            .navigationTitle(isEnglish ? "Generate Cover" : "生成封面")
        }
        #if os(macOS)
        .frame(minWidth: 420, minHeight: 280)
        #endif
    }
}
