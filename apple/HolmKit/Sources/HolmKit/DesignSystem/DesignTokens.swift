import SwiftUI
#if os(macOS)
import AppKit
#elseif canImport(UIKit)
import UIKit
#endif

// MARK: - Holm v0.3.0 Theme Specification (mirrors crates/holm-ir ThemeSpec)

/// Twelve curated visual gene presets shared identically between Apple SwiftUI and `crates/holm-html`.
public enum HolmThemeStyle: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case native
    case editorialPaper = "editorial_paper"
    case swissBrutal = "swiss_brutal"
    case cyberTelemetry = "cyber_telemetry"
    case bentoGlass = "bento_glass"
    case einkMono = "eink_mono"
    case washiJournal = "washi_journal"
    case retroArcade = "retro_arcade"
    case filmStudio = "film_studio"
    case botanicalZen = "botanical_zen"
    case blueprintArch = "blueprint_arch"
    case warmClay = "warm_clay"

    public var id: String { rawValue }

    public var localizedName: String {
        HolmKitL10n.isEnglish() ? englishName : chineseName
    }

    public var englishName: String {
        switch self {
        case .native: return "Native Minimal"
        case .editorialPaper: return "Editorial Paper"
        case .swissBrutal: return "Swiss Brutal"
        case .cyberTelemetry: return "Cyber Telemetry"
        case .bentoGlass: return "Bento Glass"
        case .einkMono: return "E-Ink Mono"
        case .washiJournal: return "Washi Journal"
        case .retroArcade: return "Retro Arcade"
        case .filmStudio: return "Film Studio"
        case .botanicalZen: return "Botanical Zen"
        case .blueprintArch: return "Blueprint Arch"
        case .warmClay: return "Warm Clay"
        }
    }

    public var chineseName: String {
        switch self {
        case .native: return "原生极简"
        case .editorialPaper: return "纸墨志"
        case .swissBrutal: return "波普野兽派"
        case .cyberTelemetry: return "暗夜遥测"
        case .bentoGlass: return "柔光玻璃"
        case .einkMono: return "墨水屏"
        case .washiJournal: return "和纸手账"
        case .retroArcade: return "复古掌机"
        case .filmStudio: return "胶片暗房"
        case .botanicalZen: return "森系茶室"
        case .blueprintArch: return "建筑蓝图"
        case .warmClay: return "温润陶瓷"
        }
    }

    public var localizedTagline: String {
        switch self {
        case .native:
            return HolmKitL10n.isEnglish() ? "Calm system clarity" : "克制清晰的原生体验"
        case .editorialPaper:
            return HolmKitL10n.isEnglish() ? "Warm serif & dot paper" : "暖纸衬线与微点纹理"
        case .swissBrutal:
            return HolmKitL10n.isEnglish() ? "Bold stroke & hard offset" : "粗黑描边与硬投影"
        case .cyberTelemetry:
            return HolmKitL10n.isEnglish() ? "Mono grid & neon signal" : "全等宽网格与荧光信号"
        case .bentoGlass:
            return HolmKitL10n.isEnglish() ? "Frosted halo & soft pills" : "柔光渐变与磨砂胶囊"
        case .einkMono:
            return HolmKitL10n.isEnglish() ? "Zero color & hatch ink" : "零彩色与斜线排线"
        case .washiJournal:
            return HolmKitL10n.isEnglish() ? "Soft washi & seal notes" : "温润和纸与手账印记"
        case .retroArcade:
            return HolmKitL10n.isEnglish() ? "Pixel LCD & crisp borders" : "像素液晶与复古边框"
        case .filmStudio:
            return HolmKitL10n.isEnglish() ? "Champagne art-book & darkroom" : "香槟画册与暗房显影"
        case .botanicalZen:
            return HolmKitL10n.isEnglish() ? "Copperplate frame & mineral green" : "铜版双框与矿物松绿"
        case .blueprintArch:
            return HolmKitL10n.isEnglish() ? "Prussian grid & drafting lines" : "淡蓝图纸与工程网格"
        case .warmClay:
            return HolmKitL10n.isEnglish() ? "Warm oat paper & caramel glaze" : "暖燕麦纸与焦糖釉色"
        }
    }
}

/// Optional surface treatment knob paired with a `HolmThemeStyle`.
public enum HolmThemeSurface: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case auto
    case clean
    case textured
    case glass
    case flat

    public var id: String { rawValue }

    public var localizedName: String {
        if HolmKitL10n.isEnglish() {
            switch self {
            case .auto: return "Auto"
            case .clean: return "Clean"
            case .textured: return "Textured"
            case .glass: return "Glass"
            case .flat: return "Flat"
            }
        } else {
            switch self {
            case .auto: return "自动"
            case .clean: return "纯净"
            case .textured: return "微纹"
            case .glass: return "磨砂"
            case .flat: return "扁平"
            }
        }
    }
}

/// Optional typography pairing knob paired with a `HolmThemeStyle`.
public enum HolmThemeTypography: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case auto
    case sans
    case serif
    case mono
    case rounded

    public var id: String { rawValue }

    public var localizedName: String {
        if HolmKitL10n.isEnglish() {
            switch self {
            case .auto: return "Auto"
            case .sans: return "Sans"
            case .serif: return "Serif"
            case .mono: return "Mono"
            case .rounded: return "Rounded"
            }
        } else {
            switch self {
            case .auto: return "自动"
            case .sans: return "无衬线"
            case .serif: return "衬线"
            case .mono: return "等宽"
            case .rounded: return "圆体"
            }
        }
    }
}

/// Layout density knob for a `HolmThemeSpec`.
public enum HolmThemeDensity: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case comfortable
    case compact

    public var id: String { rawValue }

    public var localizedName: String {
        if HolmKitL10n.isEnglish() {
            switch self {
            case .comfortable: return "Comfortable"
            case .compact: return "Compact"
            }
        } else {
            switch self {
            case .comfortable: return "舒展"
            case .compact: return "紧凑"
            }
        }
    }
}

/// Optional ambient header banner style for a `HolmThemeSpec`.
public enum HolmThemeBanner: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case none
    case horizon
    case grid
    case dots
    case wash

    public var id: String { rawValue }

    public var localizedName: String {
        if HolmKitL10n.isEnglish() {
            switch self {
            case .none: return "None"
            case .horizon: return "Horizon"
            case .grid: return "Grid"
            case .dots: return "Dots"
            case .wash: return "Wash"
            }
        } else {
            switch self {
            case .none: return "无"
            case .horizon: return "地平线"
            case .grid: return "网格"
            case .dots: return "点阵"
            case .wash: return "柔晕"
            }
        }
    }
}

/// Progress bar geometry token for `HolmThemeSpec` (IR v1.0).
public enum HolmThemeProgressStyle: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case auto
    case barRounded = "bar_rounded"
    case barSharp = "bar_sharp"
    case segmented
    case ticks
    case inkBrush = "ink_brush"

    public var id: String { rawValue }
}

/// Divider rule geometry token for `HolmThemeSpec` (IR v1.0).
public enum HolmThemeDividerStyle: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case auto
    case hairline
    case dashed
    case doubleRule = "double_rule"
    case dotted
    case spacer

    public var id: String { rawValue }
}

/// Chart geometry token for `HolmThemeSpec` (IR v1.0).
public enum HolmThemeChartGeometry: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case auto
    case smooth
    case crisp
    case stepped
    case capsule
    case hatched

    public var id: String { rawValue }
}

/// Surface elevation model token for `HolmThemeSpec` (IR v1.0).
public enum HolmThemeElevationModel: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case auto
    case flat
    case softShadow = "soft_shadow"
    case hardOffset = "hard_offset"
    case frosted
    case recessed

    public var id: String { rawValue }
}

/// Concrete morphological tokens resolved from `HolmThemeSpec` (never `.auto`).
public struct HolmResolvedThemeMorphology: Sendable, Equatable, Hashable {
    public let progressStyle: HolmThemeProgressStyle
    public let dividerStyle: HolmThemeDividerStyle
    public let chartGeometry: HolmThemeChartGeometry
    public let elevationModel: HolmThemeElevationModel

    public init(
        progressStyle: HolmThemeProgressStyle,
        dividerStyle: HolmThemeDividerStyle,
        chartGeometry: HolmThemeChartGeometry,
        elevationModel: HolmThemeElevationModel
    ) {
        self.progressStyle = progressStyle
        self.dividerStyle = dividerStyle
        self.chartGeometry = chartGeometry
        self.elevationModel = elevationModel
    }
}

public extension HolmThemeStyle {
    /// Exact 1:1 mirror of `holm_ir::ThemeStyle::default_morphology`.
    var defaultMorphology: HolmResolvedThemeMorphology {
        switch self {
        case .native:
            return HolmResolvedThemeMorphology(progressStyle: .barRounded, dividerStyle: .hairline, chartGeometry: .smooth, elevationModel: .softShadow)
        case .editorialPaper:
            return HolmResolvedThemeMorphology(progressStyle: .inkBrush, dividerStyle: .doubleRule, chartGeometry: .smooth, elevationModel: .flat)
        case .swissBrutal:
            return HolmResolvedThemeMorphology(progressStyle: .barSharp, dividerStyle: .doubleRule, chartGeometry: .stepped, elevationModel: .hardOffset)
        case .cyberTelemetry:
            return HolmResolvedThemeMorphology(progressStyle: .ticks, dividerStyle: .dashed, chartGeometry: .crisp, elevationModel: .recessed)
        case .bentoGlass:
            return HolmResolvedThemeMorphology(progressStyle: .barRounded, dividerStyle: .hairline, chartGeometry: .capsule, elevationModel: .frosted)
        case .einkMono:
            return HolmResolvedThemeMorphology(progressStyle: .segmented, dividerStyle: .dotted, chartGeometry: .hatched, elevationModel: .flat)
        case .washiJournal:
            return HolmResolvedThemeMorphology(progressStyle: .inkBrush, dividerStyle: .dashed, chartGeometry: .smooth, elevationModel: .flat)
        case .retroArcade:
            return HolmResolvedThemeMorphology(progressStyle: .segmented, dividerStyle: .doubleRule, chartGeometry: .stepped, elevationModel: .hardOffset)
        case .filmStudio:
            return HolmResolvedThemeMorphology(progressStyle: .ticks, dividerStyle: .hairline, chartGeometry: .crisp, elevationModel: .recessed)
        case .botanicalZen:
            return HolmResolvedThemeMorphology(progressStyle: .barRounded, dividerStyle: .spacer, chartGeometry: .smooth, elevationModel: .softShadow)
        case .blueprintArch:
            return HolmResolvedThemeMorphology(progressStyle: .ticks, dividerStyle: .dotted, chartGeometry: .crisp, elevationModel: .flat)
        case .warmClay:
            return HolmResolvedThemeMorphology(progressStyle: .barRounded, dividerStyle: .spacer, chartGeometry: .capsule, elevationModel: .softShadow)
        }
    }
}

/// Appearance lock for agent-authored custom themes (mirrors `holm_ir::ThemeAppearance`).
public enum HolmThemeAppearance: String, CaseIterable, Identifiable, Sendable, Equatable, Hashable, Codable {
    case system
    case light
    case dark

    public var id: String { rawValue }

    public var localizedName: String {
        if HolmKitL10n.isEnglish() {
            switch self {
            case .system: return "System"
            case .light: return "Light"
            case .dark: return "Dark"
            }
        } else {
            switch self {
            case .system: return "跟随系统"
            case .light: return "浅色"
            case .dark: return "深色"
            }
        }
    }
}

/// Fixed 6-slot color palette for one appearance mode (mirrors `holm_ir::ThemePackModePalette`).
public struct HolmThemePackModePalette: Sendable, Equatable, Hashable, Codable {
    public var bgSurface: String
    public var bgCard: String
    public var textPrimary: String
    public var textSecondary: String
    public var accent: String
    public var accentFg: String

