import SwiftUI

// MARK: - Curated Zero-Bitmap Vector Stickers (24 symbols matching `holm_ir::STICKER_WHITELIST`)

/// Built-in curated vector sticker & procedural Retina texture library for IR v1.0.
/// Pure SwiftUI `Path` / `Canvas` geometry — zero bitmaps, zero external URLs, `< 90 KB`.
public enum VectorAssetsV10 {
    /// Exact 1:1 mirror of `holm_ir::STICKER_WHITELIST` (24 symbols).
    public static let stickerWhitelist: [String] = [
        "sticker_washi_mint",
        "sticker_washi_kraft",
        "sticker_seal_wax",
        "sticker_star_spark",
        "sticker_coffee_bean",
        "sticker_leaf_pressed",
        "sticker_paperclip",
        "sticker_pushpin_red",
        "sticker_tape_grid",
        "sticker_stamp_ok",
        "sticker_moon_crescent",
        "sticker_sun_sketch",
        "sticker_heart_doodle",
        "sticker_bolt_ink",
        "sticker_book_mini",
        "sticker_note_corner",
        "sticker_arrow_curl",
        "sticker_award_ribbon",
        "sticker_drop_dew",
        "sticker_flower_daisy",
        "sticker_mountain_peak",
        "sticker_wave_line",
        "sticker_clock_mini",
        "sticker_cat_paw",
    ]

    private static let allowedStickerSet: Set<String> = Set(stickerWhitelist)

    /// Returns `true` when `rawId` is present in the curated vector sticker allowlist.
    public static func isAllowedSticker(_ rawId: String) -> Bool {
        allowedStickerSet.contains(rawId)
    }

    /// Safe descriptor lookup; unknown IDs return `nil` (never arbitrary path or image loading).
    public static func stickerDescriptor(for rawId: String) -> HolmStickerDescriptor? {
        guard let sticker = HolmStickerID(rawValue: rawId) else { return nil }
        return sticker.descriptor
    }
}

public enum HolmStickerID: String, CaseIterable, Identifiable, Sendable {
    case washiMint = "sticker_washi_mint"
    case washiKraft = "sticker_washi_kraft"
    case sealWax = "sticker_seal_wax"
    case starSpark = "sticker_star_spark"
    case coffeeBean = "sticker_coffee_bean"
    case leafPressed = "sticker_leaf_pressed"
    case paperclip = "sticker_paperclip"
    case pushpinRed = "sticker_pushpin_red"
    case tapeGrid = "sticker_tape_grid"
    case stampOk = "sticker_stamp_ok"
    case moonCrescent = "sticker_moon_crescent"
    case sunSketch = "sticker_sun_sketch"
    case heartDoodle = "sticker_heart_doodle"
    case boltInk = "sticker_bolt_ink"
    case bookMini = "sticker_book_mini"
    case noteCorner = "sticker_note_corner"
    case arrowCurl = "sticker_arrow_curl"
    case awardRibbon = "sticker_award_ribbon"
    case dropDew = "sticker_drop_dew"
    case flowerDaisy = "sticker_flower_daisy"
    case mountainPeak = "sticker_mountain_peak"
    case waveLine = "sticker_wave_line"
    case clockMini = "sticker_clock_mini"
    case catPaw = "sticker_cat_paw"

    public var id: String { rawValue }

