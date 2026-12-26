import SwiftUI

// MARK: - Models (mirrors crates/holm-runtime/src/primitives_v10.rs)

/// Time-of-day sky palette phase for `LivingDioramaView`.
public enum DioramaDayPhase: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case dawn
    case day
    case dusk
    case night

    /// Maps local hour (`0...23`) to the matching phase (identical to Rust `resolve_day_phase`).
    public static func from(hour: Int) -> DioramaDayPhase {
        let normalized = ((hour % 24) + 24) % 24
        switch normalized {
        case 5...7: return .dawn
        case 8...16: return .day
        case 17...19: return .dusk
        default: return .night
        }
    }

    public init(rawPhase: String) {
        switch rawPhase.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "dawn": self = .dawn
        case "dusk": self = .dusk
        case "night": self = .night
        default: self = .day
        }
    }
}

/// Weather ambience rendered in `LivingDioramaView`.
public enum DioramaWeather: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case sunny
    case cloudy
    case rainy
    case breezy

    public init(rawWeather: String) {
        switch rawWeather.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "cloudy": self = .cloudy
        case "rainy": self = .rainy
        case "breezy": self = .breezy
        default: self = .sunny
        }
    }
}

/// Resolved environment snapshot for `LivingDioramaView`.
public struct LivingDioramaState: Sendable, Equatable, Hashable, Codable {
    public let dayPhase: DioramaDayPhase
    public let weather: DioramaWeather
    public let flourishLevel: Int
    public let beaconLit: Bool
    public let windowsLit: Bool

    public init(
        dayPhase: DioramaDayPhase = DioramaDayPhase.from(hour: Calendar.current.component(.hour, from: Date())),
        weather: DioramaWeather = .sunny,
        flourishLevel: Int = 2,
        beaconLit: Bool = false,
        windowsLit: Bool? = nil
    ) {
        self.dayPhase = dayPhase
        self.weather = weather
        self.flourishLevel = max(0, min(4, flourishLevel))
        self.beaconLit = beaconLit
        self.windowsLit = windowsLit ?? (dayPhase == .dusk || dayPhase == .night || beaconLit)
    }
}

// MARK: - Miniature Ecosystem Vector View

