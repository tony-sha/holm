import Foundation
import SwiftUI

/// Honest three-tier adaptive blueprint distribution level mirroring Rust `BlueprintTier`.
public enum BlueprintTier: String, Codable, Sendable, Equatable {
    /// Official / gallery template short deep link (~60 B, QR Version 4).
    case tier1Gallery = "tier1_gallery"
    /// Compact custom island whose URI fits within `<= 1,400 B` for scannable offline QR.
    case tier2CompactQr = "tier2_compact_qr"
    /// Complex custom island (`> 1,400 B`): omits QR code and guides file/clipboard clone.
    case tier3Fallback = "tier3_fallback"

    public func badgeText(isEnglish: Bool) -> String {
        switch self {
        case .tier1Gallery:
            return isEnglish ? "Template Link · Scan to Clone" : "官方模板 · 扫码即用"
        case .tier2CompactQr:
            return isEnglish ? "Offline Blueprint · Scan to Clone" : "离线蓝图 · 扫码克隆"
        case .tier3Fallback:
            return isEnglish ? "Full Blueprint · Share File" : "完整蓝图 · 导出文件分享"
        }
    }
}

/// Curated 6-theme visual palette aligned with Holm v0.3.0 Design v2 §6.2 (WCAG AA >= 4.5:1).
public enum BlueprintThemeStyle: String, CaseIterable, Codable, Sendable, Equatable {
    case native
    case editorialPaper = "editorial_paper"
    case swissBrutal = "swiss_brutal"
    case cyberTelemetry = "cyber_telemetry"
    case bentoGlass = "bento_glass"
    case einkMono = "eink_mono"

    public func displayName(isEnglish: Bool) -> String {
        switch self {
        case .native:
            return isEnglish ? "Native Minimal" : "原声极简"
        case .editorialPaper:
            return isEnglish ? "Editorial Paper" : "纸墨志"
        case .swissBrutal:
            return isEnglish ? "Swiss Brutal" : "波普野兽派"
        case .cyberTelemetry:
            return isEnglish ? "Cyber Telemetry" : "暗夜遥测"
        case .bentoGlass:
            return isEnglish ? "Bento Glass" : "柔光玻璃"
        case .einkMono:
            return isEnglish ? "E-Ink Mono" : "墨水屏"
        }
    }

    public var posterPalette: BlueprintPosterPalette {
        switch self {
        case .native:
            return BlueprintPosterPalette(
                canvas: Color(hex: 0xF5F5F7),
                card: Color.white,
                ink: Color(hex: 0x1D1D1F),
                muted: Color(hex: 0x515154),
                accent: Color(hex: 0x0071E3),
                border: Color(hex: 0xD2D2D7),
                cornerRadius: 24,
                usesMonospace: false,
                usesSerif: false,
                hardBorder: false
            )
        case .editorialPaper:
            return BlueprintPosterPalette(
                canvas: Color(hex: 0xF6F1E7),
                card: Color(hex: 0xFBF8F1),
                ink: Color(hex: 0x231F1A),
                muted: Color(hex: 0x5E564B),
                accent: Color(hex: 0x8C3B2B),
                border: Color(hex: 0xD8CFC0),
                cornerRadius: 8,
                usesMonospace: false,
                usesSerif: true,
                hardBorder: false
            )
        case .swissBrutal:
            return BlueprintPosterPalette(
                canvas: Color(hex: 0xFFF8E7),
                card: Color.white,
                ink: Color(hex: 0x0F0F0F),
                muted: Color(hex: 0x333333),
                accent: Color(hex: 0xC83200),
                border: Color(hex: 0x0F0F0F),
                cornerRadius: 4,
                usesMonospace: false,
                usesSerif: false,
                hardBorder: true
            )
        case .cyberTelemetry:
            return BlueprintPosterPalette(
                canvas: Color(hex: 0x0A0F14),
                card: Color(hex: 0x111922),
                ink: Color(hex: 0xE6F4F1),
                muted: Color(hex: 0x8BA7B3),
                accent: Color(hex: 0x00D4AA),
                border: Color(hex: 0x1E3A36),
                cornerRadius: 12,
                usesMonospace: true,
                usesSerif: false,
                hardBorder: false
            )
        case .bentoGlass:
            return BlueprintPosterPalette(
                canvas: Color(hex: 0xEEF2F9),
                card: Color.white.opacity(0.84),
                ink: Color(hex: 0x181C26),
                muted: Color(hex: 0x4A5268),
                accent: Color(hex: 0x4338CA),
                border: Color(hex: 0xC9D2EA),
                cornerRadius: 32,
                usesMonospace: false,
                usesSerif: false,
                hardBorder: false
            )
        case .einkMono:
            return BlueprintPosterPalette(
                canvas: Color(hex: 0xF4F4F0),
                card: Color.white,
                ink: Color.black,
                muted: Color(hex: 0x404040),
                accent: Color.black,
                border: Color.black,
                cornerRadius: 4,
                usesMonospace: true,
                usesSerif: false,
                hardBorder: true
            )
        }
    }
}

public struct BlueprintPosterPalette: Sendable {
    public let canvas: Color
    public let card: Color
    public let ink: Color
    public let muted: Color
    public let accent: Color
    public let border: Color
    public let cornerRadius: CGFloat
    public let usesMonospace: Bool
    public let usesSerif: Bool
    public let hardBorder: Bool
}

/// Pure Swift representation of an encoded adaptive blueprint for poster rendering.
public struct BlueprintCardData: Sendable, Equatable {
    public let tier: BlueprintTier
    public let islandId: String
    public let islandName: String
    public let subtitle: String
    public let themeStyle: BlueprintThemeStyle
    public let accentName: String
    /// Present only for Tier 1 and Tier 2; guaranteed `nil` for Tier 3 honest fallback.
    public let qrPayload: String?
    public let clipboardPayload: String
    public let uriByteLen: Int
    public let entityCount: Int
    public let viewCount: Int
    public let reminderCount: Int