    private enum CodingKeys: String, CodingKey {
        case bgSurface = "bg_surface"
        case bgCard = "bg_card"
        case textPrimary = "text_primary"
        case textSecondary = "text_secondary"
        case accent
        case accentFg = "accent_fg"
    }

    public init(
        bgSurface: String,
        bgCard: String,
        textPrimary: String,
        textSecondary: String,
        accent: String,
        accentFg: String
    ) {
        self.bgSurface = bgSurface
        self.bgCard = bgCard
        self.textPrimary = textPrimary
        self.textSecondary = textSecondary
        self.accent = accent
        self.accentFg = accentFg
    }
}

/// Dual-mode theme pack palette (mirrors `holm_ir::ThemePackPalette`).
public struct HolmThemePackPalette: Sendable, Equatable, Hashable, Codable {
    public var light: HolmThemePackModePalette
    public var dark: HolmThemePackModePalette

    public init(light: HolmThemePackModePalette, dark: HolmThemePackModePalette) {
        self.light = light
        self.dark = dark
    }
}

/// Agent-authored custom design overrides layered atop `HolmThemeSpec.style` baseline
/// (mirrors `holm_ir::CustomThemeDesign` with strict `#RRGGBB` hex & closed token sanitization).
public struct HolmCustomThemeDesign: Sendable, Equatable, Hashable, Codable {
    public static let allowedShadowStyles: Set<String> = ["none", "soft", "hard", "recessed", "frosted"]
    public static let allowedSurfacePatterns: Set<String> = [
        "none", "dots", "grid", "diagonal", "paper_grain",
        "linen_weave", "halftone_soft", "terrazzo_subtle",
    ]

    public var customThemeName: String?
    public var appearance: HolmThemeAppearance?
    public var canvasBg: String?
    public var cardBg: String?
    public var inkPrimary: String?
    public var inkSecondary: String?
    public var accent: String?
    public var accentFg: String?
    public var accentSecondary: String?
    public var borderColor: String?
    public var cardRadius: UInt8?
    public var borderWidth: UInt8?
    public var shadowStyle: String?
    public var surfacePattern: String?

    private enum CodingKeys: String, CodingKey {
        case customThemeName = "custom_theme_name"
        case appearance
        case canvasBg = "canvas_bg"
        case cardBg = "card_bg"
        case inkPrimary = "ink_primary"
        case inkSecondary = "ink_secondary"
        case accent
        case accentFg = "accent_fg"
        case accentSecondary = "accent_secondary"
        case borderColor = "border_color"
        case cardRadius = "card_radius"
        case borderWidth = "border_width"
        case shadowStyle = "shadow_style"
        case surfacePattern = "surface_pattern"
    }

    private enum AliasCodingKeys: String, CodingKey {
        case name
    }

    public init(
        customThemeName: String? = nil,
        appearance: HolmThemeAppearance? = nil,
        canvasBg: String? = nil,
        cardBg: String? = nil,
        inkPrimary: String? = nil,
        inkSecondary: String? = nil,
        accent: String? = nil,
        accentFg: String? = nil,
        accentSecondary: String? = nil,
        borderColor: String? = nil,
        cardRadius: UInt8? = nil,
        borderWidth: UInt8? = nil,
        shadowStyle: String? = nil,
        surfacePattern: String? = nil
    ) {
        self.customThemeName = Self.sanitizeThemeName(customThemeName)
        self.appearance = appearance
        self.canvasBg = Self.sanitizeHex(canvasBg)
        self.cardBg = Self.sanitizeHex(cardBg)
        self.inkPrimary = Self.sanitizeHex(inkPrimary)
        self.inkSecondary = Self.sanitizeHex(inkSecondary)
        self.accent = Self.sanitizeHex(accent)
        self.accentFg = Self.sanitizeHex(accentFg)
        self.accentSecondary = Self.sanitizeHex(accentSecondary)
        self.borderColor = Self.sanitizeHex(borderColor)
        self.cardRadius = cardRadius.map { min($0, 24) }
        self.borderWidth = borderWidth.map { min($0, 3) }
        self.shadowStyle = Self.sanitizeShadowStyle(shadowStyle)
        self.surfacePattern = Self.sanitizeSurfacePattern(surfacePattern)
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let aliasContainer = try decoder.container(keyedBy: AliasCodingKeys.self)
        let rawName = try container.decodeIfPresent(String.self, forKey: .customThemeName)
            ?? (try aliasContainer.decodeIfPresent(String.self, forKey: .name))
        self.customThemeName = Self.sanitizeThemeName(rawName)
        self.appearance = try container.decodeIfPresent(HolmThemeAppearance.self, forKey: .appearance)
        self.canvasBg = Self.sanitizeHex(try container.decodeIfPresent(String.self, forKey: .canvasBg))
        self.cardBg = Self.sanitizeHex(try container.decodeIfPresent(String.self, forKey: .cardBg))
        self.inkPrimary = Self.sanitizeHex(try container.decodeIfPresent(String.self, forKey: .inkPrimary))
        self.inkSecondary = Self.sanitizeHex(try container.decodeIfPresent(String.self, forKey: .inkSecondary))
        self.accent = Self.sanitizeHex(try container.decodeIfPresent(String.self, forKey: .accent))
        self.accentFg = Self.sanitizeHex(try container.decodeIfPresent(String.self, forKey: .accentFg))
        self.accentSecondary = Self.sanitizeHex(try container.decodeIfPresent(String.self, forKey: .accentSecondary))
        self.borderColor = Self.sanitizeHex(try container.decodeIfPresent(String.self, forKey: .borderColor))
        self.cardRadius = try container.decodeIfPresent(Int.self, forKey: .cardRadius).map { UInt8(min(max($0, 0), 24)) }
        self.borderWidth = try container.decodeIfPresent(Int.self, forKey: .borderWidth).map { UInt8(min(max($0, 0), 3)) }
        self.shadowStyle = Self.sanitizeShadowStyle(try container.decodeIfPresent(String.self, forKey: .shadowStyle))
        self.surfacePattern = Self.sanitizeSurfacePattern(try container.decodeIfPresent(String.self, forKey: .surfacePattern))
    }

    public var isEmpty: Bool {
        customThemeName == nil
            && appearance == nil
            && canvasBg == nil
            && cardBg == nil
            && inkPrimary == nil
            && inkSecondary == nil
            && accent == nil
            && accentFg == nil
            && accentSecondary == nil
            && borderColor == nil
            && cardRadius == nil
            && borderWidth == nil
            && shadowStyle == nil
            && surfacePattern == nil
    }

    /// Strict `#RGB` / `#RRGGBB` normalizer (uppercase `#RRGGBB`, rejects any CSS/URL/control chars).
    public static func sanitizeHex(_ raw: String?) -> String? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
              trimmed.hasPrefix("#") else {
            return nil
        }
        let body = String(trimmed.dropFirst())
        guard body.count == 3 || body.count == 6,
              body.unicodeScalars.allSatisfy({ scalar in
                  (scalar.value >= 48 && scalar.value <= 57) // 0-9
                      || (scalar.value >= 65 && scalar.value <= 70) // A-F
                      || (scalar.value >= 97 && scalar.value <= 102) // a-f
              }) else {
            return nil
        }
        let upper = body.uppercased()
        if upper.count == 3 {
            let expanded = upper.map { "\($0)\($0)" }.joined()
            return "#\(expanded)"
        }
        return "#\(upper)"
    }

    public static func sanitizeThemeName(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let filtered = raw.unicodeScalars
            .filter { !CharacterSet.controlCharacters.contains($0) && $0 != "<" && $0 != ">" }
        let cleaned = String(String.UnicodeScalarView(filtered)).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleaned.isEmpty else { return nil }
        return String(cleaned.prefix(32))
    }

    public static func sanitizeShadowStyle(_ raw: String?) -> String? {
        guard let lower = raw?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
              !lower.isEmpty else {
            return nil
        }
        switch lower {
        case "flat", "none": return "none"
        case "soft", "soft_shadow": return "soft"
        case "hard", "hard_offset": return "hard"
        case "recessed": return "recessed"
        case "frosted", "glass": return "frosted"
        default: return allowedShadowStyles.contains(lower) ? lower : nil
        }
    }

    public static func sanitizeSurfacePattern(_ raw: String?) -> String? {
        guard let lower = raw?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
              allowedSurfacePatterns.contains(lower) else {
            return nil
        }
        return lower
    }
}

/// Curated declarative theme spec matching `holm_ir::ThemeSpec` byte-for-byte in JSON.
public struct HolmThemeSpec: Sendable, Equatable, Hashable, Codable {
    public var style: HolmThemeStyle
    public var accent: String?
    public var surface: HolmThemeSurface
    public var typography: HolmThemeTypography
    public var density: HolmThemeDensity
    public var banner: HolmThemeBanner
    public var packPalette: HolmThemePackPalette?
    public var progressStyle: HolmThemeProgressStyle
    public var dividerStyle: HolmThemeDividerStyle
    public var chartGeometry: HolmThemeChartGeometry
    public var elevationModel: HolmThemeElevationModel
    public var customDesign: HolmCustomThemeDesign?

    public static let `default` = HolmThemeSpec()

    /// Safe allowlist of curated accent names (never arbitrary hex or CSS).
    public static let curatedAccents: [String] = [
        "pine", "slate",
        "amber", "emerald", "indigo", "blue", "teal", "cyan", "mint", "green",
        "yellow", "orange", "red", "pink", "purple", "brown", "gray", "neutral",
    ]

    public var hasCustomDesign: Bool {
        if let customDesign, !customDesign.isEmpty {
            return true
        }
        return false
    }

    public init(
        style: HolmThemeStyle = .native,
        accent: String? = nil,
        surface: HolmThemeSurface = .auto,
        typography: HolmThemeTypography = .auto,
        density: HolmThemeDensity = .comfortable,
        banner: HolmThemeBanner = .none,
        packPalette: HolmThemePackPalette? = nil,
        progressStyle: HolmThemeProgressStyle = .auto,
        dividerStyle: HolmThemeDividerStyle = .auto,
        chartGeometry: HolmThemeChartGeometry = .auto,
        elevationModel: HolmThemeElevationModel = .auto,
        customDesign: HolmCustomThemeDesign? = nil
    ) {
        self.style = style
        self.accent = Self.sanitizeAccent(accent)
        self.surface = surface
        self.typography = typography
        self.density = density
        self.banner = banner
        self.packPalette = packPalette
        self.progressStyle = progressStyle
        self.dividerStyle = dividerStyle
        self.chartGeometry = chartGeometry
        self.elevationModel = elevationModel
        self.customDesign = (customDesign?.isEmpty == false) ? customDesign : nil
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let aliasContainer = try decoder.container(keyedBy: AliasCodingKeys.self)
        self.style = try container.decodeIfPresent(HolmThemeStyle.self, forKey: .style) ?? .native
        let rawAccent = try container.decodeIfPresent(String.self, forKey: .accent)
        self.accent = Self.sanitizeAccent(rawAccent)
        self.surface = try container.decodeIfPresent(HolmThemeSurface.self, forKey: .surface) ?? .auto
        self.typography = try container.decodeIfPresent(HolmThemeTypography.self, forKey: .typography) ?? .auto
        self.density = try container.decodeIfPresent(HolmThemeDensity.self, forKey: .density) ?? .comfortable
        self.banner = try container.decodeIfPresent(HolmThemeBanner.self, forKey: .banner) ?? .none
        self.packPalette = try container.decodeIfPresent(HolmThemePackPalette.self, forKey: .packPalette)
        self.progressStyle = try container.decodeIfPresent(HolmThemeProgressStyle.self, forKey: .progressStyle) ?? .auto
        self.dividerStyle = try container.decodeIfPresent(HolmThemeDividerStyle.self, forKey: .dividerStyle) ?? .auto
        self.chartGeometry = try container.decodeIfPresent(HolmThemeChartGeometry.self, forKey: .chartGeometry) ?? .auto
        self.elevationModel = try container.decodeIfPresent(HolmThemeElevationModel.self, forKey: .elevationModel) ?? .auto
        let decodedCustom = try container.decodeIfPresent(HolmCustomThemeDesign.self, forKey: .customDesign)
            ?? (try aliasContainer.decodeIfPresent(HolmCustomThemeDesign.self, forKey: .custom))
        self.customDesign = (decodedCustom?.isEmpty == false) ? decodedCustom : nil
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(style, forKey: .style)
        try container.encodeIfPresent(accent, forKey: .accent)
        try container.encode(surface, forKey: .surface)
        try container.encode(typography, forKey: .typography)
        try container.encode(density, forKey: .density)
        try container.encode(banner, forKey: .banner)
        try container.encodeIfPresent(packPalette, forKey: .packPalette)
        try container.encode(progressStyle, forKey: .progressStyle)
        try container.encode(dividerStyle, forKey: .dividerStyle)
        try container.encode(chartGeometry, forKey: .chartGeometry)
        try container.encode(elevationModel, forKey: .elevationModel)
        if let customDesign, !customDesign.isEmpty {
            try container.encode(customDesign, forKey: .customDesign)
        }
    }