    public var descriptor: HolmStickerDescriptor {
        switch self {
        case .washiMint: return .init(id: rawValue, fillHex: "#A7E3C6", strokeHex: "#4E9A7A", label: "薄荷胶带")
        case .washiKraft: return .init(id: rawValue, fillHex: "#DEC196", strokeHex: "#9A7542", label: "牛皮纸胶带")
        case .sealWax: return .init(id: rawValue, fillHex: "#B83B3B", strokeHex: "#7A1F1F", label: "火漆印章")
        case .starSpark: return .init(id: rawValue, fillHex: "#F4C95D", strokeHex: "#B0841C", label: "闪耀星芒")
        case .coffeeBean: return .init(id: rawValue, fillHex: "#6F4E37", strokeHex: "#3E2718", label: "咖啡豆")
        case .leafPressed: return .init(id: rawValue, fillHex: "#5C8F5A", strokeHex: "#335833", label: "标本叶片")
        case .paperclip: return .init(id: rawValue, fillHex: "#94A3B8", strokeHex: "#475569", label: "回形针")
        case .pushpinRed: return .init(id: rawValue, fillHex: "#DC4C4C", strokeHex: "#8B1D1D", label: "红图钉")
        case .tapeGrid: return .init(id: rawValue, fillHex: "#E2E8F0", strokeHex: "#64748B", label: "方格胶带")
        case .stampOk: return .init(id: rawValue, fillHex: "#2F855A", strokeHex: "#1C5A3B", label: "已完成章")
        case .moonCrescent: return .init(id: rawValue, fillHex: "#F3D37A", strokeHex: "#8A6D1F", label: "新月")
        case .sunSketch: return .init(id: rawValue, fillHex: "#F6AD55", strokeHex: "#B76514", label: "手绘太阳")
        case .heartDoodle: return .init(id: rawValue, fillHex: "#E57373", strokeHex: "#9C2F2F", label: "涂鸦爱心")
        case .boltInk: return .init(id: rawValue, fillHex: "#3B82F6", strokeHex: "#1D4ED8", label: "墨线闪电")
        case .bookMini: return .init(id: rawValue, fillHex: "#7C6A58", strokeHex: "#4A3F35", label: "迷你书")
        case .noteCorner: return .init(id: rawValue, fillHex: "#FDE68A", strokeHex: "#B45309", label: "折角便签")
        case .arrowCurl: return .init(id: rawValue, fillHex: "#64748B", strokeHex: "#334155", label: "手绘箭头")
        case .awardRibbon: return .init(id: rawValue, fillHex: "#D97706", strokeHex: "#92400E", label: "荣誉丝带")
        case .dropDew: return .init(id: rawValue, fillHex: "#38BDF8", strokeHex: "#0369A1", label: "露珠")
        case .flowerDaisy: return .init(id: rawValue, fillHex: "#F9A8D4", strokeHex: "#BE185D", label: "雏菊")
        case .mountainPeak: return .init(id: rawValue, fillHex: "#64748B", strokeHex: "#334155", label: "山峰")
        case .waveLine: return .init(id: rawValue, fillHex: "#0EA5E9", strokeHex: "#0369A1", label: "海浪线")
        case .clockMini: return .init(id: rawValue, fillHex: "#A8A29E", strokeHex: "#44403C", label: "小时钟")
        case .catPaw: return .init(id: rawValue, fillHex: "#F4A261", strokeHex: "#9C5221", label: "猫爪")
        }
    }
}

public struct HolmStickerDescriptor: Sendable, Equatable {
    public let id: String
    public let fillHex: String
    public let strokeHex: String
    public let label: String
}

/// Pure SwiftUI vector sticker view drawn strictly from safe allowlisted IDs.
public struct HolmStickerView: View {
    public let stickerId: String
    public let size: CGFloat

    public init(stickerId: String, size: CGFloat = 24) {
        self.stickerId = stickerId
        self.size = size
    }

    public var body: some View {
        if let sticker = HolmStickerID(rawValue: stickerId) {
            let desc = sticker.descriptor
            let fill = HolmRGB(hex: desc.fillHex).color
            let stroke = HolmRGB(hex: desc.strokeHex).color
            Canvas { ctx, sz in
                Self.draw(sticker, in: &ctx, size: sz, fill: fill, stroke: stroke)
            }
            .frame(width: size, height: size)
            .accessibilityLabel(desc.label)
        }
    }

