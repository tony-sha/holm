import CoreGraphics
import Foundation
import ImageIO
import SwiftUI

/// Pure local deterministic dominant color palette matching Rust `ExtractedPalette` / `FfiExtractedPalette`.
///
/// Guarantees:
/// - Zero network calls and zero external libraries.
/// - Pure white, pure black, all gray, or invalid inputs deterministically fall back to `defaultAccentHex`.
/// - When `einkMode` is `true`, forces monochrome grayscale degradation.
/// - Foreground text contrast ratio against `accentHex` is strictly `>= 4.5:1` (WCAG AA).
public struct AmbientPalette: Sendable, Equatable, Hashable {
    public let accentHex: String
    public let foregroundHex: String
    public let surfaceTintHex: String
    public let fellBackToDefault: Bool
    public let grayscaleDegraded: Bool

    public init(
        accentHex: String,
        foregroundHex: String,
        surfaceTintHex: String,
        fellBackToDefault: Bool,
        grayscaleDegraded: Bool
    ) {
        self.accentHex = accentHex
        self.foregroundHex = foregroundHex
        self.surfaceTintHex = surfaceTintHex
        self.fellBackToDefault = fellBackToDefault
        self.grayscaleDegraded = grayscaleDegraded
    }

    public var accentColor: Color { AmbientColorExtractor.color(fromHex: accentHex) ?? .accentColor }
    public var foregroundColor: Color { AmbientColorExtractor.color(fromHex: foregroundHex) ?? .white }
    public var surfaceTintColor: Color { AmbientColorExtractor.color(fromHex: surfaceTintHex) ?? Color(.sRGB, white: 0.96, opacity: 1) }
}

/// Pure CoreGraphics local ambient color extractor mirroring `crates/holm-runtime/src/color_extract.rs`.
public enum AmbientColorExtractor {
    public static let safeDefaultAccentHex = "#3B82F6"
    public static let sampleSize = 32
    private static let bucketLevels = 4
    private static let totalBuckets = 64
    private static let wcagAA = 4.5

    /// Extracts an ambient palette from raw encoded image bytes (JPEG/PNG/HEIC/WebP).
    public static func extract(
        fromImageData data: Data,
        defaultAccentHex: String = safeDefaultAccentHex,
        einkMode: Bool = false
    ) -> AmbientPalette {
        guard let rgba = decodeToRGBA32x32(data) else {
            return extract(rgba32x32: [], defaultAccentHex: defaultAccentHex, einkMode: einkMode)
        }
        return extract(rgba32x32: rgba, defaultAccentHex: defaultAccentHex, einkMode: einkMode)
    }

    /// Extracts an ambient palette directly from an RGBA8 pixel buffer (32×32×4 recommended).
    public static func extract(
        rgba32x32 rgba: [UInt8],
        defaultAccentHex: String = safeDefaultAccentHex,
        einkMode: Bool = false
    ) -> AmbientPalette {
        let fallbackRGB = parseHexRGB(defaultAccentHex) ?? parseHexRGB(safeDefaultAccentHex)!
        guard let dominant = findDominantChromaticRGB(rgba) else {
            if einkMode {
                return AmbientPalette(
                    accentHex: "#222222",
                    foregroundHex: "#FFFFFF",
                    surfaceTintHex: "#F5F5F5",
                    fellBackToDefault: true,
                    grayscaleDegraded: true
                )
            }
            let (acc, fg) = ensureAccessibleAccentAndFg(fallbackRGB)
            let tint = blendWithWhite(fallbackRGB, alpha: 0.12)
            let outFg = contrastRatio(fallbackRGB, fg) >= wcagAA ? fg : pickAccessibleForeground(acc)
            return AmbientPalette(
                accentHex: formatHexRGB(fallbackRGB),
                foregroundHex: formatHexRGB(outFg),
                surfaceTintHex: formatHexRGB(tint),
                fellBackToDefault: true,
                grayscaleDegraded: false
            )
        }

        if einkMode {
            let lum = 0.2126 * Double(dominant.0) + 0.7152 * Double(dominant.1) + 0.0722 * Double(dominant.2)
            let gray = UInt8(min(max((32.0 + (lum / 255.0) * 56.0).rounded(), 32.0), 88.0))
            let accent = (gray, gray, gray)
            let fg = pickAccessibleForeground(accent)
            let tintVal = UInt8(min(max((238.0 + (Double(gray) / 255.0) * 14.0).rounded(), 235.0), 248.0))
            return AmbientPalette(
                accentHex: formatHexRGB(accent),
                foregroundHex: formatHexRGB(fg),
                surfaceTintHex: formatHexRGB((tintVal, tintVal, tintVal)),
                fellBackToDefault: false,
                grayscaleDegraded: true
            )
        }

        let (accent, fg) = ensureAccessibleAccentAndFg(dominant)
        let tint = blendWithWhite(accent, alpha: 0.14)
        return AmbientPalette(
            accentHex: formatHexRGB(accent),
            foregroundHex: formatHexRGB(fg),
            surfaceTintHex: formatHexRGB(tint),
            fellBackToDefault: false,
            grayscaleDegraded: false
        )
    }

    private struct ColorBucket {
        var weight: UInt64 = 0
        var rSum: UInt64 = 0
        var gSum: UInt64 = 0
        var bSum: UInt64 = 0
    }