    private enum CodingKeys: String, CodingKey {
        case style, accent, surface, typography, density, banner
        case packPalette = "pack_palette"
        case progressStyle = "progress_style"
        case dividerStyle = "divider_style"
        case chartGeometry = "chart_geometry"
        case elevationModel = "elevation_model"
        case customDesign = "custom_design"
    }

    private enum AliasCodingKeys: String, CodingKey {
        case custom
    }

    public var resolvedMorphology: HolmResolvedThemeMorphology {
        let base = style.defaultMorphology
        let resolvedElevation: HolmThemeElevationModel
        if elevationModel != .auto {
            resolvedElevation = elevationModel
        } else if let shadow = customDesign?.shadowStyle {
            switch shadow {
            case "none": resolvedElevation = .flat
            case "soft": resolvedElevation = .softShadow
            case "hard": resolvedElevation = .hardOffset
            case "frosted": resolvedElevation = .frosted
            case "recessed": resolvedElevation = .recessed
            default: resolvedElevation = base.elevationModel
            }
        } else {
            resolvedElevation = base.elevationModel
        }
        return HolmResolvedThemeMorphology(
            progressStyle: progressStyle == .auto ? base.progressStyle : progressStyle,
            dividerStyle: dividerStyle == .auto ? base.dividerStyle : dividerStyle,
            chartGeometry: chartGeometry == .auto ? base.chartGeometry : chartGeometry,
            elevationModel: resolvedElevation
        )
    }

    public static func sanitizeAccent(_ raw: String?) -> String? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
              !trimmed.isEmpty,
              curatedAccents.contains(trimmed) else {
            return nil
        }
        return trimmed
    }

    /// Returns a compact JSON object matching `holm_ir::ThemeSpec` (omitting default fields).
    public func toSparseJSONDictionary() -> [String: String] {
        var dict: [String: String] = [:]
        if style != .native { dict["style"] = style.rawValue }
        if let accent = Self.sanitizeAccent(accent) { dict["accent"] = accent }
        if surface != .auto { dict["surface"] = surface.rawValue }
        if typography != .auto { dict["typography"] = typography.rawValue }
        if density != .comfortable { dict["density"] = density.rawValue }
        if banner != .none { dict["banner"] = banner.rawValue }
        if progressStyle != .auto { dict["progress_style"] = progressStyle.rawValue }
        if dividerStyle != .auto { dict["divider_style"] = dividerStyle.rawValue }
        if chartGeometry != .auto { dict["chart_geometry"] = chartGeometry.rawValue }
        if elevationModel != .auto { dict["elevation_model"] = elevationModel.rawValue }
        return dict
    }

    /// Builds a `meta.update` Shaper/IR patch payload setting this theme deterministically.
    public func toPatchJSONString() throws -> String {
        let data = try JSONEncoder().encode(self)
        return String(decoding: data, as: UTF8.self)
    }
}

// MARK: - Pure sRGB & WCAG AA Contrast Guardrails

/// Pure sRGB color value used as the single source of truth for SwiftUI rendering and WCAG tests.
public struct HolmRGB: Sendable, Equatable, Hashable {
    public let red: Double
    public let green: Double
    public let blue: Double
    public let alpha: Double

    public init(hex: String, alpha: Double = 1.0) {
        let cleaned = hex.trimmingCharacters(in: CharacterSet.alphanumerics.inverted)
        var value: UInt64 = 0
        Scanner(string: cleaned).scanHexInt64(&value)
        if cleaned.count == 6 {
            self.red = Double((value >> 16) & 0xFF) / 255.0
            self.green = Double((value >> 8) & 0xFF) / 255.0
            self.blue = Double(value & 0xFF) / 255.0
        } else {
            self.red = 0
            self.green = 0
            self.blue = 0
        }
        self.alpha = min(max(alpha, 0), 1)
    }

    public init(red: Double, green: Double, blue: Double, alpha: Double = 1.0) {
        self.red = min(max(red, 0), 1)
        self.green = min(max(green, 0), 1)
        self.blue = min(max(blue, 0), 1)
        self.alpha = min(max(alpha, 0), 1)
    }

    public var color: Color {
        Color(.sRGB, red: red, green: green, blue: blue, opacity: alpha)
    }

    public func blended(over background: HolmRGB) -> HolmRGB {
        let inv = 1.0 - alpha
        return HolmRGB(
            red: red * alpha + background.red * inv,
            green: green * alpha + background.green * inv,
            blue: blue * alpha + background.blue * inv,
            alpha: 1.0
        )
    }