/// Pure-code modular vector miniature ecosystem canvas (`LivingDiorama`).
/// Supports `dawn`/`day`/`dusk`/`night` sky palettes, weather (`sunny`/`cloudy`/`rainy`/`breezy`),
/// warm cottage window lights, lighthouse beacon, and `0...4` vegetation flourish tiers.
/// Strictly honors `HolmReducedMotion` (halts drifting particles and stops animation frames).
public struct LivingDioramaView: View {
    public let state: LivingDioramaState
    public let title: String?
    public let caption: String?
    public let accentColor: Color
    /// Item 101: exact IR node id for the module-header AI entry.
    public let irNodeId: String?
    /// Item 101: render context carrying the AI handler / gates.
    public let renderContext: RenderContext?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        state: LivingDioramaState,
        title: String? = nil,
        caption: String? = nil,
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil
    ) {
        self.state = state
        self.title = title
        self.caption = caption
        self.accentColor = accentColor
        self.irNodeId = irNodeId
        self.renderContext = renderContext
    }

    public init(
        props: LivingSceneProps,
        state: LivingDioramaState,
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil
    ) {
        self.init(
            state: state,
            title: props.title,
            caption: props.caption,
            accentColor: accentColor,
            irNodeId: irNodeId,
            renderContext: renderContext
        )
    }

    public var body: some View {
        let hasTitle = title.map { !$0.isEmpty } ?? false
        let headerEntryActive = HolmAiModuleHeaderGate.showsInlineButton(renderContext)
            || HolmAiModuleHeaderGate.showsHoverCapsule(renderContext)
        VStack(alignment: .leading, spacing: 8) {
            if hasTitle || headerEntryActive {
                HStack {
                    if hasTitle, let title {
                        Text(title)
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                            .holmAiHeaderLeadingCluster()
                    }
                    Spacer()
                    HStack(alignment: .center, spacing: 8) {
                        if let irNodeId, let renderContext {
                            HolmAiModuleInlineButton(irNodeId: irNodeId, context: renderContext)
                        }
                        Text(phaseBadgeText)
                            .font(.caption2.weight(.medium))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(Capsule().fill(Color.secondary.opacity(0.14)))
                    }
                    .holmAiHeaderTrailingCluster()
                }
                .holmAiModifiableHeaderOnly(
                    irNodeId: irNodeId,
                    context: renderContext,
                    showsHoverCapsule: HolmAiModuleHeaderGate.showsHoverCapsule(renderContext)
                )
            }

            Color.clear
                .frame(maxWidth: .infinity)
                .aspectRatio(16.0 / 10.0, contentMode: .fit)
                .overlay {
                    TimelineView(.animation(minimumInterval: 1.0 / 30.0, paused: reduceMotion)) { timeline in
                        let t = reduceMotion ? 0.0 : timeline.date.timeIntervalSinceReferenceDate
                        Canvas { context, size in
                            drawDiorama(context: &context, size: size, time: t)
                        }
                    }
                }
                .clipped()
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(title ?? (HolmKitL10n.isEnglish() ? "Living island diorama" : "微缩生态小岛"))
                .accessibilityValue(Self.accessibilityValue(state: state, isEnglish: HolmKitL10n.isEnglish()))
                .accessibilityHint(
                    reduceMotion
                        ? (HolmKitL10n.isEnglish()
                            ? "Reflects time of day, weather, and growth level in still mode"
                            : "以静止画面反映当前昼夜、天气与岛屿生态状态")
                        : (HolmKitL10n.isEnglish()
                            ? "Reflects local time of day, weather ambience, and growth progress"
                            : "随当地昼夜、天气氛围与记录成长实时变化")
                )

            if let caption, !caption.isEmpty {
                Text(caption)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
        }
    }

    public static func accessibilityValue(state: LivingDioramaState, isEnglish: Bool) -> String {
        let phase: String = switch state.dayPhase {
        case .dawn: isEnglish ? "Dawn" : "晨曦"
        case .day: isEnglish ? "Day" : "白昼"
        case .dusk: isEnglish ? "Dusk" : "暮色"
        case .night: isEnglish ? "Night" : "静夜"
        }
        let weather: String = switch state.weather {
        case .sunny: isEnglish ? "Clear" : "晴朗"
        case .cloudy: isEnglish ? "Cloudy" : "多云"
        case .rainy: isEnglish ? "Rainy" : "细雨"
        case .breezy: isEnglish ? "Breezy" : "微风"
        }
        let beaconText = state.beaconLit
            ? (isEnglish ? ", lighthouse lit" : "，灯塔已点亮")
            : ""
        if isEnglish {
            return "\(phase), \(weather), vegetation level \(state.flourishLevel) of 4\(beaconText)"
        }
        return "\(phase)，\(weather)，生态繁茂度 \(state.flourishLevel)/4\(beaconText)"
    }

    private var phaseBadgeText: String {
        let isEn = HolmKitL10n.isEnglish()
        let phase: String = switch state.dayPhase {
        case .dawn: isEn ? "Dawn" : "晨曦"
        case .day: isEn ? "Day" : "白昼"
        case .dusk: isEn ? "Dusk" : "暮色"
        case .night: isEn ? "Night" : "静夜"
        }
        let weather: String = switch state.weather {
        case .sunny: isEn ? "Clear" : "晴朗"
        case .cloudy: isEn ? "Cloudy" : "多云"
        case .rainy: isEn ? "Rainy" : "细雨"
        case .breezy: isEn ? "Breezy" : "微风"
        }
        return "\(phase) · \(weather)"
    }

    // MARK: - Modular Vector Layers

    private func drawDiorama(context: inout GraphicsContext, size: CGSize, time: Double) {
        let horizonY = size.height * 0.72

        drawSky(context: &context, size: size)
        drawCelestial(context: &context, size: size)
        drawClouds(context: &context, size: size, time: time)
        drawWater(context: &context, size: size, horizonY: horizonY, time: time)
        drawIslandTerrain(context: &context, size: size, horizonY: horizonY)
        drawVegetation(context: &context, size: size, horizonY: horizonY)
        drawCottage(context: &context, size: size, horizonY: horizonY)
        drawLighthouse(context: &context, size: size, horizonY: horizonY, time: time)
        if !reduceMotion {
            drawParticles(context: &context, size: size, time: time)
        }
    }

    private func drawSky(context: inout GraphicsContext, size: CGSize) {
        let colors: [Color] = switch state.dayPhase {
        case .dawn:
            [
                Color(red: 0.36, green: 0.42, blue: 0.66),
                Color(red: 0.86, green: 0.63, blue: 0.60),
                Color(red: 0.98, green: 0.84, blue: 0.68),
            ]
        case .day:
            [
                Color(red: 0.40, green: 0.68, blue: 0.92),
                Color(red: 0.66, green: 0.84, blue: 0.96),
                Color(red: 0.88, green: 0.95, blue: 0.99),
            ]
        case .dusk:
            [
                Color(red: 0.19, green: 0.22, blue: 0.44),
                Color(red: 0.63, green: 0.37, blue: 0.48),
                Color(red: 0.96, green: 0.62, blue: 0.41),
            ]
        case .night:
            [
                Color(red: 0.05, green: 0.08, blue: 0.18),
                Color(red: 0.10, green: 0.16, blue: 0.32),
                Color(red: 0.16, green: 0.24, blue: 0.42),
            ]
        }

        let rect = CGRect(origin: .zero, size: size)
        context.fill(
            Path(rect),
            with: .linearGradient(
                Gradient(colors: colors),
                startPoint: CGPoint(x: size.width * 0.5, y: 0),
                endPoint: CGPoint(x: size.width * 0.5, y: size.height * 0.78)
            )
        )
    }

    private func drawCelestial(context: inout GraphicsContext, size: CGSize) {
        let w = size.width
        let h = size.height

        if state.dayPhase == .night || state.dayPhase == .dusk {
            // Deterministic stars.
            let starPositions: [(Double, Double, Double)] = [
                (0.12, 0.16, 1.8), (0.23, 0.28, 1.2), (0.34, 0.12, 2.0),
                (0.47, 0.22, 1.3), (0.58, 0.14, 1.6), (0.71, 0.26, 1.4),
                (0.84, 0.14, 1.9), (0.91, 0.31, 1.2), (0.16, 0.38, 1.3),
                (0.66, 0.36, 1.2), (0.41, 0.33, 1.5), (0.79, 0.39, 1.1),
            ]
            let starOpacity = state.dayPhase == .night ? 0.85 : 0.42
            for (sx, sy, sr) in starPositions {
                let p = Path(ellipseIn: CGRect(x: w * sx - sr, y: h * sy - sr, width: sr * 2, height: sr * 2))
                context.fill(p, with: .color(.white.opacity(starOpacity)))
            }
        }

        if state.dayPhase == .night {
            // Soft glowing moon.
            let r = min(w, h) * 0.085
            let cx = w * 0.20
            let cy = h * 0.23
            let halo = Path(ellipseIn: CGRect(x: cx - r * 1.9, y: cy - r * 1.9, width: r * 3.8, height: r * 3.8))
            context.fill(halo, with: .color(Color(red: 0.96, green: 0.95, blue: 0.82).opacity(0.16)))
            let moon = Path(ellipseIn: CGRect(x: cx - r, y: cy - r, width: r * 2, height: r * 2))
            context.fill(moon, with: .color(Color(red: 0.99, green: 0.97, blue: 0.86)))
        } else {
            let r = min(w, h) * (state.dayPhase == .day ? 0.09 : 0.105)
            let cx = switch state.dayPhase {
            case .dawn: w * 0.24
            case .dusk: w * 0.78
            default: w * 0.76
            }
            let cy = switch state.dayPhase {
            case .dawn: h * 0.48
            case .dusk: h * 0.52
            default: h * 0.24
            }
            let sunColor: Color = state.dayPhase == .day
                ? Color(red: 1.0, green: 0.93, blue: 0.65)
                : Color(red: 1.0, green: 0.74, blue: 0.46)
            let halo = Path(ellipseIn: CGRect(x: cx - r * 2.0, y: cy - r * 2.0, width: r * 4.0, height: r * 4.0))
            context.fill(halo, with: .color(sunColor.opacity(0.24)))
            let sun = Path(ellipseIn: CGRect(x: cx - r, y: cy - r, width: r * 2, height: r * 2))
            context.fill(sun, with: .color(sunColor))
        }
    }

    private func drawClouds(context: inout GraphicsContext, size: CGSize, time: Double) {
        let w = size.width
        let h = size.height
        let cloudColor: Color = switch (state.dayPhase, state.weather) {
        case (.night, _): Color.white.opacity(0.14)
        case (_, .rainy): Color(red: 0.68, green: 0.73, blue: 0.80).opacity(0.82)
        case (.dusk, _): Color(red: 0.98, green: 0.80, blue: 0.74).opacity(0.68)
        default: Color.white.opacity(0.80)
        }
        let driftSpeed = state.weather == .breezy ? 16.0 : (state.weather == .rainy ? 8.0 : 4.5)
        let offset = reduceMotion ? 0.0 : CGFloat((time * driftSpeed).truncatingRemainder(dividingBy: Double(w + 140)))
        let cloudCount = (state.weather == .cloudy || state.weather == .rainy) ? 4 : 2

        let anchors: [(Double, Double, Double)] = [
            (0.18, 0.24, 1.0),
            (0.60, 0.18, 0.88),
            (0.42, 0.31, 1.15),
            (0.84, 0.29, 0.92),
        ]
        for idx in 0..<cloudCount {
            let (ax, ay, scale) = anchors[idx]
            let rawX = w * ax + offset * 0.28
            let x = rawX.truncatingRemainder(dividingBy: w + 80) - 40
            let y = h * ay
            let cw = w * 0.18 * scale
            let ch = h * 0.08 * scale
            let c1 = Path(ellipseIn: CGRect(x: x - cw * 0.45, y: y - ch * 0.35, width: cw * 0.52, height: ch * 0.75))
            let c2 = Path(ellipseIn: CGRect(x: x - cw * 0.18, y: y - ch * 0.55, width: cw * 0.58, height: ch * 0.95))
            let c3 = Path(ellipseIn: CGRect(x: x + cw * 0.14, y: y - ch * 0.30, width: cw * 0.46, height: ch * 0.70))
            context.fill(c1, with: .color(cloudColor))
            context.fill(c2, with: .color(cloudColor))
            context.fill(c3, with: .color(cloudColor))
        }
    }

    private func drawWater(context: inout GraphicsContext, size: CGSize, horizonY: CGFloat, time: Double) {
        let w = size.width
        let h = size.height
        let waterColors: [Color] = switch state.dayPhase {
        case .dawn: [Color(red: 0.42, green: 0.56, blue: 0.72), Color(red: 0.24, green: 0.34, blue: 0.52)]
        case .day: [Color(red: 0.22, green: 0.62, blue: 0.80), Color(red: 0.14, green: 0.44, blue: 0.64)]
        case .dusk: [Color(red: 0.24, green: 0.32, blue: 0.50), Color(red: 0.14, green: 0.18, blue: 0.34)]
        case .night: [Color(red: 0.06, green: 0.14, blue: 0.28), Color(red: 0.03, green: 0.08, blue: 0.18)]
        }

        let waterRect = CGRect(x: 0, y: horizonY, width: w, height: h - horizonY)
        context.fill(
            Path(waterRect),
            with: .linearGradient(
                Gradient(colors: waterColors),
                startPoint: CGPoint(x: w * 0.5, y: horizonY),
                endPoint: CGPoint(x: w * 0.5, y: h)
            )
        )

        // Subtle shimmer ripples.
        let shimmerShift = reduceMotion ? 0.0 : CGFloat(sin(time * 1.4) * 5.0)
        for i in 0..<4 {
            let ry = horizonY + 10 + CGFloat(i) * (h - horizonY) * 0.22
            let rx = w * (0.15 + Double(i) * 0.18) + shimmerShift * (i.isMultiple(of: 2) ? 1 : -1)
            let rw = w * 0.14
            var line = Path()
            line.move(to: CGPoint(x: rx, y: ry))
            line.addLine(to: CGPoint(x: rx + rw, y: ry))
            context.stroke(line, with: .color(.white.opacity(0.20)), style: StrokeStyle(lineWidth: 2, lineCap: .round))
        }
    }

    private func drawIslandTerrain(context: inout GraphicsContext, size: CGSize, horizonY: CGFloat) {
        let w = size.width
        let h = size.height
        let left = w * 0.10
        let right = w * 0.90

        // Cliff soil skirt.
        var cliff = Path()
        cliff.move(to: CGPoint(x: left, y: horizonY + 2))
        cliff.addQuadCurve(
            to: CGPoint(x: right, y: horizonY + 2),
            control: CGPoint(x: w * 0.5, y: horizonY + h * 0.18)
        )
        cliff.closeSubpath()
        context.fill(cliff, with: .color(state.dayPhase == .night ? Color(red: 0.22, green: 0.20, blue: 0.24) : Color(red: 0.55, green: 0.42, blue: 0.30)))

        // Rolling green meadow mound.
        let grassTop: Color = switch (state.dayPhase, state.flourishLevel) {
        case (.night, 0...1): Color(red: 0.17, green: 0.27, blue: 0.24)
        case (.night, _): Color(red: 0.14, green: 0.34, blue: 0.27)
        case (_, 0): Color(red: 0.62, green: 0.62, blue: 0.44)
        case (_, 1): Color(red: 0.48, green: 0.68, blue: 0.40)
        case (_, 2): Color(red: 0.36, green: 0.68, blue: 0.38)
        case (_, 3): Color(red: 0.28, green: 0.66, blue: 0.36)
        default: Color(red: 0.22, green: 0.64, blue: 0.34)
        }

        var hill = Path()
        hill.move(to: CGPoint(x: left - 4, y: horizonY + 6))
        hill.addCurve(
            to: CGPoint(x: w * 0.52, y: horizonY - h * 0.16),
            control1: CGPoint(x: w * 0.20, y: horizonY - h * 0.14),
            control2: CGPoint(x: w * 0.36, y: horizonY - h * 0.18)
        )
        hill.addCurve(
            to: CGPoint(x: right + 4, y: horizonY + 6),
            control1: CGPoint(x: w * 0.68, y: horizonY - h * 0.14),
            control2: CGPoint(x: w * 0.84, y: horizonY - h * 0.12)
        )
        hill.closeSubpath()
        context.fill(hill, with: .color(grassTop))
    }

    private func drawVegetation(context: inout GraphicsContext, size: CGSize, horizonY: CGFloat) {
        let w = size.width
        let h = size.height
        let level = state.flourishLevel
        if level == 0 {
            // Bare pebbles.
            let pebble = Path(ellipseIn: CGRect(x: w * 0.28, y: horizonY - 4, width: 9, height: 5))
            context.fill(pebble, with: .color(Color.gray.opacity(0.65)))
            return
        }

        let trunkColor = Color(red: 0.39, green: 0.27, blue: 0.18)
        let canopyDark = state.dayPhase == .night
            ? Color(red: 0.10, green: 0.28, blue: 0.23)
            : Color(red: 0.18, green: 0.50, blue: 0.28)
        let canopyLight = state.dayPhase == .night
            ? Color(red: 0.16, green: 0.38, blue: 0.30)
            : Color(red: 0.30, green: 0.66, blue: 0.36)

        if level >= 1 {
            // Small bushes.
            drawBush(context: &context, x: w * 0.25, y: horizonY - 6, r: min(w, h) * 0.042, color: canopyDark)
            drawBush(context: &context, x: w * 0.57, y: horizonY - 9, r: min(w, h) * 0.036, color: canopyLight)
        }
        if level >= 2 {
            drawTree(context: &context, x: w * 0.29, baseY: horizonY - h * 0.05, height: h * 0.22, trunkColor: trunkColor, foliage: canopyDark)
        }
        if level >= 3 {
            drawTree(context: &context, x: w * 0.54, baseY: horizonY - h * 0.08, height: h * 0.19, trunkColor: trunkColor, foliage: canopyLight)
            // Wildflowers.
            let flowerColors: [Color] = [.yellow, Color(red: 0.98, green: 0.68, blue: 0.64), .white]
            for i in 0..<5 {
                let fx = w * (0.24 + Double(i) * 0.10)
                let fy = horizonY - 4 - CGFloat(i % 2) * 5
                let dot = Path(ellipseIn: CGRect(x: fx, y: fy, width: 4.5, height: 4.5))
                context.fill(dot, with: .color(flowerColors[i % flowerColors.count].opacity(0.9)))
            }
        }
        if level >= 4 {
            drawTree(context: &context, x: w * 0.21, baseY: horizonY - h * 0.02, height: h * 0.17, trunkColor: trunkColor, foliage: canopyLight)
            drawTree(context: &context, x: w * 0.61, baseY: horizonY - h * 0.05, height: h * 0.21, trunkColor: trunkColor, foliage: canopyDark)
            drawBush(context: &context, x: w * 0.68, y: horizonY - 5, r: min(w, h) * 0.044, color: canopyLight)
        }
    }

    private func drawBush(context: inout GraphicsContext, x: CGFloat, y: CGFloat, r: CGFloat, color: Color) {
        let b1 = Path(ellipseIn: CGRect(x: x - r, y: y - r * 0.8, width: r * 1.3, height: r * 1.1))
        let b2 = Path(ellipseIn: CGRect(x: x - r * 0.2, y: y - r, width: r * 1.4, height: r * 1.25))
        context.fill(b1, with: .color(color))
        context.fill(b2, with: .color(color))
    }

    private func drawTree(context: inout GraphicsContext, x: CGFloat, baseY: CGFloat, height: CGFloat, trunkColor: Color, foliage: Color) {
        let trunkW = max(3.5, height * 0.10)
        let trunk = Path(roundedRect: CGRect(x: x - trunkW * 0.5, y: baseY - height * 0.36, width: trunkW, height: height * 0.38), cornerRadius: 1.5)
        context.fill(trunk, with: .color(trunkColor))

        // Layered pine cone silhouette.
        for tier in 0..<2 {
            let ty = baseY - height * (0.28 + CGFloat(tier) * 0.26)
            let tw = height * (0.48 - CGFloat(tier) * 0.10)
            let th = height * 0.44
            var cone = Path()
            cone.move(to: CGPoint(x: x, y: ty - th))
            cone.addLine(to: CGPoint(x: x - tw * 0.5, y: ty))
            cone.addLine(to: CGPoint(x: x + tw * 0.5, y: ty))
            cone.closeSubpath()
            context.fill(cone, with: .color(foliage))
        }
    }

    private func drawCottage(context: inout GraphicsContext, size: CGSize, horizonY: CGFloat) {
        let w = size.width
        let h = size.height
        let cw = min(w * 0.18, 66)
        let ch = cw * 0.68
        let cx = w * 0.42
        let baseY = horizonY - h * 0.06

        // Wall body.
        let bodyRect = CGRect(x: cx - cw * 0.5, y: baseY - ch, width: cw, height: ch)
        let wallColor = state.dayPhase == .night
            ? Color(red: 0.38, green: 0.36, blue: 0.42)
            : Color(red: 0.96, green: 0.92, blue: 0.84)
        context.fill(Path(roundedRect: bodyRect, cornerRadius: 2), with: .color(wallColor))

        // Pitched roof.
        var roof = Path()
        roof.move(to: CGPoint(x: cx, y: baseY - ch - cw * 0.40))
        roof.addLine(to: CGPoint(x: cx - cw * 0.62, y: baseY - ch + 2))
        roof.addLine(to: CGPoint(x: cx + cw * 0.62, y: baseY - ch + 2))
        roof.closeSubpath()
        context.fill(
            roof,
            with: .color(state.dayPhase == .night ? Color(red: 0.42, green: 0.24, blue: 0.26) : Color(red: 0.78, green: 0.36, blue: 0.28))
        )

        // Warm lit windows.
        let windowColor = state.windowsLit
            ? Color(red: 1.0, green: 0.84, blue: 0.38)
            : Color(red: 0.36, green: 0.48, blue: 0.62).opacity(0.65)
        let winSize = cw * 0.22
        let leftWin = CGRect(x: cx - cw * 0.32, y: baseY - ch * 0.62, width: winSize, height: winSize)
        let rightWin = CGRect(x: cx + cw * 0.10, y: baseY - ch * 0.62, width: winSize, height: winSize)
        context.fill(Path(roundedRect: leftWin, cornerRadius: 1.5), with: .color(windowColor))
        context.fill(Path(roundedRect: rightWin, cornerRadius: 1.5), with: .color(windowColor))

        if state.windowsLit {
            let glow = Path(ellipseIn: CGRect(x: cx - cw * 0.45, y: baseY - ch * 0.82, width: cw * 0.9, height: ch * 0.65))
            context.fill(glow, with: .color(Color(red: 1.0, green: 0.82, blue: 0.35).opacity(0.16)))
        }
    }

    private func drawLighthouse(context: inout GraphicsContext, size: CGSize, horizonY: CGFloat, time: Double) {
        let w = size.width
        let h = size.height
        let baseX = w * 0.75
        let baseY = horizonY - h * 0.03
        let towerH = min(h * 0.36, 98)
        let botW = towerH * 0.28
        let topW = towerH * 0.17

        // Sweeping warm beacon light beam when lit.
        if state.beaconLit {
            let sweep = reduceMotion ? 0.0 : sin(time * 0.9) * 0.14
            let lanternY = baseY - towerH + 4
            let beamLen = w * 0.38
            var beam = Path()
            beam.move(to: CGPoint(x: baseX, y: lanternY))
            beam.addLine(to: CGPoint(x: baseX - beamLen, y: lanternY - CGFloat(0.24 + sweep) * towerH))
            beam.addLine(to: CGPoint(x: baseX - beamLen, y: lanternY + CGFloat(0.18 - sweep) * towerH))
            beam.closeSubpath()
            context.fill(
                beam,
                with: .linearGradient(
                    Gradient(colors: [
                        Color(red: 1.0, green: 0.92, blue: 0.56).opacity(0.42),
                        Color(red: 1.0, green: 0.92, blue: 0.56).opacity(0.0),
                    ]),
                    startPoint: CGPoint(x: baseX, y: lanternY),
                    endPoint: CGPoint(x: baseX - beamLen, y: lanternY)
                )
            )
        }

        // Tapered tower body.
        var tower = Path()
        tower.move(to: CGPoint(x: baseX - topW * 0.5, y: baseY - towerH))
        tower.addLine(to: CGPoint(x: baseX - botW * 0.5, y: baseY))
        tower.addLine(to: CGPoint(x: baseX + botW * 0.5, y: baseY))
        tower.addLine(to: CGPoint(x: baseX + topW * 0.5, y: baseY - towerH))
        tower.closeSubpath()
        context.fill(tower, with: .color(state.dayPhase == .night ? Color(red: 0.80, green: 0.82, blue: 0.88) : .white))

        // Classic red stripe band.
        var stripe = Path()
        let sy1 = baseY - towerH * 0.62
        let sy2 = baseY - towerH * 0.42
        let sw1 = topW + (botW - topW) * 0.38
        let sw2 = topW + (botW - topW) * 0.58
        stripe.move(to: CGPoint(x: baseX - sw1 * 0.5, y: sy1))
        stripe.addLine(to: CGPoint(x: baseX - sw2 * 0.5, y: sy2))
        stripe.addLine(to: CGPoint(x: baseX + sw2 * 0.5, y: sy2))
        stripe.addLine(to: CGPoint(x: baseX + sw1 * 0.5, y: sy1))
        stripe.closeSubpath()
        context.fill(stripe, with: .color(Color(red: 0.82, green: 0.28, blue: 0.26)))

        // Lantern room & dome.
        let lanternRect = CGRect(x: baseX - topW * 0.55, y: baseY - towerH - 8, width: topW * 1.1, height: 10)
        context.fill(
            Path(lanternRect),
            with: .color(state.beaconLit ? Color(red: 1.0, green: 0.90, blue: 0.44) : Color.secondary.opacity(0.65))
        )
        var cap = Path()
        cap.move(to: CGPoint(x: baseX, y: baseY - towerH - 16))
        cap.addLine(to: CGPoint(x: baseX - topW * 0.68, y: baseY - towerH - 7))
        cap.addLine(to: CGPoint(x: baseX + topW * 0.68, y: baseY - towerH - 7))
        cap.closeSubpath()
        context.fill(cap, with: .color(Color(red: 0.72, green: 0.24, blue: 0.24)))
    }

    private func drawParticles(context: inout GraphicsContext, size: CGSize, time: Double) {
        let w = size.width
        let h = size.height

        switch state.weather {
        case .rainy:
            for idx in 0..<24 {
                let seed = Double(idx) * 0.47
                let progress = (time * 1.45 + seed).truncatingRemainder(dividingBy: 1.0)
                let x = CGFloat(((Double(idx) * 0.083) + progress * 0.14).truncatingRemainder(dividingBy: 1.0)) * w
                let y = CGFloat(progress) * h
                var drop = Path()
                drop.move(to: CGPoint(x: x, y: y))
                drop.addLine(to: CGPoint(x: x - 4, y: y + 11))
                context.stroke(
                    drop,
                    with: .color(Color.white.opacity(0.45)),
                    style: StrokeStyle(lineWidth: 1.2, lineCap: .round)
                )
            }
        case .breezy:
            for idx in 0..<4 {
                let progress = (time * 0.28 + Double(idx) * 0.25).truncatingRemainder(dividingBy: 1.0)
                let x = CGFloat(progress) * (w + 60) - 30
                let y = h * CGFloat(0.22 + Double(idx) * 0.14)
                var ribbon = Path()
                ribbon.move(to: CGPoint(x: x, y: y))
                ribbon.addQuadCurve(
                    to: CGPoint(x: x + 38, y: y),
                    control: CGPoint(x: x + 19, y: y - 7)
                )
                context.stroke(
                    ribbon,
                    with: .color(.white.opacity(0.32)),
                    style: StrokeStyle(lineWidth: 1.6, lineCap: .round)
                )
            }
        case .sunny, .cloudy:
            if state.dayPhase == .night {
                // Soft firefly motes over meadow at night.
                for idx in 0..<5 {
                    let phase = time * 0.9 + Double(idx) * 1.3
                    let fx = w * CGFloat(0.28 + Double(idx) * 0.08) + CGFloat(sin(phase) * 6.0)
                    let fy = h * 0.62 + CGFloat(cos(phase * 0.8) * 5.0)
                    let alpha = 0.25 + 0.45 * (0.5 + 0.5 * sin(phase * 1.6))
                    let mote = Path(ellipseIn: CGRect(x: fx - 2, y: fy - 2, width: 4, height: 4))
                    context.fill(mote, with: .color(Color(red: 1.0, green: 0.92, blue: 0.48).opacity(alpha)))
                }
            }
        }
    }
}