    private static func draw(
        _ sticker: HolmStickerID,
        in ctx: inout GraphicsContext,
        size: CGSize,
        fill: Color,
        stroke: Color
    ) {
        let w = size.width
        let h = size.height
        let line = max(1.0, min(w, h) * 0.08)
        let strokeStyle = StrokeStyle(lineWidth: line, lineCap: .round, lineJoin: .round)

        switch sticker {
        case .washiMint, .washiKraft, .tapeGrid:
            let rect = CGRect(x: w * 0.08, y: h * 0.28, width: w * 0.84, height: h * 0.44)
            let p = Path(roundedRect: rect, cornerRadius: 2)
            ctx.fill(p, with: .color(fill.opacity(0.78)))
            ctx.stroke(p, with: .color(stroke.opacity(0.6)), style: strokeStyle)
            if sticker == .tapeGrid {
                var grid = Path()
                for i in 1...3 {
                    let gx = rect.minX + rect.width * CGFloat(i) / 4
                    grid.move(to: CGPoint(x: gx, y: rect.minY))
                    grid.addLine(to: CGPoint(x: gx, y: rect.maxY))
                }
                grid.move(to: CGPoint(x: rect.minX, y: rect.midY))
                grid.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
                ctx.stroke(grid, with: .color(stroke.opacity(0.45)), lineWidth: max(0.6, line * 0.5))
            }
        case .sealWax, .stampOk:
            let outer = Path(ellipseIn: CGRect(x: w * 0.12, y: h * 0.12, width: w * 0.76, height: h * 0.76))
            let inner = Path(ellipseIn: CGRect(x: w * 0.24, y: h * 0.24, width: w * 0.52, height: h * 0.52))
            ctx.fill(outer, with: .color(fill.opacity(sticker == .sealWax ? 0.95 : 0.22)))
            ctx.stroke(outer, with: .color(stroke), style: strokeStyle)
            ctx.stroke(inner, with: .color(sticker == .sealWax ? Color.white.opacity(0.5) : stroke), lineWidth: max(0.8, line * 0.6))
            if sticker == .stampOk {
                var check = Path()
                check.move(to: CGPoint(x: w * 0.34, y: h * 0.52))
                check.addLine(to: CGPoint(x: w * 0.45, y: h * 0.63))
                check.addLine(to: CGPoint(x: w * 0.67, y: h * 0.38))
                ctx.stroke(check, with: .color(stroke), style: strokeStyle)
            }
        case .starSpark:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.5, y: h * 0.1))
            p.addQuadCurve(to: CGPoint(x: w * 0.9, y: h * 0.5), control: CGPoint(x: w * 0.55, y: h * 0.45))
            p.addQuadCurve(to: CGPoint(x: w * 0.5, y: h * 0.9), control: CGPoint(x: w * 0.55, y: h * 0.55))
            p.addQuadCurve(to: CGPoint(x: w * 0.1, y: h * 0.5), control: CGPoint(x: w * 0.45, y: h * 0.55))
            p.addQuadCurve(to: CGPoint(x: w * 0.5, y: h * 0.1), control: CGPoint(x: w * 0.45, y: h * 0.45))
            ctx.fill(p, with: .color(fill))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .coffeeBean:
            let bean = Path(ellipseIn: CGRect(x: w * 0.2, y: h * 0.14, width: w * 0.6, height: h * 0.72))
            ctx.fill(bean, with: .color(fill))
            ctx.stroke(bean, with: .color(stroke), style: strokeStyle)
            var crease = Path()
            crease.move(to: CGPoint(x: w * 0.5, y: h * 0.16))
            crease.addCurve(to: CGPoint(x: w * 0.5, y: h * 0.84), control1: CGPoint(x: w * 0.36, y: h * 0.4), control2: CGPoint(x: w * 0.64, y: h * 0.6))
            ctx.stroke(crease, with: .color(Color.white.opacity(0.45)), style: strokeStyle)
        case .leafPressed:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.2, y: h * 0.82))
            p.addQuadCurve(to: CGPoint(x: w * 0.8, y: h * 0.18), control: CGPoint(x: w * 0.2, y: h * 0.2))
            p.addQuadCurve(to: CGPoint(x: w * 0.2, y: h * 0.82), control: CGPoint(x: w * 0.8, y: h * 0.8))
            ctx.fill(p, with: .color(fill.opacity(0.88)))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
            var vein = Path()
            vein.move(to: CGPoint(x: w * 0.22, y: h * 0.8))
            vein.addLine(to: CGPoint(x: w * 0.72, y: h * 0.28))
            ctx.stroke(vein, with: .color(stroke), lineWidth: max(0.8, line * 0.6))
        case .paperclip:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.34, y: h * 0.32))
            p.addLine(to: CGPoint(x: w * 0.34, y: h * 0.7))
            p.addArc(center: CGPoint(x: w * 0.5, y: h * 0.7), radius: w * 0.16, startAngle: .degrees(180), endAngle: .degrees(0), clockwise: true)
            p.addLine(to: CGPoint(x: w * 0.66, y: h * 0.26))
            p.addArc(center: CGPoint(x: w * 0.54, y: h * 0.26), radius: w * 0.12, startAngle: .degrees(0), endAngle: .degrees(180), clockwise: true)
            p.addLine(to: CGPoint(x: w * 0.42, y: h * 0.64))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .pushpinRed:
            let head = Path(ellipseIn: CGRect(x: w * 0.28, y: h * 0.14, width: w * 0.44, height: h * 0.44))
            var pin = Path()
            pin.move(to: CGPoint(x: w * 0.5, y: h * 0.56))
            pin.addLine(to: CGPoint(x: w * 0.5, y: h * 0.88))
            ctx.stroke(pin, with: .color(Color.gray), style: strokeStyle)
            ctx.fill(head, with: .color(fill))
            ctx.stroke(head, with: .color(stroke), style: strokeStyle)
        case .moonCrescent:
            var p = Path()
            p.addArc(center: CGPoint(x: w * 0.5, y: h * 0.5), radius: w * 0.34, startAngle: .degrees(-40), endAngle: .degrees(210), clockwise: false)
            p.addQuadCurve(to: CGPoint(x: w * 0.76, y: h * 0.28), control: CGPoint(x: w * 0.44, y: h * 0.42))
            ctx.fill(p, with: .color(fill))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .sunSketch:
            let core = Path(ellipseIn: CGRect(x: w * 0.3, y: h * 0.3, width: w * 0.4, height: h * 0.4))
            ctx.fill(core, with: .color(fill))
            ctx.stroke(core, with: .color(stroke), style: strokeStyle)
            var rays = Path()
            for i in 0..<8 {
                let ang = CGFloat(i) * .pi / 4
                rays.move(to: CGPoint(x: w * 0.5 + cos(ang) * w * 0.26, y: h * 0.5 + sin(ang) * h * 0.26))
                rays.addLine(to: CGPoint(x: w * 0.5 + cos(ang) * w * 0.42, y: h * 0.5 + sin(ang) * h * 0.42))
            }
            ctx.stroke(rays, with: .color(stroke), style: strokeStyle)
        case .heartDoodle:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.5, y: h * 0.82))
            p.addCurve(to: CGPoint(x: w * 0.14, y: h * 0.36), control1: CGPoint(x: w * 0.22, y: h * 0.62), control2: CGPoint(x: w * 0.12, y: h * 0.5))
            p.addQuadCurve(to: CGPoint(x: w * 0.5, y: h * 0.32), control: CGPoint(x: w * 0.28, y: h * 0.12))
            p.addQuadCurve(to: CGPoint(x: w * 0.86, y: h * 0.36), control: CGPoint(x: w * 0.72, y: h * 0.12))
            p.addCurve(to: CGPoint(x: w * 0.5, y: h * 0.82), control1: CGPoint(x: w * 0.88, y: h * 0.5), control2: CGPoint(x: w * 0.78, y: h * 0.62))
            ctx.fill(p, with: .color(fill))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .boltInk:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.58, y: h * 0.1))
            p.addLine(to: CGPoint(x: w * 0.24, y: h * 0.54))
            p.addLine(to: CGPoint(x: w * 0.49, y: h * 0.54))
            p.addLine(to: CGPoint(x: w * 0.4, y: h * 0.9))
            p.addLine(to: CGPoint(x: w * 0.76, y: h * 0.44))
            p.addLine(to: CGPoint(x: w * 0.52, y: h * 0.44))
            p.closeSubpath()
            ctx.fill(p, with: .color(fill))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .bookMini:
            let cover = Path(roundedRect: CGRect(x: w * 0.18, y: h * 0.16, width: w * 0.64, height: h * 0.68), cornerRadius: 3)
            ctx.fill(cover, with: .color(fill))
            ctx.stroke(cover, with: .color(stroke), style: strokeStyle)
            var spine = Path()
            spine.move(to: CGPoint(x: w * 0.32, y: h * 0.16))
            spine.addLine(to: CGPoint(x: w * 0.32, y: h * 0.84))
            ctx.stroke(spine, with: .color(Color.white.opacity(0.6)), lineWidth: line)
        case .noteCorner:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.18, y: h * 0.14))
            p.addLine(to: CGPoint(x: w * 0.82, y: h * 0.14))
            p.addLine(to: CGPoint(x: w * 0.82, y: h * 0.64))
            p.addLine(to: CGPoint(x: w * 0.62, y: h * 0.84))
            p.addLine(to: CGPoint(x: w * 0.18, y: h * 0.84))
            p.closeSubpath()
            ctx.fill(p, with: .color(fill))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .arrowCurl:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.16, y: h * 0.72))
            p.addQuadCurve(to: CGPoint(x: w * 0.78, y: h * 0.32), control: CGPoint(x: w * 0.32, y: h * 0.18))
            p.move(to: CGPoint(x: w * 0.62, y: h * 0.24))
            p.addLine(to: CGPoint(x: w * 0.8, y: h * 0.32))
            p.addLine(to: CGPoint(x: w * 0.72, y: h * 0.5))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .awardRibbon:
            var tails = Path()
            tails.move(to: CGPoint(x: w * 0.38, y: h * 0.54))
            tails.addLine(to: CGPoint(x: w * 0.28, y: h * 0.88))
            tails.addLine(to: CGPoint(x: w * 0.44, y: h * 0.78))
            tails.move(to: CGPoint(x: w * 0.62, y: h * 0.54))
            tails.addLine(to: CGPoint(x: w * 0.72, y: h * 0.88))
            tails.addLine(to: CGPoint(x: w * 0.56, y: h * 0.78))
            ctx.stroke(tails, with: .color(stroke), style: strokeStyle)
            let medal = Path(ellipseIn: CGRect(x: w * 0.26, y: h * 0.14, width: w * 0.48, height: h * 0.48))
            ctx.fill(medal, with: .color(fill))
            ctx.stroke(medal, with: .color(stroke), style: strokeStyle)
        case .dropDew:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.5, y: h * 0.12))
            p.addCurve(to: CGPoint(x: w * 0.2, y: h * 0.62), control1: CGPoint(x: w * 0.32, y: h * 0.36), control2: CGPoint(x: w * 0.18, y: h * 0.48))
            p.addArc(center: CGPoint(x: w * 0.5, y: h * 0.6), radius: w * 0.3, startAngle: .degrees(180), endAngle: .degrees(0), clockwise: true)
            p.addCurve(to: CGPoint(x: w * 0.5, y: h * 0.12), control1: CGPoint(x: w * 0.82, y: h * 0.48), control2: CGPoint(x: w * 0.68, y: h * 0.36))
            ctx.fill(p, with: .color(fill))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .flowerDaisy:
            for i in 0..<6 {
                let ang = CGFloat(i) * .pi / 3
                let px = w * 0.5 + cos(ang) * w * 0.22
                let py = h * 0.5 + sin(ang) * h * 0.22
                let petal = Path(ellipseIn: CGRect(x: px - w * 0.14, y: py - h * 0.14, width: w * 0.28, height: h * 0.28))
                ctx.fill(petal, with: .color(fill))
            }
            let center = Path(ellipseIn: CGRect(x: w * 0.36, y: h * 0.36, width: w * 0.28, height: h * 0.28))
            ctx.fill(center, with: .color(HolmRGB(hex: "#F6C945").color))
            ctx.stroke(center, with: .color(stroke), lineWidth: max(0.7, line * 0.5))
        case .mountainPeak:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.1, y: h * 0.8))
            p.addLine(to: CGPoint(x: w * 0.42, y: h * 0.26))
            p.addLine(to: CGPoint(x: w * 0.62, y: h * 0.58))
            p.addLine(to: CGPoint(x: w * 0.74, y: h * 0.42))
            p.addLine(to: CGPoint(x: w * 0.9, y: h * 0.8))
            p.closeSubpath()
            ctx.fill(p, with: .color(fill.opacity(0.65)))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .waveLine:
            var p = Path()
            p.move(to: CGPoint(x: w * 0.1, y: h * 0.56))
            p.addQuadCurve(to: CGPoint(x: w * 0.5, y: h * 0.56), control: CGPoint(x: w * 0.3, y: h * 0.24))
            p.addQuadCurve(to: CGPoint(x: w * 0.9, y: h * 0.56), control: CGPoint(x: w * 0.7, y: h * 0.86))
            ctx.stroke(p, with: .color(stroke), style: strokeStyle)
        case .clockMini:
            let face = Path(ellipseIn: CGRect(x: w * 0.14, y: h * 0.14, width: w * 0.72, height: h * 0.72))
            ctx.fill(face, with: .color(fill.opacity(0.32)))
            ctx.stroke(face, with: .color(stroke), style: strokeStyle)
            var hands = Path()
            hands.move(to: CGPoint(x: w * 0.5, y: h * 0.5))
            hands.addLine(to: CGPoint(x: w * 0.5, y: h * 0.28))
            hands.move(to: CGPoint(x: w * 0.5, y: h * 0.5))
            hands.addLine(to: CGPoint(x: w * 0.68, y: h * 0.58))
            ctx.stroke(hands, with: .color(stroke), style: strokeStyle)
        case .catPaw:
            let pad = Path(ellipseIn: CGRect(x: w * 0.28, y: h * 0.46, width: w * 0.44, height: h * 0.34))
            ctx.fill(pad, with: .color(fill))
            ctx.stroke(pad, with: .color(stroke), style: strokeStyle)
            let toes: [(CGFloat, CGFloat)] = [(0.24, 0.34), (0.4, 0.2), (0.6, 0.2), (0.76, 0.34)]
            for (tx, ty) in toes {
                let toe = Path(ellipseIn: CGRect(x: w * (tx - 0.08), y: h * (ty - 0.09), width: w * 0.16, height: h * 0.18))
                ctx.fill(toe, with: .color(fill))
                ctx.stroke(toe, with: .color(stroke), lineWidth: max(0.7, line * 0.6))
            }
        }
    }
}