    public init(
        tier: BlueprintTier,
        islandId: String,
        islandName: String,
        subtitle: String = "",
        themeStyle: BlueprintThemeStyle = .native,
        accentName: String = "blue",
        qrPayload: String?,
        clipboardPayload: String,
        uriByteLen: Int,
        entityCount: Int = 1,
        viewCount: Int = 3,
        reminderCount: Int = 0
    ) {
        self.tier = tier
        self.islandId = islandId
        self.islandName = islandName
        self.subtitle = subtitle
        self.themeStyle = themeStyle
        self.accentName = accentName
        // Enforce the iron rule: never carry a QR payload over the reliable scan limit.
        if tier == .tier3Fallback || uriByteLen > BlueprintURLParser.maxQrUriBytes {
            self.qrPayload = nil
        } else {
            self.qrPayload = qrPayload
        }
        self.clipboardPayload = clipboardPayload
        self.uriByteLen = uriByteLen
        self.entityCount = entityCount
        self.viewCount = viewCount
        self.reminderCount = reminderCount
    }
}

/// Parsed incoming `holm://` URL or clipboard blueprint payload.
public enum ParsedBlueprintLink: Sendable, Equatable {
    case galleryTemplate(slug: String, theme: BlueprintThemeStyle?, accent: String?)
    case compactBlueprint(encodedDeflateBase64Url: String, originalInput: String)
    case islandDeepLink(islandId: String, viewId: String?)
}

/// Pure, zero-network parser and tier classifier matching Rust `holm-html::blueprint`.
public enum BlueprintURLParser {
    /// Hard practical mobile QR limit (~QR V29-M). Above this, honestly downgrade to Tier 3.
    public static let maxQrUriBytes: Int = 1_400

    public static let gallerySchemePrefix = "holm://gallery/"
    public static let blueprintClipboardPrefix = "holm-blueprint:"

    public static let allowedAccents: Set<String> = [
        "amber", "emerald", "indigo", "blue", "teal", "cyan", "mint", "green",
        "yellow", "orange", "red", "pink", "purple", "brown", "gray", "neutral",
    ]

    public static func classifyTier(isGalleryTemplate: Bool, uriByteLen: Int) -> BlueprintTier {
        if isGalleryTemplate {
            return .tier1Gallery
        }
        return uriByteLen <= maxQrUriBytes ? .tier2CompactQr : .tier3Fallback
    }

    public static func parse(_ raw: String) -> ParsedBlueprintLink? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        if trimmed.hasPrefix(blueprintClipboardPrefix) {
            let payload = String(trimmed.dropFirst(blueprintClipboardPrefix.count))
                .trimmingCharacters(in: .whitespacesAndNewlines)
            guard isValidBase64Url(payload) else { return nil }
            return .compactBlueprint(encodedDeflateBase64Url: payload, originalInput: trimmed)
        }

        guard let components = URLComponents(string: trimmed),
              components.scheme?.lowercased() == "holm",
              let host = components.host?.lowercased()
        else {
            return nil
        }

        let pathParts = components.path
            .split(separator: "/")
            .map(String.init)

        switch host {
        case "gallery":
            guard let slug = pathParts.first, !slug.isEmpty, isValidIdentifier(slug) else {
                return nil
            }
            var theme: BlueprintThemeStyle?
            var accent: String?
            for item in components.queryItems ?? [] {
                switch item.name {
                case "theme":
                    if let val = item.value?.lowercased() {
                        theme = BlueprintThemeStyle(rawValue: val)
                    }
                case "accent":
                    if let val = item.value?.lowercased(), allowedAccents.contains(val) {
                        accent = val
                    }
                default:
                    break
                }
            }
            return .galleryTemplate(slug: slug, theme: theme, accent: accent)

        case "blueprint":
            guard let items = components.queryItems,
                  items.first(where: { $0.name == "v" })?.value == "1",
                  let z = items.first(where: { $0.name == "z" })?.value,
                  isValidBase64Url(z)
            else {
                return nil
            }
            return .compactBlueprint(encodedDeflateBase64Url: z, originalInput: trimmed)

        case "island":
            guard let islandId = pathParts.first, isValidIdentifier(islandId) else {
                return nil
            }
            let viewId = components.queryItems?.first(where: { $0.name == "view" })?.value
            return .islandDeepLink(islandId: islandId, viewId: viewId)

        default:
            return nil
        }
    }

    private static func isValidIdentifier(_ value: String) -> Bool {
        guard (2...48).contains(value.count), let first = value.utf8.first else {
            return false
        }
        guard (UInt8(ascii: "a")...UInt8(ascii: "z")).contains(first) else {
            return false
        }
        return value.utf8.allSatisfy {
            (UInt8(ascii: "a")...UInt8(ascii: "z")).contains($0)
                || (UInt8(ascii: "0")...UInt8(ascii: "9")).contains($0)
                || $0 == UInt8(ascii: "_")
        }
    }

    private static func isValidBase64Url(_ value: String) -> Bool {
        guard !value.isEmpty else { return false }
        return value.utf8.allSatisfy { byte in
            (UInt8(ascii: "A")...UInt8(ascii: "Z")).contains(byte)
                || (UInt8(ascii: "a")...UInt8(ascii: "z")).contains(byte)
                || (UInt8(ascii: "0")...UInt8(ascii: "9")).contains(byte)
                || byte == UInt8(ascii: "-")
                || byte == UInt8(ascii: "_")
        }
    }
}

private extension Color {
    init(hex: UInt32) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: 1.0)
    }
}