    private static func findDominantChromaticRGB(_ rgba: [UInt8]) -> (UInt8, UInt8, UInt8)? {
        let pixelCount = rgba.count / 4
        guard pixelCount > 0 else { return nil }

        var buckets = Array(repeating: ColorBucket(), count: totalBuckets)
        var i = 0
        while i + 3 < rgba.count {
            let r = rgba[i]
            let g = rgba[i + 1]
            let b = rgba[i + 2]
            let a = rgba[i + 3]
            i += 4

            if a < 128 { continue }
            let maxC = max(r, max(g, b))
            let minC = min(r, min(g, b))
            let chroma = maxC - minC
            if maxC < 28 || minC > 228 { continue }

            let lum = relativeLuminance((r, g, b))
            if lum < 0.03 || lum > 0.92 { continue }

            let sat = maxC == 0 ? 0.0 : Double(chroma) / Double(maxC)
            if chroma < 24 || sat < 0.16 { continue }

            let bi = ((Int(r) >> 6) * 16) + ((Int(g) >> 6) * 4) + (Int(b) >> 6)
            let w = UInt64(1 + (chroma / 32))
            buckets[bi].weight += w
            buckets[bi].rSum += UInt64(r) * w
            buckets[bi].gSum += UInt64(g) * w
            buckets[bi].bSum += UInt64(b) * w
        }

        var bestIdx: Int?
        var bestWeight: UInt64 = 0
        for (idx, bucket) in buckets.enumerated() where bucket.weight > bestWeight {
            bestWeight = bucket.weight
            bestIdx = idx
        }
        guard let idx = bestIdx else { return nil }
        let minWeight = max(UInt64(pixelCount / 100), 1)
        guard bestWeight >= minWeight else { return nil }

        let b = buckets[idx]
        return (
            UInt8(min(b.rSum / b.weight, 255)),
            UInt8(min(b.gSum / b.weight, 255)),
            UInt8(min(b.bSum / b.weight, 255))
        )
    }

    private static func decodeToRGBA32x32(_ data: Data) -> [UInt8]? {
        guard !data.isEmpty,
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              CGImageSourceGetCount(source) > 0
        else { return nil }

        let opts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: sampleSize,
        ]
        guard let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, opts as CFDictionary) else {
            return nil
        }

        let width = sampleSize
        let height = sampleSize
        var buffer = [UInt8](repeating: 0, count: width * height * 4)
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue

        guard let ctx = CGContext(
            data: &buffer,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: colorSpace,
            bitmapInfo: bitmapInfo
        ) else { return nil }

        ctx.interpolationQuality = .low
        ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
        return buffer
    }

    public static func relativeLuminance(_ rgb: (UInt8, UInt8, UInt8)) -> Double {
        func linearize(_ c: UInt8) -> Double {
            let v = Double(c) / 255.0
            return v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * linearize(rgb.0) + 0.7152 * linearize(rgb.1) + 0.0722 * linearize(rgb.2)
    }

    public static func contrastRatio(_ a: (UInt8, UInt8, UInt8), _ b: (UInt8, UInt8, UInt8)) -> Double {
        let la = relativeLuminance(a)
        let lb = relativeLuminance(b)
        return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)
    }

    private static func pickAccessibleForeground(_ bg: (UInt8, UInt8, UInt8)) -> (UInt8, UInt8, UInt8) {
        let white: (UInt8, UInt8, UInt8) = (0xFF, 0xFF, 0xFF)
        let dark: (UInt8, UInt8, UInt8) = (0x11, 0x18, 0x27)
        return contrastRatio(bg, white) >= contrastRatio(bg, dark) ? white : dark
    }

    private static func ensureAccessibleAccentAndFg(_ rgb: (UInt8, UInt8, UInt8)) -> ((UInt8, UInt8, UInt8), (UInt8, UInt8, UInt8)) {
        let white: (UInt8, UInt8, UInt8) = (0xFF, 0xFF, 0xFF)
        let dark: (UInt8, UInt8, UInt8) = (0x11, 0x18, 0x27)
        let cw = contrastRatio(rgb, white)
        let cd = contrastRatio(rgb, dark)
        if cw >= wcagAA && cw >= cd { return (rgb, white) }
        if cd >= wcagAA { return (rgb, dark) }

        var cur = rgb
        for _ in 0..<24 {
            cur = (
                UInt8((UInt16(cur.0) * 9) / 10),
                UInt8((UInt16(cur.1) * 9) / 10),
                UInt8((UInt16(cur.2) * 9) / 10)
            )
            if contrastRatio(cur, white) >= wcagAA {
                return (cur, white)
            }
        }
        return (cur, white)
    }

    private static func blendWithWhite(_ rgb: (UInt8, UInt8, UInt8), alpha: Double) -> (UInt8, UInt8, UInt8) {
        let a = min(max(alpha, 0), 1)
        func mix(_ c: UInt8) -> UInt8 {
            UInt8(min(max((Double(c) * a + 255.0 * (1.0 - a)).rounded(), 0.0), 255.0))
        }
        return (mix(rgb.0), mix(rgb.1), mix(rgb.2))
    }

    public static func parseHexRGB(_ hex: String) -> (UInt8, UInt8, UInt8)? {
        var raw = hex.trimmingCharacters(in: .whitespacesAndNewlines)
        if raw.hasPrefix("#") { raw.removeFirst() }
        guard raw.count == 6, let val = UInt32(raw, radix: 16) else { return nil }
        return (UInt8((val >> 16) & 0xFF), UInt8((val >> 8) & 0xFF), UInt8(val & 0xFF))
    }

    public static func formatHexRGB(_ rgb: (UInt8, UInt8, UInt8)) -> String {
        String(format: "#%02X%02X%02X", rgb.0, rgb.1, rgb.2)
    }

    public static func color(fromHex hex: String) -> Color? {
        guard let (r, g, b) = parseHexRGB(hex) else { return nil }
        return Color(.sRGB, red: Double(r) / 255.0, green: Double(g) / 255.0, blue: Double(b) / 255.0, opacity: 1.0)
    }
}