    public var relativeLuminance: Double {
        func linearize(_ channel: Double) -> Double {
            channel <= 0.03928 ? channel / 12.92 : pow((channel + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * linearize(red) + 0.7152 * linearize(green) + 0.0722 * linearize(blue)
    }

    public static func contrastRatio(_ a: HolmRGB, _ b: HolmRGB) -> Double {
        let la = a.relativeLuminance
        let lb = b.relativeLuminance
        let lighter = max(la, lb)
        let darker = min(la, lb)
        return (lighter + 0.05) / (darker + 0.05)
    }

    public var hexString: String {
        let r = Int((min(max(red, 0), 1) * 255.0).rounded())
        let g = Int((min(max(green, 0), 1) * 255.0).rounded())
        let b = Int((min(max(blue, 0), 1) * 255.0).rounded())
        return String(format: "#%02X%02X%02X", r, g, b)
    }

    public var isNearGrayscale: Bool {
        let maxC = max(red, max(green, blue))
        let minC = min(red, min(green, blue))
        return (maxC - minC) <= 0.06
    }

    public static func mix(_ a: HolmRGB, _ b: HolmRGB, t: Double) -> HolmRGB {
        let clamped = min(max(t, 0), 1)
        let inv = 1.0 - clamped
        return HolmRGB(
            red: a.red * inv + b.red * clamped,
            green: a.green * inv + b.green * clamped,
            blue: a.blue * inv + b.blue * clamped,
            alpha: 1.0
        )
    }

    /// Deterministically heals `foreground` along the dark (`#141413`) or light (`#F7F6F2`) axis
    /// in 8 binary-search steps so contrast against every background in `backgrounds` is >= `minRatio`.
    public static func healContrast(
        foreground: HolmRGB,
        against backgrounds: [HolmRGB],
        minRatio: Double = 4.5,
        targetRatio: Double = 7.0
    ) -> HolmRGB {
        guard !backgrounds.isEmpty else { return foreground }
        let passesMin: (HolmRGB) -> Bool = { candidate in
            backgrounds.allSatisfy { contrastRatio(candidate, $0) >= minRatio }
        }
        if passesMin(foreground) {
            return foreground
        }
        let avgLum = backgrounds.map(\.relativeLuminance).reduce(0, +) / Double(backgrounds.count)
        let anchor = avgLum >= 0.35 ? HolmRGB(hex: "#141413") : HolmRGB(hex: "#F7F6F2")
        let goal = max(minRatio, min(targetRatio, contrastRatio(anchor, backgrounds[0])))

        var low = 0.0
        var high = 1.0
        var best = anchor
        for _ in 0..<8 {
            let mid = (low + high) * 0.5
            let candidate = mix(foreground, anchor, t: mid)
            let meetsGoal = backgrounds.allSatisfy { contrastRatio(candidate, $0) >= goal }
            if meetsGoal {
                best = candidate
                high = mid
            } else if passesMin(candidate) {
                best = candidate
                low = mid
            } else {
                low = mid
            }
        }
        return passesMin(best) ? best : anchor
    }

    /// Picks `#FFFFFF` or `#141413` with highest contrast against `background`.
    public static func accessibleOnColor(for background: HolmRGB) -> HolmRGB {
        let white = HolmRGB(hex: "#FFFFFF")
        let dark = HolmRGB(hex: "#141413")
        return contrastRatio(white, background) >= contrastRatio(dark, background) ? white : dark
    }
}

// MARK: - Resolved Cross-Platform Theme Tokens (mirrors crates/holm-html/src/assets.rs)

public struct HolmChartVisualStyle: Sendable, Equatable {
    public let barCornerRadius: CGFloat
    public let barBorderWidth: CGFloat
    public let lineStrokeWidth: CGFloat
    public let usesSteppedLine: Bool
    public let usesGlowingLine: Bool
    public let usesSmoothCurve: Bool
    public let areaOpacity: Double
    public let pieInnerRadiusRatio: Double
    public let pieAngularInset: Double
    public let pieCornerRadius: CGFloat
    public let horizontalBarHeight: CGFloat
    public let usesMonochromeInk: Bool
    public let piePaletteHex: [String]
}

public struct HolmResolvedTheme: Sendable, Equatable {
    public let spec: HolmThemeSpec
    public let isDark: Bool

    public let surfaceHex: String
    public let cardHex: String
    public let cardAlpha: Double
    public let subtleHex: String
    public let textPrimaryHex: String
    public let textSecondaryHex: String
    public let textTertiaryHex: String
    public let accentHex: String
    public let accentForegroundHex: String
    public let accentSecondaryHex: String?
    public let borderHex: String
    public let borderAlpha: Double
    public let borderWidth: CGFloat
    public let gridLineHex: String
    public let gridLineAlpha: Double

    public let radiusSM: CGFloat
    public let radiusMD: CGFloat
    public let radiusLG: CGFloat
    public let cardPadding: CGFloat
    public let sectionSpacing: CGFloat
    public let hardShadowOffset: CGFloat
    public let glowShadowRadius: CGFloat
    public let usesGlassBackdrop: Bool
    public let usesPaperDots: Bool
    public let usesTelemetryGrid: Bool
    public let usesAmbientGradient: Bool
    public let isMonochrome: Bool
    public let customSurfacePattern: String?
    public let headingFontDesign: Font.Design
    public let bodyFontDesign: Font.Design
    public let chart: HolmChartVisualStyle

    public var surfaceRGB: HolmRGB { HolmRGB(hex: surfaceHex) }
    public var cardRGB: HolmRGB { HolmRGB(hex: cardHex, alpha: cardAlpha) }
    public var effectiveCardRGB: HolmRGB { cardRGB.blended(over: surfaceRGB) }
    public var textPrimaryRGB: HolmRGB { HolmRGB(hex: textPrimaryHex) }
    public var textSecondaryRGB: HolmRGB { HolmRGB(hex: textSecondaryHex) }
    public var textTertiaryRGB: HolmRGB { HolmRGB(hex: textTertiaryHex) }
    public var accentRGB: HolmRGB { HolmRGB(hex: accentHex) }
    public var accentForegroundRGB: HolmRGB { HolmRGB(hex: accentForegroundHex) }

    public var surfaceColor: Color { surfaceRGB.color }
    public var cardColor: Color { cardRGB.color }
    public var subtleColor: Color { HolmRGB(hex: subtleHex).color }
    public var textPrimaryColor: Color { textPrimaryRGB.color }
    public var textSecondaryColor: Color { textSecondaryRGB.color }
    public var textTertiaryColor: Color { textTertiaryRGB.color }
    public var accentColor: Color { accentRGB.color }
    public var accentForegroundColor: Color { accentForegroundRGB.color }
    public var accentSecondaryColor: Color {
        if let accentSecondaryHex, !isMonochrome {
            return HolmRGB(hex: accentSecondaryHex).color
        }
        return craftRuleColor
    }
    public var borderColor: Color { HolmRGB(hex: borderHex, alpha: borderAlpha).color }
    public var gridLineColor: Color { HolmRGB(hex: gridLineHex, alpha: gridLineAlpha).color }
    public var pieColors: [Color] { chart.piePaletteHex.map { HolmRGB(hex: $0).color } }

    // MARK: - v0.4.0 Signature Visual Traits (12-Theme Parity with crates/holm-html)

    public var usesGridPaper: Bool { spec.style == .washiJournal && spec.surface != .clean && spec.surface != .flat }
    public var usesPixelDots: Bool { spec.style == .retroArcade && spec.surface != .clean && spec.surface != .flat }
    public var usesFilmSprockets: Bool { spec.style == .filmStudio && spec.surface != .clean && spec.surface != .flat }
    public var usesBlueprintGrid: Bool { spec.style == .blueprintArch && spec.surface != .clean && spec.surface != .flat }
    public var usesClayShadow: Bool { spec.style == .warmClay && spec.surface != .flat }
    public var usesTapeBadges: Bool { spec.style == .washiJournal }

    // MARK: - v1.0.0 PressPlot Editorial Paper Craft Traits

    public var usesEditorialCrimsonRule: Bool { spec.style == .editorialPaper }
    public var usesDoubleIndigoFrame: Bool { spec.style == .washiJournal }
    public var usesCopperplateFrame: Bool { spec.style == .botanicalZen }
    public var usesLuxuryGoldRule: Bool { spec.style == .filmStudio }
    public var usesOatCropMarks: Bool { spec.style == .warmClay && spec.surface != .flat }
    public var usesDraftingHatch: Bool { spec.style == .bentoGlass && spec.surface != .flat }
    public var usesRisographOverprint: Bool { spec.style == .swissBrutal }
    public var usesNordicLedgerRules: Bool { spec.style == .native }

    /// Decorative hairline accent for top rules / craft borders (preserves WCAG AA on main accent).
    public var craftRuleColor: Color {
        if let accentSecondaryHex, !isMonochrome {
            return HolmRGB(hex: accentSecondaryHex).color
        }
        switch spec.style {
        case .filmStudio:
            return HolmRGB(hex: isDark ? "#D4AF6A" : "#9E7B3B").color
        case .editorialPaper:
            return HolmRGB(hex: isDark ? "#E29578" : "#B8292F").color
        case .washiJournal:
            return HolmRGB(hex: isDark ? "#7EA0C4" : "#2B4666").color
        case .botanicalZen:
            return HolmRGB(hex: isDark ? "#7BC093" : "#3E6B4F").color
        case .swissBrutal:
            return HolmRGB(hex: isDark ? "#58A6FF" : "#1A53A6").color
        default:
            return accentColor
        }
    }

    /// Concrete morphological geometry tokens resolved from `spec` (`auto` expanded per `ThemeStyle`).
    public var morphology: HolmResolvedThemeMorphology { spec.resolvedMorphology }

    public var heatmapCellCornerRadius: CGFloat {
        switch spec.style {
        case .retroArcade, .blueprintArch, .swissBrutal, .einkMono: return 0
        case .filmStudio: return 1
        case .editorialPaper: return 2
        case .washiJournal, .native: return 3
        case .botanicalZen, .cyberTelemetry: return 4
        case .warmClay, .bentoGlass: return 6
        }
    }

    /// Five-step intensity ramp (`0..=4`) for `HeatmapGrid`, locked monochrome on `eink_mono`.
    public var heatmapLevelColors: [Color] {
        if isMonochrome {
            if isDark {
                return [
                    HolmRGB(hex: "#1F1F1B").color,
                    HolmRGB(hex: "#44443E").color,
                    HolmRGB(hex: "#767670").color,
                    HolmRGB(hex: "#B3B3AC").color,
                    HolmRGB(hex: "#F5F5F0").color,
                ]
            } else {
                return [
                    HolmRGB(hex: "#EFEFE9").color,
                    HolmRGB(hex: "#C8C8C2").color,
                    HolmRGB(hex: "#8E8E88").color,
                    HolmRGB(hex: "#4A4A46").color,
                    HolmRGB(hex: "#000000").color,
                ]
            }
        }
        return [
            subtleColor,
            accentColor.opacity(isDark ? 0.28 : 0.22),
            accentColor.opacity(isDark ? 0.50 : 0.44),
            accentColor.opacity(isDark ? 0.75 : 0.70),
            accentColor,
        ]
    }
}

// MARK: - Design Tokens

/// Cross-platform Apple HIG & Theme Studio Design Tokens shared across `HolmKit` primitives.
public enum DesignTokens {
    public enum Spacing {
        public static let xs: CGFloat = 4
        public static let sm: CGFloat = 8
        public static let md: CGFloat = 12
        public static let lg: CGFloat = 16
        public static let xl: CGFloat = 24
    }

    public enum Radius {
        public static let sm: CGFloat = 8
        public static let md: CGFloat = 12
        public static let lg: CGFloat = 16
        public static let pill: CGFloat = 999
    }

    /// Nordic Deep Pine Green + Warm Porcelain + Slate Gray canonical brand palette (v1.2.0).
    public enum Brand {
        public static func adaptive(lightHex: String, darkHex: String) -> Color {
            let light = HolmRGB(hex: lightHex)
            let dark = HolmRGB(hex: darkHex)
            #if os(macOS)
            return Color(nsColor: NSColor(name: nil) { appearance in
                let best = appearance.bestMatch(from: [.darkAqua, .aqua])
                let rgb = (best == .darkAqua) ? dark : light
                return NSColor(srgbRed: rgb.red, green: rgb.green, blue: rgb.blue, alpha: rgb.alpha)
            })
            #elseif canImport(UIKit)
            return Color(uiColor: UIColor { traits in
                let rgb = (traits.userInterfaceStyle == .dark) ? dark : light
                return UIColor(red: rgb.red, green: rgb.green, blue: rgb.blue, alpha: rgb.alpha)
            })
            #else
            return light.color
            #endif
        }

        public static let pineAccent: Color = adaptive(lightHex: "#15584D", darkHex: "#4FB89C")
        public static let pineHover: Color = adaptive(lightHex: "#0F463D", darkHex: "#63C9AE")
        public static let pineMist: Color = adaptive(lightHex: "#E4EDE5", darkHex: "#182924")
        public static let pineForeground: Color = adaptive(lightHex: "#FFFFFF", darkHex: "#0B1A16")
        public static let slateAccent: Color = adaptive(lightHex: "#3E544E", darkHex: "#8FA6A0")
        public static let porcelainCanvas: Color = adaptive(lightHex: "#F6F7F2", darkHex: "#111513")
        public static let cardSurface: Color = adaptive(lightHex: "#FFFFFF", darkHex: "#191F1D")
        public static let inkPrimary: Color = adaptive(lightHex: "#172E2B", darkHex: "#ECF2EF")
        public static let inkSecondary: Color = adaptive(lightHex: "#52645E", darkHex: "#94A8A0")
        public static let hairlineBorder: Color = adaptive(lightHex: "#D8E0D8", darkHex: "#293430")
    }

    public static var cardBackground: Color {
        Brand.cardSurface
    }

    public static var surfaceBackground: Color {
        Brand.porcelainCanvas
    }

    public static var subtleBorder: Color {
        Brand.hairlineBorder
    }

    /// Resolves any `HolmThemeSpec` + `isDark` pair into exact WCAG AA tokens matching `crates/holm-html`.
    public static func resolveTheme(_ spec: HolmThemeSpec, isDark: Bool) -> HolmResolvedTheme {
        let effectiveIsDark: Bool
        if let appearance = spec.customDesign?.appearance {
            switch appearance {
            case .light: effectiveIsDark = false
            case .dark: effectiveIsDark = true
            case .system: effectiveIsDark = isDark
            }
        } else {
            effectiveIsDark = isDark
        }

        let base: (
            surface: String,
            card: String,
            cardAlpha: Double,
            subtle: String,
            textPrimary: String,
            textSecondary: String,
            textTertiary: String,
            accent: String,
            accentFg: String,
            border: String,
            borderAlpha: Double,
            borderWidth: CGFloat,
            grid: String,
            gridAlpha: Double,
            rSM: CGFloat,
            rMD: CGFloat,
            rLG: CGFloat,
            hardShadow: CGFloat,
            glowRadius: CGFloat,
            glass: Bool,
            paperDots: Bool,
            telemetryGrid: Bool,
            gradient: Bool,
            mono: Bool,
            headingDesign: Font.Design,
            bodyDesign: Font.Design,
            pieHex: [String]
        ) = switch (spec.style, effectiveIsDark) {
        case (.native, false):
            ("#F6F7F2", "#FFFFFF", 1.0, "#E4EDE5", "#172E2B", "#52645E", "#52645E",
             "#15584D", "#FFFFFF", "#D8E0D8", 1.0, 1.0, "#172E2B", 0.08,
             6, 10, 14, 0, 0, false, false, false, false, false, .default, .default,
             ["#15584D", "#3E544E", "#A44A1A", "#4F46E5", "#B8292F", "#6D28D9", "#52645E"])
        case (.native, true):
            ("#111513", "#191F1D", 1.0, "#182924", "#ECF2EF", "#94A8A0", "#94A8A0",
             "#4FB89C", "#0B1A16", "#293430", 1.0, 1.0, "#ECF2EF", 0.08,
             6, 10, 14, 0, 0, false, false, false, false, false, .default, .default,
             ["#4FB89C", "#8FA6A0", "#FBBF24", "#818CF8", "#FB7185", "#A78BFA", "#94A8A0"])
        case (.editorialPaper, false):
            ("#F8F4EC", "#FCF9F2", 1.0, "#EFE9DC", "#221D18", "#574D43", "#5F554A",
             "#B8292F", "#FFFFFF", "#D8CEBD", 1.0, 1.0, "#574D43", 0.16,
             2, 3, 4, 0, 0, false, true, false, false, false, .serif, .default,
             ["#B8292F", "#6E5A48", "#3E6B4F", "#2B4666", "#846324", "#6B5B4F", "#8A8174"])
        case (.editorialPaper, true):
            ("#1B1814", "#24201A", 1.0, "#2D2820", "#EFE8DA", "#BDB3A2", "#A89E8E",
             "#E88580", "#1B1814", "#3C352B", 1.0, 1.0, "#EFE8DA", 0.12,
             2, 3, 4, 0, 0, false, true, false, false, false, .serif, .default,
             ["#E88580", "#9AB39A", "#D9B179", "#8FA3C4", "#C9929C", "#B8A596", "#9A9183"])
        case (.swissBrutal, false):
            ("#F4F0E6", "#FFFDF7", 1.0, "#EAE3D2", "#161616", "#3A3834", "#4D4A44",
             "#C9321E", "#FFFFFF", "#161616", 1.0, 2.0, "#161616", 0.22,
             2, 2, 2, 3, 0, false, false, false, false, false, .default, .default,
             ["#C9321E", "#1A53A6", "#1F6F50", "#A44A1A", "#6B21A8", "#161616", "#525252"])
        case (.swissBrutal, true):
            ("#141414", "#1E1E1E", 1.0, "#292929", "#FFFFFF", "#D4D4D4", "#BDBDBD",
             "#FF7A59", "#141414", "#F5F5F5", 1.0, 2.0, "#F5F5F5", 0.22,
             2, 2, 2, 3, 0, false, false, false, false, false, .default, .default,
             ["#FF7A59", "#58A6FF", "#3FB950", "#F2CC60", "#D2A8FF", "#F5F5F5", "#A3A3A3"])
        case (.cyberTelemetry, false):
            ("#EBF1F5", "#F7FAFC", 1.0, "#DFE9F0", "#0F2130", "#3D5568", "#435B6E",
             "#00796B", "#FFFFFF", "#9AB3C4", 1.0, 1.0, "#0F2130", 0.12,
             4, 6, 6, 0, 0, false, false, true, false, false, .monospaced, .monospaced,
             ["#00796B", "#0284C7", "#B45309", "#4F46E5", "#BE123C", "#0F766E", "#475569"])
        case (.cyberTelemetry, true):
            ("#0A0F14", "#111922", 1.0, "#182330", "#E6F4F1", "#8BA7B3", "#8BA7B3",
             "#00D4AA", "#0A0F14", "#00E5B4", 0.28, 1.0, "#00D4AA", 0.13,
             4, 6, 6, 0, 10, false, false, true, false, false, .monospaced, .monospaced,
             ["#00D4AA", "#38BDF8", "#FBBF24", "#818CF8", "#FB7185", "#2DD4BF", "#8BA7B3"])
        case (.bentoGlass, false):
            ("#F7F7F5", "#FFFFFF", 0.88, "#EFEFED", "#181A1D", "#484F5A", "#525B66",
             "#2F3A47", "#FFFFFF", "#C6CCD2", 0.85, 1.0, "#181A1D", 0.08,
             8, 12, 16, 0, 0, true, false, false, true, false, .default, .default,
             ["#2F3A47", "#C62E24", "#1D4E89", "#1F6F50", "#A44A1A", "#6D28D9", "#64748B"])
        case (.bentoGlass, true):
            ("#101318", "#1B2029", 0.78, "#252B36", "#F3F5FA", "#B6BECF", "#A4ADBF",
             "#8FA8C8", "#101318", "#FFFFFF", 0.14, 1.0, "#F3F5FA", 0.10,
             8, 12, 16, 0, 0, true, false, false, true, false, .default, .default,
             ["#8FA8C8", "#F87171", "#60A5FA", "#34D399", "#FB923C", "#C084FC", "#94A3B8"])
        case (.einkMono, false):
            ("#F4F4F0", "#FFFFFF", 1.0, "#E9E9E3", "#000000", "#404040", "#4A4A4A",
             "#000000", "#FFFFFF", "#000000", 1.0, 1.5, "#000000", 0.25,
             2, 2, 2, 0, 0, false, false, false, false, true, .default, .default,
             ["#000000", "#3D3D3D", "#666666", "#8C8C8C", "#B0B0B0", "#D1D1CC", "#262626"])
        case (.einkMono, true):
            ("#121210", "#1A1A17", 1.0, "#262622", "#F5F5F0", "#C4C4BE", "#B3B3AC",
             "#F5F5F0", "#121210", "#F5F5F0", 1.0, 1.5, "#F5F5F0", 0.25,
             2, 2, 2, 0, 0, false, false, false, false, true, .default, .default,
             ["#F5F5F0", "#C9C9C2", "#9E9E97", "#767670", "#52524D", "#33332F", "#E0E0D8"])
        case (.washiJournal, false):
            ("#F7F2E7", "#FCF9F2", 1.0, "#EEE7D7", "#231E18", "#534A3F", "#5E5448",
             "#B83B2A", "#FFFFFF", "#2B4666", 0.48, 1.0, "#2B4666", 0.13,
             4, 6, 8, 0, 0, false, false, false, false, false, .serif, .default,
             ["#B83B2A", "#2B4666", "#3E6B4F", "#846324", "#7E5B69", "#695D51", "#8C8276"])
        case (.washiJournal, true):
            ("#1A1714", "#24201B", 1.0, "#2F2922", "#F2ECE1", "#C2B7A6", "#ADA18F",
             "#E59886", "#1A1714", "#6E8AAB", 0.45, 1.0, "#F2ECE1", 0.10,
             4, 6, 8, 0, 0, false, false, false, false, false, .serif, .default,
             ["#E59886", "#88B0C2", "#A4BD8E", "#E0B473", "#C79AAE", "#B5A594", "#988F83"])
        case (.retroArcade, false):
            ("#E9F0DF", "#F6FAEF", 1.0, "#DCE6CE", "#182618", "#3A4D35", "#43573D",
             "#235A2C", "#FFFFFF", "#2B4628", 1.0, 2.0, "#182618", 0.18,
             2, 2, 2, 2, 0, false, false, false, false, false, .monospaced, .monospaced,
             ["#235A2C", "#546E22", "#A14B16", "#2C4D75", "#7B335E", "#3B5239", "#617255"])
        case (.retroArcade, true):
            ("#0F1612", "#17221B", 1.0, "#1F2E24", "#D8F3B8", "#9CB88A", "#8CA87B",
             "#8BD95A", "#0F1612", "#5F9E4A", 0.65, 2.0, "#8BD95A", 0.14,
             2, 2, 2, 2, 6, false, false, false, false, false, .monospaced, .monospaced,
             ["#8BD95A", "#C4E86B", "#F2A65A", "#6EC6E6", "#E58FD8", "#7BA86C", "#9CB88A"])
        case (.filmStudio, false):
            ("#F5F2EB", "#FBF9F4", 1.0, "#EBE5D9", "#231E1A", "#524942", "#5C524A",
             "#846324", "#FFFFFF", "#CFC4B2", 1.0, 1.0, "#231E1A", 0.10,
             2, 4, 6, 0, 0, false, false, false, false, false, .serif, .default,
             ["#846324", "#7A4F2B", "#525B66", "#3D5A66", "#6D4C52", "#5E5650", "#847B74"])
        case (.filmStudio, true):
            ("#120F0F", "#1C1717", 1.0, "#272020", "#F2E9E4", "#C2B2AC", "#B09F99",
             "#E3B86A", "#120F0F", "#3B3131", 1.0, 1.0, "#F2E9E4", 0.10,
             2, 4, 6, 0, 6, false, false, false, false, false, .serif, .default,
             ["#E3B86A", "#F07167", "#9BB1C4", "#84A9B8", "#C8959E", "#B2A49C", "#948A84"])
        case (.botanicalZen, false):
            ("#FAF6EE", "#FCFBF6", 1.0, "#EFF0E6", "#1D2921", "#455549", "#4F6053",
             "#3E6B4F", "#FFFFFF", "#3E6B4F", 0.36, 1.0, "#3E6B4F", 0.10,
             6, 10, 14, 0, 0, false, true, false, false, false, .serif, .default,
             ["#3E6B4F", "#2B6244", "#8F6B4A", "#4F6B7A", "#7A625B", "#5C6B5E", "#829183"])
        case (.botanicalZen, true):
            ("#111713", "#19221C", 1.0, "#222E26", "#E8EFE9", "#AEBEB1", "#9BAC9E",
             "#81C798", "#111713", "#385241", 1.0, 1.0, "#E8EFE9", 0.08,
             6, 10, 14, 0, 0, false, true, false, false, false, .serif, .default,
             ["#81C798", "#9EC496", "#CFA882", "#88B4C4", "#BFA198", "#92A895", "#7C8F7E"])
        case (.blueprintArch, false):
            ("#F1F6FB", "#F8FBFE", 1.0, "#E4EEF7", "#0F2742", "#324E6E", "#3B5878",
             "#1D4E89", "#FFFFFF", "#1D4E89", 0.34, 1.0, "#1D4E89", 0.14,
             2, 3, 4, 0, 0, false, false, true, false, false, .monospaced, .default,
             ["#1D4E89", "#B45E0C", "#2B8A8E", "#1E6F9F", "#4C4B8C", "#2E4A66", "#5D7894"])
        case (.blueprintArch, true):
            ("#0B1B2E", "#122742", 1.0, "#1A3557", "#E8F2FC", "#A9C6E2", "#97B6D5",
             "#7CC4FA", "#0B1B2E", "#3B6C9E", 0.9, 1.0, "#7CC4FA", 0.16,
             2, 3, 4, 0, 0, false, false, true, false, false, .monospaced, .default,
             ["#7CC4FA", "#FCD34D", "#5EEAD4", "#67E8F9", "#A5B4FC", "#93C5FD", "#7EA3C4"])
        case (.warmClay, false):
            ("#FAF3EA", "#FDF9F3", 1.0, "#F0E5D7", "#291F18", "#5B473C", "#655145",
             "#A44A1A", "#FFFFFF", "#D8C4B0", 1.0, 1.0, "#5B473C", 0.11,
             10, 14, 18, 0, 0, false, false, false, true, false, .rounded, .rounded,
             ["#A44A1A", "#2A694B", "#B87A40", "#597180", "#8D5668", "#756054", "#98867A"])
        case (.warmClay, true):
            ("#1B1411", "#261D19", 1.0, "#332721", "#F5EAE3", "#CCB5A8", "#BA9F92",
             "#E79D7F", "#1B1411", "#45362E", 1.0, 1.0, "#F5EAE3", 0.09,
             10, 14, 18, 0, 0, false, false, false, true, false, .rounded, .rounded,
             ["#E79D7F", "#72C69B", "#E0AA70", "#91B0C4", "#CE92A6", "#BFA698", "#9D8B80"])
        }

        // Apply optional curated accent override (eink_mono remains strictly zero-color).
        var surfaceHex = base.surface
        var cardHex = base.card
        var cardAlpha = base.cardAlpha
        var subtleHex = base.subtle
        var textPrimaryHex = base.textPrimary
        var textSecondaryHex = base.textSecondary
        var textTertiaryHex = base.textTertiary
        var accentHex = base.accent
        var accentFgHex = base.accentFg
        var accentSecondaryHex: String? = nil
        var borderHex = base.border
        var borderAlpha = base.borderAlpha
        var borderWidth = base.borderWidth
        var radiusSM = base.rSM
        var radiusMD = base.rMD
        var radiusLG = base.rLG
        var pieHex = base.pieHex

        if !base.mono, let overrideName = HolmThemeSpec.sanitizeAccent(spec.accent) {
            let pair = curatedAccentHexPair(named: overrideName, isDark: effectiveIsDark)
            accentHex = pair.accent
            accentFgHex = pair.fg
            if !pieHex.isEmpty { pieHex[0] = accentHex }
        }

        // Apply optional Theme Pack palette (6x2 closed slots, monochrome guard preserved).
        if !base.mono, let pack = spec.packPalette {
            let mode = effectiveIsDark ? pack.dark : pack.light
            if let v = HolmCustomThemeDesign.sanitizeHex(mode.bgSurface) { surfaceHex = v }
            if let v = HolmCustomThemeDesign.sanitizeHex(mode.bgCard) { cardHex = v }
            if let v = HolmCustomThemeDesign.sanitizeHex(mode.textPrimary) { textPrimaryHex = v }
            if let v = HolmCustomThemeDesign.sanitizeHex(mode.textSecondary) { textSecondaryHex = v }
            if let v = HolmCustomThemeDesign.sanitizeHex(mode.accent) {
                accentHex = v
                if !pieHex.isEmpty { pieHex[0] = v }
            }
            if let v = HolmCustomThemeDesign.sanitizeHex(mode.accentFg) { accentFgHex = v }
            subtleHex = HolmRGB.mix(HolmRGB(hex: surfaceHex), HolmRGB(hex: textPrimaryHex), t: effectiveIsDark ? 0.08 : 0.05).hexString
            textTertiaryHex = textSecondaryHex
        }

        // Apply surface knob overrides.
        var usesGlass = base.glass
        var usesPaperDots = base.paperDots
        var usesTelemetryGrid = base.telemetryGrid
        var usesAmbientGradient = base.gradient
        var hardShadow = base.hardShadow
        var glowRadius = base.glowRadius
        var customSurfacePattern: String? = nil
        switch spec.surface {
        case .auto: break
        case .clean:
            usesGlass = false
            usesPaperDots = false
            usesTelemetryGrid = false
        case .textured:
            usesPaperDots = true
            usesGlass = false
        case .glass:
            usesGlass = true
        case .flat:
            usesGlass = false
            usesPaperDots = false
            usesTelemetryGrid = false
            hardShadow = 0
            glowRadius = 0
        }

        // Apply A8 Agent-authored custom design overrides layered atop preset baseline.
        if let custom = spec.customDesign, !custom.isEmpty {
            let followsSystemAppearance = (custom.appearance == nil || custom.appearance == .system)
            let customCanvasIsLight = custom.canvasBg.map { HolmRGB(hex: $0).relativeLuminance > 0.45 }
            let customCanvasIsDark = custom.canvasBg.map { HolmRGB(hex: $0).relativeLuminance < 0.12 }
            let allowCustomSurfaces: Bool
            if followsSystemAppearance && effectiveIsDark && (customCanvasIsLight == true) {
                // Safe dark-mode derivation: do not blind dark-mode users with a light-only canvas.
                allowCustomSurfaces = false
            } else if followsSystemAppearance && !effectiveIsDark && (customCanvasIsDark == true) {
                allowCustomSurfaces = false
            } else {
                allowCustomSurfaces = true
            }

            if allowCustomSurfaces {
                var surfacesChanged = false
                if let canvas = custom.canvasBg, (!base.mono || HolmRGB(hex: canvas).isNearGrayscale) {
                    surfaceHex = canvas
                    usesAmbientGradient = false
                    surfacesChanged = true
                }
                if let card = custom.cardBg, (!base.mono || HolmRGB(hex: card).isNearGrayscale) {
                    cardHex = card
                    cardAlpha = 1.0
                    surfacesChanged = true
                } else if surfacesChanged {
                    let sRGB = HolmRGB(hex: surfaceHex)
                    let target = sRGB.relativeLuminance >= 0.4 ? HolmRGB(hex: "#FFFFFF") : HolmRGB(hex: "#262626")
                    cardHex = HolmRGB.mix(sRGB, target, t: 0.35).hexString
                    cardAlpha = 1.0
                }
                if surfacesChanged {
                    let sRGB = HolmRGB(hex: surfaceHex)
                    let shift = sRGB.relativeLuminance >= 0.4 ? HolmRGB(hex: "#000000") : HolmRGB(hex: "#FFFFFF")
                    subtleHex = HolmRGB.mix(sRGB, shift, t: 0.06).hexString
                }
                if let ink1 = custom.inkPrimary, (!base.mono || HolmRGB(hex: ink1).isNearGrayscale) {
                    textPrimaryHex = ink1
                }
                if let ink2 = custom.inkSecondary, (!base.mono || HolmRGB(hex: ink2).isNearGrayscale) {
                    textSecondaryHex = ink2
                    textTertiaryHex = ink2
                }
                if let border = custom.borderColor, (!base.mono || HolmRGB(hex: border).isNearGrayscale) {
                    borderHex = border
                    borderAlpha = 1.0
                }
            }

            if !base.mono {
                if let customAccent = custom.accent {
                    accentHex = customAccent
                    if !pieHex.isEmpty { pieHex[0] = customAccent }
                }
                if let customAccentFg = custom.accentFg {
                    accentFgHex = customAccentFg
                } else if custom.accent != nil {
                    accentFgHex = HolmRGB.accessibleOnColor(for: HolmRGB(hex: accentHex)).hexString
                }
                if let customSecondary = custom.accentSecondary {
                    accentSecondaryHex = customSecondary
                    if pieHex.count > 1 { pieHex[1] = customSecondary }
                }
            }

            // Deterministic WCAG AA safety net for custom theme colors (>= 4.5:1).
            let sRGB = HolmRGB(hex: surfaceHex)
            let cRGB = HolmRGB(hex: cardHex, alpha: cardAlpha).blended(over: sRGB)
            let bgs = [sRGB, cRGB]
            let healedPrimary = HolmRGB.healContrast(foreground: HolmRGB(hex: textPrimaryHex), against: bgs, minRatio: 4.5, targetRatio: 7.0)
            let healedSecondary = HolmRGB.healContrast(foreground: HolmRGB(hex: textSecondaryHex), against: bgs, minRatio: 4.5, targetRatio: 5.5)
            let healedTertiary = HolmRGB.healContrast(foreground: HolmRGB(hex: textTertiaryHex), against: bgs, minRatio: 4.5, targetRatio: 5.0)
            let healedAccent = HolmRGB.healContrast(foreground: HolmRGB(hex: accentHex), against: bgs, minRatio: 4.5, targetRatio: 5.0)
            let rawAccentFg = HolmRGB(hex: accentFgHex)
            let healedAccentFg = HolmRGB.contrastRatio(rawAccentFg, healedAccent) >= 4.5
                ? rawAccentFg
                : HolmRGB.accessibleOnColor(for: healedAccent)

            textPrimaryHex = healedPrimary.hexString
            textSecondaryHex = healedSecondary.hexString
            textTertiaryHex = healedTertiary.hexString
            accentHex = healedAccent.hexString
            accentFgHex = healedAccentFg.hexString
            if !pieHex.isEmpty { pieHex[0] = accentHex }

            if let r = custom.cardRadius {
                let clamped = CGFloat(min(r, 24))
                radiusMD = clamped
                radiusSM = max(0, clamped - 4)
                radiusLG = min(28, clamped + 4)
            }
            if let bw = custom.borderWidth {
                let clamped = min(bw, 3)
                borderWidth = clamped == 0 ? 0.5 : CGFloat(clamped)
            }
            if let shadow = custom.shadowStyle {
                switch shadow {
                case "none":
                    hardShadow = 0
                    glowRadius = 0
                    usesGlass = false
                case "soft":
                    hardShadow = 0
                    glowRadius = 0
                case "hard":
                    hardShadow = max(hardShadow, 3)
                case "frosted":
                    usesGlass = true
                case "recessed":
                    hardShadow = 0
                default:
                    break
                }
            }
            if let pattern = custom.surfacePattern {
                customSurfacePattern = pattern
                if pattern == "none" {
                    usesPaperDots = false
                    usesTelemetryGrid = false
                }
            }
        }

        // Apply typography knob overrides.
        let headingDesign: Font.Design
        let bodyDesign: Font.Design
        switch spec.typography {
        case .auto:
            headingDesign = base.headingDesign
            bodyDesign = base.bodyDesign
        case .sans:
            headingDesign = .default
            bodyDesign = .default
        case .serif:
            headingDesign = .serif
            bodyDesign = .serif
        case .mono:
            headingDesign = .monospaced
            bodyDesign = .monospaced
        case .rounded:
            headingDesign = .rounded
            bodyDesign = .rounded
        }

        // Apply density knob.
        let cardPadding: CGFloat = spec.density == .compact ? 10 : 14
        let sectionSpacing: CGFloat = spec.density == .compact ? 8 : 16

        let chartStyle = switch spec.style {
        case .native:
            HolmChartVisualStyle(
                barCornerRadius: 4, barBorderWidth: 0, lineStrokeWidth: 2.2,
                usesSteppedLine: false, usesGlowingLine: false, usesSmoothCurve: true,
                areaOpacity: 0.14, pieInnerRadiusRatio: 0.55, pieAngularInset: 1.5,
                pieCornerRadius: 4, horizontalBarHeight: 18, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .editorialPaper:
            HolmChartVisualStyle(
                barCornerRadius: 0, barBorderWidth: 0, lineStrokeWidth: 1.8,
                usesSteppedLine: false, usesGlowingLine: false, usesSmoothCurve: false,
                areaOpacity: 0.10, pieInnerRadiusRatio: 0.49, pieAngularInset: 1.0,
                pieCornerRadius: 0, horizontalBarHeight: 16, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .swissBrutal:
            HolmChartVisualStyle(
                barCornerRadius: 0, barBorderWidth: 1.8, lineStrokeWidth: 2.6,
                usesSteppedLine: true, usesGlowingLine: false, usesSmoothCurve: false,
                areaOpacity: 0.18, pieInnerRadiusRatio: 0.0, pieAngularInset: 2.0,
                pieCornerRadius: 0, horizontalBarHeight: 18, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .cyberTelemetry:
            HolmChartVisualStyle(
                barCornerRadius: 1, barBorderWidth: 0, lineStrokeWidth: 2.0,
                usesSteppedLine: false, usesGlowingLine: true, usesSmoothCurve: false,
                areaOpacity: 0.22, pieInnerRadiusRatio: 0.68, pieAngularInset: 1.5,
                pieCornerRadius: 0, horizontalBarHeight: 12, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .bentoGlass:
            HolmChartVisualStyle(
                barCornerRadius: 10, barBorderWidth: 0, lineStrokeWidth: 2.4,
                usesSteppedLine: false, usesGlowingLine: false, usesSmoothCurve: true,
                areaOpacity: 0.30, pieInnerRadiusRatio: 0.61, pieAngularInset: 2.2,
                pieCornerRadius: 6, horizontalBarHeight: 18, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .einkMono:
            HolmChartVisualStyle(
                barCornerRadius: 0, barBorderWidth: 1.5, lineStrokeWidth: 2.0,
                usesSteppedLine: false, usesGlowingLine: false, usesSmoothCurve: false,
                areaOpacity: 0.16, pieInnerRadiusRatio: 0.51, pieAngularInset: 1.5,
                pieCornerRadius: 0, horizontalBarHeight: 16, usesMonochromeInk: true,
                piePaletteHex: pieHex
            )
        case .washiJournal:
            HolmChartVisualStyle(
                barCornerRadius: 3, barBorderWidth: 0, lineStrokeWidth: 2.0,
                usesSteppedLine: false, usesGlowingLine: false, usesSmoothCurve: true,
                areaOpacity: 0.14, pieInnerRadiusRatio: 0.49, pieAngularInset: 1.2,
                pieCornerRadius: 2, horizontalBarHeight: 17, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .retroArcade:
            HolmChartVisualStyle(
                barCornerRadius: 0, barBorderWidth: 1.6, lineStrokeWidth: 2.4,
                usesSteppedLine: true, usesGlowingLine: false, usesSmoothCurve: false,
                areaOpacity: 0.20, pieInnerRadiusRatio: 0.0, pieAngularInset: 2.0,
                pieCornerRadius: 0, horizontalBarHeight: 16, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .filmStudio:
            HolmChartVisualStyle(
                barCornerRadius: 1, barBorderWidth: 0, lineStrokeWidth: 2.0,
                usesSteppedLine: false, usesGlowingLine: false, usesSmoothCurve: false,
                areaOpacity: 0.16, pieInnerRadiusRatio: 0.58, pieAngularInset: 1.5,
                pieCornerRadius: 1, horizontalBarHeight: 14, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .botanicalZen:
            HolmChartVisualStyle(
                barCornerRadius: 3, barBorderWidth: 0, lineStrokeWidth: 2.0,
                usesSteppedLine: false, usesGlowingLine: false, usesSmoothCurve: true,
                areaOpacity: 0.16, pieInnerRadiusRatio: 0.58, pieAngularInset: 1.5,
                pieCornerRadius: 3, horizontalBarHeight: 17, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .blueprintArch:
            HolmChartVisualStyle(
                barCornerRadius: 0, barBorderWidth: 1.0, lineStrokeWidth: 1.8,
                usesSteppedLine: true, usesGlowingLine: false, usesSmoothCurve: false,
                areaOpacity: 0.12, pieInnerRadiusRatio: 0.68, pieAngularInset: 1.5,
                pieCornerRadius: 0, horizontalBarHeight: 14, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        case .warmClay:
            HolmChartVisualStyle(
                barCornerRadius: 10, barBorderWidth: 0, lineStrokeWidth: 2.4,
                usesSteppedLine: false, usesGlowingLine: false, usesSmoothCurve: true,
                areaOpacity: 0.22, pieInnerRadiusRatio: 0.60, pieAngularInset: 2.0,
                pieCornerRadius: 6, horizontalBarHeight: 18, usesMonochromeInk: false,
                piePaletteHex: pieHex
            )
        }

        return HolmResolvedTheme(
            spec: spec,
            isDark: effectiveIsDark,
            surfaceHex: surfaceHex,
            cardHex: cardHex,
            cardAlpha: cardAlpha,
            subtleHex: subtleHex,
            textPrimaryHex: textPrimaryHex,
            textSecondaryHex: textSecondaryHex,
            textTertiaryHex: textTertiaryHex,
            accentHex: accentHex,
            accentForegroundHex: accentFgHex,
            accentSecondaryHex: accentSecondaryHex,
            borderHex: borderHex,
            borderAlpha: borderAlpha,
            borderWidth: borderWidth,
            gridLineHex: base.grid,
            gridLineAlpha: base.gridAlpha,
            radiusSM: radiusSM,
            radiusMD: radiusMD,
            radiusLG: radiusLG,
            cardPadding: cardPadding,
            sectionSpacing: sectionSpacing,
            hardShadowOffset: hardShadow,
            glowShadowRadius: glowRadius,
            usesGlassBackdrop: usesGlass,
            usesPaperDots: usesPaperDots,
            usesTelemetryGrid: usesTelemetryGrid,
            usesAmbientGradient: usesAmbientGradient,
            isMonochrome: base.mono,
            customSurfacePattern: customSurfacePattern,
            headingFontDesign: headingDesign,
            bodyFontDesign: bodyDesign,
            chart: chartStyle
        )
    }

    public static func curatedAccentHexPair(named name: String, isDark: Bool) -> (accent: String, fg: String) {
        if isDark {
            switch name.lowercased() {
            case "pine": return ("#4FB89C", "#0B1A16")
            case "slate": return ("#8FA6A0", "#111513")
            case "amber": return ("#F59E0B", "#14120A")
            case "orange": return ("#FB923C", "#141414")
            case "emerald", "green": return ("#34D399", "#0A1410")
            case "indigo": return ("#818CF8", "#10131C")
            case "blue": return ("#60A5FA", "#0B1929")
            case "teal", "mint": return ("#2DD4BF", "#0A1414")
            case "cyan": return ("#22D3EE", "#0A1418")
            case "yellow": return ("#FACC15", "#14120A")
            case "red", "rose": return ("#F87171", "#1C0C0C")
            case "pink": return ("#F472B6", "#1C0D16")
            case "purple": return ("#C084FC", "#160E21")
            case "brown": return ("#D6A47C", "#1B140F")
            case "gray": return ("#A1A1AA", "#141416")
            case "neutral": return ("#E4E4E7", "#141416")
            default: return ("#4FB89C", "#0B1A16")
            }
        } else {
            switch name.lowercased() {
            case "pine": return ("#15584D", "#FFFFFF")
            case "slate": return ("#3E544E", "#FFFFFF")
            case "amber": return ("#8F5C00", "#FFFFFF")
            case "orange": return ("#C2410C", "#FFFFFF")
            case "emerald": return ("#047857", "#FFFFFF")
            case "green": return ("#15803D", "#FFFFFF")
            case "indigo": return ("#4338CA", "#FFFFFF")
            case "blue", "sky": return ("#0066CC", "#FFFFFF")
            case "teal", "mint": return ("#0F766E", "#FFFFFF")
            case "cyan": return ("#0E7490", "#FFFFFF")
            case "yellow": return ("#854D0E", "#FFFFFF")
            case "red", "rose": return ("#B91C1C", "#FFFFFF")
            case "pink": return ("#BE185D", "#FFFFFF")
            case "purple": return ("#7E22CE", "#FFFFFF")
            case "brown": return ("#78350F", "#FFFFFF")
            case "gray": return ("#52525B", "#FFFFFF")
            case "neutral": return ("#1F2937", "#FFFFFF")
            default: return ("#15584D", "#FFFFFF")
            }
        }
    }

    public static func toneColor(_ tone: SemanticTone, accent: Color = Brand.pineAccent) -> Color {
        switch tone {
        case .neutral:
            return .primary
        case .accent:
            return accent
        case .positive:
            return .green
        case .warning:
            return .orange
        case .critical:
            return .red
        }
    }

    public static func toneColor(_ tone: SemanticTone, theme: HolmResolvedTheme) -> Color {
        if theme.isMonochrome {
            return tone == .neutral ? theme.textPrimaryColor : theme.accentColor
        }
        return toneColor(tone, accent: theme.accentColor)
    }

    public static func accentColor(named name: String) -> Color {
        switch name.lowercased() {
        case "pine":
            return Brand.pineAccent
        case "slate":
            return Brand.slateAccent
        case "amber", "orange":
            return .orange
        case "emerald", "green":
            return .green
        case "indigo":
            return .indigo
        case "rose", "red":
            return .red
        case "sky", "blue":
            return .blue
        case "purple":
            return .purple
        case "teal":
            return .teal
        case "cyan":
            return .cyan
        case "mint":
            return .mint
        case "yellow":
            return .yellow
        case "pink":
            return .pink
        case "brown":
            return .brown
        case "gray":
            return .gray
        case "neutral":
            return .primary
        default:
            return Brand.pineAccent
        }
    }

    public static func font(for style: TextStyleKind, design: Font.Design = .default) -> Font {
        switch style {
        case .title:
            return .system(.title2, design: design, weight: .semibold)
        case .headline:
            return .system(.headline, design: design)
        case .subheadline:
            return .system(.subheadline, design: design)
        case .body:
            return .system(.body, design: design)
        case .caption:
            return .system(.caption, design: design)
        case .footnote:
            return .system(.footnote, design: design)
        case .mono:
            return .system(.body, design: .monospaced)
        }
    }
}

// MARK: - SwiftUI Environment & Declarative Surface/Banner Helpers

private struct HolmThemeSpecKey: EnvironmentKey {
    static let defaultValue: HolmThemeSpec = .default
}

public extension EnvironmentValues {
    var holmThemeSpec: HolmThemeSpec {
        get { self[HolmThemeSpecKey.self] }
        set { self[HolmThemeSpecKey.self] = newValue }
    }
}

public extension View {
    func holmTheme(_ spec: HolmThemeSpec) -> some View {
        environment(\.holmThemeSpec, spec)
    }

    /// Applies card fill, border, corner radius, and morphological `elevationModel`
    /// (`flat`, `softShadow`, `hardOffset`, `frosted`, `recessed`) matching `crates/holm-html/src/assets.rs`.
    func holmThemedCard(theme: HolmResolvedTheme, radius: CGFloat? = nil) -> some View {
        let r = radius ?? theme.radiusMD
        let shape = RoundedRectangle(cornerRadius: r)
        let elevation = theme.morphology.elevationModel
        let effectiveFrosted = theme.usesGlassBackdrop || elevation == .frosted
        let effectiveHardOffset: CGFloat = elevation == .hardOffset
            ? max(theme.hardShadowOffset, 3)
            : (elevation == .flat ? 0 : theme.hardShadowOffset)
        let effectiveSoftShadow = elevation == .softShadow || theme.usesClayShadow
        let effectiveRecessed = elevation == .recessed

        return self
            .background(HolmThemedCardBackgroundView(theme: theme, shape: shape, effectiveFrosted: effectiveFrosted, effectiveRecessed: effectiveRecessed))
            .overlay(HolmThemedCardOverlayView(theme: theme, shape: shape, effectiveRecessed: effectiveRecessed))
            .background(HolmThemedCardHardShadowView(theme: theme, shape: shape, offset: effectiveHardOffset))
            .shadow(
                color: primaryShadowColor(theme: theme, effectiveSoftShadow: effectiveSoftShadow),
                radius: theme.usesClayShadow ? 8 : (effectiveSoftShadow ? 10 : theme.glowShadowRadius),
                x: theme.usesClayShadow ? 4 : 0,
                y: theme.usesClayShadow ? 4 : (effectiveSoftShadow ? 3 : 0)
            )
            .shadow(
                color: secondaryShadowColor(theme: theme),
                radius: theme.usesClayShadow ? 6 : 0,
                x: theme.usesClayShadow ? -3 : 0,
                y: theme.usesClayShadow ? -3 : 0
            )
    }

    private func primaryShadowColor(theme: HolmResolvedTheme, effectiveSoftShadow: Bool) -> Color {
        if theme.usesClayShadow {
            return theme.isDark ? Color.black.opacity(0.36) : theme.accentColor.opacity(0.11)
        }
        if effectiveSoftShadow {
            return Color.black.opacity(theme.isDark ? 0.28 : 0.07)
        }
        return theme.glowShadowRadius > 0 ? theme.accentColor.opacity(0.18) : .clear
    }

    private func secondaryShadowColor(theme: HolmResolvedTheme) -> Color {
        guard theme.usesClayShadow else { return .clear }
        return theme.isDark ? Color.white.opacity(0.05) : Color.white.opacity(0.75)
    }
}

private struct HolmThemedCardBackgroundView: View {
    let theme: HolmResolvedTheme
    let shape: RoundedRectangle
    let effectiveFrosted: Bool
    let effectiveRecessed: Bool

    var body: some View {
        if effectiveFrosted {
            shape.fill(.ultraThinMaterial)
                .overlay(shape.fill(theme.cardColor))
        } else if effectiveRecessed {
            shape.fill(theme.subtleColor)
        } else {
            shape.fill(theme.cardColor)
        }
    }
}

private struct HolmThemedCardOverlayView: View {
    let theme: HolmResolvedTheme
    let shape: RoundedRectangle
    let effectiveRecessed: Bool

    var body: some View {
        ZStack {
            if effectiveRecessed && theme.spec.style != .filmStudio {
                shape.strokeBorder(
                    LinearGradient(
                        colors: [Color.black.opacity(theme.isDark ? 0.35 : 0.14), Color.white.opacity(theme.isDark ? 0.06 : 0.45)],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    ),
                    lineWidth: max(1, theme.borderWidth)
                )
            } else {
                shape.strokeBorder(theme.borderColor, lineWidth: theme.borderWidth)
            }

            // Editorial paper: top crimson lead rule (distinguishable even in grayscale).
            if theme.usesEditorialCrimsonRule {
                VStack(spacing: 0) {
                    Rectangle()
                        .fill(theme.craftRuleColor)
                        .frame(height: 2.5)
                    Spacer(minLength: 0)
                }
                .clipShape(shape)
            }

            // Luxury art-book: top fine gold hairline (#9E7B3B light / #D4AF6A dark).
            if theme.usesLuxuryGoldRule {
                VStack(spacing: 0) {
                    Rectangle()
                        .fill(theme.craftRuleColor)
                        .frame(height: 1.5)
                    Spacer(minLength: 0)
                }
                .clipShape(shape)
            }

            // Kyoto woodblock & botanical copperplate: double fine frame.
            if theme.usesDoubleIndigoFrame || theme.usesCopperplateFrame {
                RoundedRectangle(cornerRadius: max(1, theme.radiusMD - 3))
                    .strokeBorder(
                        theme.craftRuleColor.opacity(theme.isDark ? 0.34 : 0.28),
                        lineWidth: 0.75
                    )
                    .padding(3)
            }

            // Warm oat paper: subtle L-shaped crop marks at four corners.
            if theme.usesOatCropMarks {
                Canvas { context, size in
                    let inset: CGFloat = 5
                    let leg: CGFloat = 6
                    var path = Path()
                    // Top-left
                    path.move(to: CGPoint(x: inset, y: inset + leg))
                    path.addLine(to: CGPoint(x: inset, y: inset))
                    path.addLine(to: CGPoint(x: inset + leg, y: inset))
                    // Top-right
                    path.move(to: CGPoint(x: size.width - inset - leg, y: inset))
                    path.addLine(to: CGPoint(x: size.width - inset, y: inset))
                    path.addLine(to: CGPoint(x: size.width - inset, y: inset + leg))
                    // Bottom-left
                    path.move(to: CGPoint(x: inset, y: size.height - inset - leg))
                    path.addLine(to: CGPoint(x: inset, y: size.height - inset))
                    path.addLine(to: CGPoint(x: inset + leg, y: size.height - inset))
                    // Bottom-right
                    path.move(to: CGPoint(x: size.width - inset - leg, y: size.height - inset))
                    path.addLine(to: CGPoint(x: size.width - inset, y: size.height - inset))
                    path.addLine(to: CGPoint(x: size.width - inset, y: size.height - inset - leg))
                    context.stroke(path, with: .color(theme.accentColor.opacity(theme.isDark ? 0.35 : 0.32)), lineWidth: 1.0)
                }
                .allowsHitTesting(false)
            }

            // Risograph overprint registration mark (vermilion x cobalt) on swissBrutal.
            if theme.usesRisographOverprint {
                VStack(spacing: 0) {
                    HStack(spacing: 0) {
                        Spacer(minLength: 0)
                        HStack(spacing: -3) {
                            Circle()
                                .fill(theme.accentColor.opacity(0.85))
                                .frame(width: 6, height: 6)
                            Circle()
                                .fill(theme.craftRuleColor.opacity(0.85))
                                .frame(width: 6, height: 6)
                        }
                        .padding(.top, 6)
                        .padding(.trailing, 8)
                    }
                    Spacer(minLength: 0)
                }
                .allowsHitTesting(false)
            }
        }
        .allowsHitTesting(false)
    }
}

private struct HolmThemedCardHardShadowView: View {
    let theme: HolmResolvedTheme
    let shape: RoundedRectangle
    let offset: CGFloat

    var body: some View {
        if offset > 0 {
            shape
                .fill(theme.borderColor)
                .offset(x: offset, y: offset)
        }
    }
}

/// Morphologically themed horizontal divider (`hairline | dashed | double_rule | dotted | spacer`).
public struct HolmThemedDivider: View {
    public let theme: HolmResolvedTheme

    public init(theme: HolmResolvedTheme) {
        self.theme = theme
    }

    public var body: some View {
        let style = theme.morphology.dividerStyle
        switch style {
        case .spacer:
            Color.clear.frame(height: 10)
        case .hairline, .auto:
            Rectangle()
                .fill(theme.borderColor.opacity(0.85))
                .frame(height: 1)
        case .doubleRule:
            VStack(spacing: 2) {
                Rectangle().fill(theme.borderColor).frame(height: 1.2)
                Rectangle().fill(theme.borderColor.opacity(0.7)).frame(height: 0.8)
            }
        case .dashed:
            Canvas { context, size in
                var path = Path()
                path.move(to: CGPoint(x: 0, y: size.height / 2))
                path.addLine(to: CGPoint(x: size.width, y: size.height / 2))
                context.stroke(path, with: .color(theme.borderColor), style: StrokeStyle(lineWidth: 1, dash: [5, 4]))
            }
            .frame(height: 2)
        case .dotted:
            Canvas { context, size in
                var path = Path()
                path.move(to: CGPoint(x: 0, y: size.height / 2))
                path.addLine(to: CGPoint(x: size.width, y: size.height / 2))
                context.stroke(path, with: .color(theme.borderColor), style: StrokeStyle(lineWidth: 1.5, lineCap: .round, dash: [0.5, 5]))
            }
            .frame(height: 2)
        }
    }
}

/// Pure SwiftUI canvas background rendering theme surface color, ambient gradient, paper dots, or telemetry grid.
public struct HolmThemeCanvasBackground: View {
    public let theme: HolmResolvedTheme

    public init(theme: HolmResolvedTheme) {
        self.theme = theme
    }

    public var body: some View {
        ZStack {
            theme.surfaceColor

            if theme.usesAmbientGradient {
                LinearGradient(
                    colors: theme.spec.style == .warmClay
                        ? (theme.isDark
                            ? [HolmRGB(hex: "#1B1411").color, HolmRGB(hex: "#241B17").color]
                            : [HolmRGB(hex: "#FAF3EA").color, HolmRGB(hex: "#F2E6D7").color])
                        : (theme.isDark
                            ? [HolmRGB(hex: "#101318").color, HolmRGB(hex: "#171B24").color]
                            : [HolmRGB(hex: "#F7F7F5").color, HolmRGB(hex: "#F2F3F0").color]),
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                )
            }

            if let customPattern = theme.customSurfacePattern {
                customPatternLayer(customPattern)
            } else if theme.usesGridPaper {
                Canvas { context, size in
                    let step: CGFloat = 20
                    var path = Path()
                    var x: CGFloat = 0
                    while x <= size.width {
                        path.move(to: CGPoint(x: x, y: 0))
                        path.addLine(to: CGPoint(x: x, y: size.height))
                        x += step
                    }
                    var y: CGFloat = 0
                    while y <= size.height {
                        path.move(to: CGPoint(x: 0, y: y))
                        path.addLine(to: CGPoint(x: size.width, y: y))
                        y += step
                    }
                    context.stroke(path, with: .color(theme.gridLineColor.opacity(0.55)), lineWidth: 0.7)
                }
            } else if theme.usesPixelDots {
                Canvas { context, size in
                    let step: CGFloat = 8
                    let dotColor = theme.gridLineColor.opacity(0.55)
                    var y: CGFloat = 4
                    while y < size.height {
                        var x: CGFloat = 4
                        while x < size.width {
                            context.fill(Path(CGRect(x: x - 0.8, y: y - 0.8, width: 1.6, height: 1.6)), with: .color(dotColor))
                            x += step
                        }
                        y += step
                    }
                }
            } else if theme.usesFilmSprockets {
                Canvas { context, size in
                    let step: CGFloat = 22
                    var path = Path()
                    var y: CGFloat = 0
                    while y <= size.height {
                        path.move(to: CGPoint(x: 0, y: y))
                        path.addLine(to: CGPoint(x: size.width, y: y))
                        y += step
                    }
                    context.stroke(path, with: .color(theme.accentColor.opacity(theme.isDark ? 0.08 : 0.06)), lineWidth: 0.8)
                }
            } else if theme.usesPaperDots {
                Canvas { context, size in
                    let step: CGFloat = 16
                    let dotColor = theme.textSecondaryColor.opacity(theme.isDark ? 0.14 : 0.16)
                    var y: CGFloat = 8
                    while y < size.height {
                        var x: CGFloat = 8
                        while x < size.width {
                            let rect = CGRect(x: x - 0.8, y: y - 0.8, width: 1.6, height: 1.6)
                            context.fill(Path(ellipseIn: rect), with: .color(dotColor))
                            x += step
                        }
                        y += step
                    }
                }
            } else if theme.usesTelemetryGrid || theme.usesBlueprintGrid {
                Canvas { context, size in
                    let step: CGFloat = 24
                    var path = Path()
                    var x: CGFloat = 0
                    while x <= size.width {
                        path.move(to: CGPoint(x: x, y: 0))
                        path.addLine(to: CGPoint(x: x, y: size.height))
                        x += step
                    }
                    var y: CGFloat = 0
                    while y <= size.height {
                        path.move(to: CGPoint(x: 0, y: y))
                        path.addLine(to: CGPoint(x: size.width, y: y))
                        y += step
                    }
                    context.stroke(path, with: .color(theme.gridLineColor.opacity(0.65)), lineWidth: 0.7)
                }
            }
        }
        .ignoresSafeArea()
    }

    @ViewBuilder
    private func customPatternLayer(_ pattern: String) -> some View {
        switch pattern {
        case "none":
            EmptyView()
        case "dots", "halftone_soft", "paper_grain", "terrazzo_subtle":
            Canvas { context, size in
                let step: CGFloat = pattern == "paper_grain" ? 12 : (pattern == "terrazzo_subtle" ? 26 : 16)
                let radius: CGFloat = pattern == "halftone_soft" ? 1.2 : 0.85
                let dotColor = theme.textSecondaryColor.opacity(theme.isDark ? 0.14 : 0.16)
                var y: CGFloat = step * 0.5
                while y < size.height {
                    var x: CGFloat = step * 0.5
                    while x < size.width {
                        let rect = CGRect(x: x - radius, y: y - radius, width: radius * 2, height: radius * 2)
                        context.fill(Path(ellipseIn: rect), with: .color(dotColor))
                        x += step
                    }
                    y += step
                }
            }
        case "grid", "linen_weave":
            Canvas { context, size in
                let step: CGFloat = pattern == "linen_weave" ? 14 : 22
                var path = Path()
                var x: CGFloat = 0
                while x <= size.width {
                    path.move(to: CGPoint(x: x, y: 0))
                    path.addLine(to: CGPoint(x: x, y: size.height))
                    x += step
                }
                var y: CGFloat = 0
                while y <= size.height {
                    path.move(to: CGPoint(x: 0, y: y))
                    path.addLine(to: CGPoint(x: size.width, y: y))
                    y += step
                }
                context.stroke(path, with: .color(theme.borderColor.opacity(0.42)), lineWidth: 0.65)
            }
        case "diagonal":
            Canvas { context, size in
                let step: CGFloat = 18
                var path = Path()
                var startX: CGFloat = -size.height
                while startX < size.width {
                    path.move(to: CGPoint(x: startX, y: 0))
                    path.addLine(to: CGPoint(x: startX + size.height, y: size.height))
                    startX += step
                }
                context.stroke(path, with: .color(theme.borderColor.opacity(0.32)), lineWidth: 0.7)
            }
        default:
            EmptyView()
        }
    }
}

/// Decorative declarative ambient header banner matching `.holm-ambient-banner` in `crates/holm-html`.
public struct HolmAmbientBannerView: View {
    public let theme: HolmResolvedTheme

    public init(theme: HolmResolvedTheme) {
        self.theme = theme
    }

    public var body: some View {
        if theme.spec.banner != .none {
            let shape = RoundedRectangle(cornerRadius: theme.radiusLG)
            ZStack {
                theme.subtleColor
                switch theme.spec.banner {
                case .none:
                    EmptyView()
                case .horizon:
                    LinearGradient(
                        colors: [theme.accentColor.opacity(0.18), .clear, theme.subtleColor],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    )
                case .grid:
                    Canvas { context, size in
                        var path = Path()
                        let step: CGFloat = 18
                        var x: CGFloat = 0
                        while x <= size.width {
                            path.move(to: CGPoint(x: x, y: 0))
                            path.addLine(to: CGPoint(x: x, y: size.height))
                            x += step
                        }
                        var y: CGFloat = 0
                        while y <= size.height {
                            path.move(to: CGPoint(x: 0, y: y))
                            path.addLine(to: CGPoint(x: size.width, y: y))
                            y += step
                        }
                        context.stroke(path, with: .color(theme.gridLineColor), lineWidth: 0.8)
                    }
                case .dots:
                    Canvas { context, size in
                        let step: CGFloat = 12
                        let color = theme.accentColor.opacity(0.32)
                        var y: CGFloat = 6
                        while y < size.height {
                            var x: CGFloat = 6
                            while x < size.width {
                                context.fill(Path(ellipseIn: CGRect(x: x - 1, y: y - 1, width: 2, height: 2)), with: .color(color))
                                x += step
                            }
                            y += step
                        }
                    }
                case .wash:
                    RadialGradient(
                        colors: [theme.accentColor.opacity(0.24), .clear],
                        center: .topLeading,
                        startRadius: 8,
                        endRadius: 220
                    )
                    RadialGradient(
                        colors: [theme.accentColor.opacity(0.18), .clear],
                        center: .bottomTrailing,
                        startRadius: 8,
                        endRadius: 200
                    )
                }
            }
            .frame(height: 56)
            .clipShape(shape)
            .overlay(shape.strokeBorder(theme.borderColor, lineWidth: theme.borderWidth))
            .accessibilityHidden(true)
        }
    }
}