// MARK: - 8 Pure-Code Procedural Retina Textures (matching `NodePattern`)

/// Draws all 8 procedural Retina textures (`none`, `dots`, `grid`, `diagonal`, `paper_grain`,
/// `linen_weave`, `halftone_soft`, `terrazzo_subtle`) using pure SwiftUI `Canvas`.
public struct HolmPatternBackgroundView: View {
    public let pattern: NodePattern
    public let tint: Color
    public let isDark: Bool

    public init(pattern: NodePattern, tint: Color = .primary, isDark: Bool = false) {
        self.pattern = pattern
        self.tint = tint
        self.isDark = isDark
    }

    public var body: some View {
        if pattern != .none {
            Canvas { ctx, size in
                let alpha = isDark ? 0.12 : 0.085
                let ink = tint.opacity(alpha)
                switch pattern {
                case .none:
                    break
                case .dots:
                    let step: CGFloat = 14
                    var y: CGFloat = 7
                    while y < size.height {
                        var x: CGFloat = 7
                        while x < size.width {
                            ctx.fill(Path(ellipseIn: CGRect(x: x - 1, y: y - 1, width: 2, height: 2)), with: .color(ink))
                            x += step
                        }
                        y += step
                    }
                case .grid:
                    let step: CGFloat = 18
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
                    ctx.stroke(path, with: .color(ink), lineWidth: 0.7)
                case .diagonal:
                    let step: CGFloat = 12
                    var path = Path()
                    var x: CGFloat = -size.height
                    while x <= size.width + size.height {
                        path.move(to: CGPoint(x: x, y: 0))
                        path.addLine(to: CGPoint(x: x + size.height, y: size.height))
                        x += step
                    }
                    ctx.stroke(path, with: .color(ink), lineWidth: 0.8)
                case .paperGrain:
                    var seed: UInt64 = 0x517cc1b727220a95
                    let count = min(280, Int((size.width * size.height) / 180))
                    for _ in 0..<max(40, count) {
                        seed = seed &* 6364136223846793005 &+ 1442695040888963407
                        let x = CGFloat(seed & 0xffff) / 65535.0 * size.width
                        let y = CGFloat((seed >> 16) & 0xffff) / 65535.0 * size.height
                        let r: CGFloat = ((seed >> 32) & 1) == 0 ? 0.7 : 1.0
                        ctx.fill(Path(ellipseIn: CGRect(x: x, y: y, width: r, height: r)), with: .color(tint.opacity(alpha * 0.8)))
                    }
                case .linenWeave:
                    let step: CGFloat = 10
                    var hPath = Path()
                    var vPath = Path()
                    var y: CGFloat = 0
                    while y <= size.height {
                        hPath.move(to: CGPoint(x: 0, y: y))
                        hPath.addLine(to: CGPoint(x: size.width, y: y))
                        y += step
                    }
                    var x: CGFloat = 0
                    while x <= size.width {
                        vPath.move(to: CGPoint(x: x, y: 0))
                        vPath.addLine(to: CGPoint(x: x, y: size.height))
                        x += step
                    }
                    ctx.stroke(hPath, with: .color(tint.opacity(alpha * 0.65)), lineWidth: 0.6)
                    ctx.stroke(vPath, with: .color(tint.opacity(alpha * 0.45)), lineWidth: 0.6)
                case .halftoneSoft:
                    let step: CGFloat = 12
                    var row = 0
                    var y: CGFloat = 6
                    while y < size.height {
                        let offset: CGFloat = row.isMultiple(of: 2) ? 0 : step * 0.5
                        var x: CGFloat = 6 + offset
                        while x < size.width {
                            let ratio = min(1.0, max(0.25, Double(y / max(size.height, 1))))
                            let r = CGFloat(1.0 + ratio * 1.4)
                            ctx.fill(Path(ellipseIn: CGRect(x: x - r, y: y - r, width: r * 2, height: r * 2)), with: .color(tint.opacity(alpha * (0.45 + 0.55 * ratio))))
                            x += step
                        }
                        y += step
                        row += 1
                    }
                case .terrazzoSubtle:
                    let chipColors: [Color] = [
                        tint.opacity(alpha * 1.1),
                        Color.orange.opacity(isDark ? 0.14 : 0.10),
                        Color.teal.opacity(isDark ? 0.14 : 0.10),
                    ]
                    var seed: UInt64 = 0x9e3779b97f4a7c15
                    let count = min(48, max(12, Int((size.width * size.height) / 1400)))
                    for i in 0..<count {
                        seed = seed &* 2862933555777941757 &+ 3037000493
                        let cx = CGFloat(seed & 0xffff) / 65535.0 * size.width
                        let cy = CGFloat((seed >> 16) & 0xffff) / 65535.0 * size.height
                        let rw = CGFloat(4 + ((seed >> 32) & 0x7))
                        let rh = CGFloat(3 + ((seed >> 36) & 0x5))
                        var p = Path()
                        p.move(to: CGPoint(x: cx - rw * 0.5, y: cy))
                        p.addLine(to: CGPoint(x: cx + rw * 0.2, y: cy - rh * 0.6))
                        p.addLine(to: CGPoint(x: cx + rw * 0.6, y: cy + rh * 0.5))
                        p.closeSubpath()
                        ctx.fill(p, with: .color(chipColors[i % chipColors.count]))
                    }
                }
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}
