import SwiftUI

// MARK: - Models & Resolver (mirrors crates/holm-runtime/src/primitives_v10.rs)

/// Curated data-bound vector presets for `LivingScene(live_vector)`.
public enum LiveVectorPreset: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case liquidCup = "liquid_cup"
    case sproutPot = "sprout_pot"
    case budgetOrb = "budget_orb"

    public init(rawPreset: String) {
        switch rawPreset.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "sprout_pot", "sproutpot":
            self = .sproutPot
        case "budget_orb", "budgetorb":
            self = .budgetOrb
        default:
            self = .liquidCup
        }
    }
}

/// Normalized resolved frame state driving `LiveVectorView`.
public struct LiveVectorState: Sendable, Equatable {
    public let preset: LiveVectorPreset
    public let ratio: Double
    public let rawRatio: Double
    public let stage: Int
    public let tone: SemanticTone
    public let secondaryRatio: Double?

    public init(
        preset: LiveVectorPreset,
        ratio: Double,
        rawRatio: Double,
        stage: Int,
        tone: SemanticTone,
        secondaryRatio: Double? = nil
    ) {
        self.preset = preset
        self.ratio = ratio
        self.rawRatio = rawRatio
        self.stage = stage
        self.tone = tone
        self.secondaryRatio = secondaryRatio
    }
}

/// Pure resolver matching `crates/holm-runtime/src/primitives_v10.rs::resolve_live_vector_frame`.
public enum LiveVectorResolver {
    public static func resolve(
        preset: LiveVectorPreset,
        value: Double,
        maxValue: Double,
        secondaryValue: Double? = nil,
        fallbackTone: SemanticTone? = nil
    ) -> LiveVectorState {
        let safeMax: Double
        if maxValue.isFinite && maxValue > 0 {
            safeMax = maxValue
        } else {
            safeMax = preset == .sproutPot ? 21.0 : 100.0
        }
        let safeVal = value.isFinite ? max(0.0, value) : 0.0
        let rawRatio = safeVal / safeMax
        let ratio = min(1.0, max(0.0, rawRatio))

        let stage: Int
        switch preset {
        case .sproutPot:
            let days = Int(safeVal.rounded())
            switch days {
            case ...0: stage = 0
            case 1...2: stage = 1
            case 3...6: stage = 2
            case 7...13: stage = 3
            case 14...20: stage = 4
            default: stage = 5
            }
        case .liquidCup, .budgetOrb:
            stage = Int(min(5.0, max(0.0, (ratio * 5.0).rounded())))
        }

        let tone: SemanticTone
        switch preset {
        case .liquidCup:
            tone = ratio > 0.8 ? .warning : (fallbackTone ?? .accent)
        case .sproutPot:
            tone = stage >= 5 ? .positive : (fallbackTone ?? .positive)
        case .budgetOrb:
            if rawRatio > 0.95 {
                tone = .critical
            } else if rawRatio >= 0.70 {
                tone = .warning
            } else {
                tone = .positive
            }
        }

        let secRatio = secondaryValue.flatMap { value in
            value.isFinite ? min(1.0, max(0.0, value)) : nil
        }

        return LiveVectorState(
            preset: preset,
            ratio: ratio,
            rawRatio: rawRatio,
            stage: stage,
            tone: tone,
            secondaryRatio: secRatio
        )
    }
}

// MARK: - SwiftUI Canvas Primitive

/// Pure SwiftUI `Canvas` data-bound dynamic vector primitive (`liquid_cup`, `sprout_pot`, `budget_orb`).
/// Strictly respects `HolmReducedMotion` (static horizontal meniscus and zero animation frame callbacks).
public struct LiveVectorView: View {
    public let preset: LiveVectorPreset
    public let value: Double
    public let maxValue: Double
    public let secondaryValue: Double?
    public let title: String?
    public let caption: String?
    public let tone: SemanticTone?
    public let accentColor: Color
    /// Item 101: exact IR node id for the module-header AI entry (never a render id).
    public let irNodeId: String?
    /// Item 101: render context carrying the AI handler / preview & selection gates.
    public let renderContext: RenderContext?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.holmThemeSpec) private var themeSpec

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    public init(
        preset: LiveVectorPreset,
        value: Double,
        maxValue: Double = 100.0,
        secondaryValue: Double? = nil,
        title: String? = nil,
        caption: String? = nil,
        tone: SemanticTone? = nil,
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil
    ) {
        self.preset = preset
        self.value = value
        self.maxValue = maxValue
        self.secondaryValue = secondaryValue
        self.title = title
        self.caption = caption
        self.tone = tone
        self.accentColor = accentColor
        self.irNodeId = irNodeId
        self.renderContext = renderContext
    }

    public init(
        props: LivingSceneProps,
        preset: LiveVectorPreset = .liquidCup,
        value: Double,
        maxValue: Double = 100.0,
        secondaryValue: Double? = nil,
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil
    ) {
        self.init(
            preset: preset,
            value: value,
            maxValue: maxValue,
            secondaryValue: secondaryValue,
            title: props.title,
            caption: props.caption,
            tone: props.tone,
            accentColor: accentColor,
            irNodeId: irNodeId,
            renderContext: renderContext
        )
    }

    private var resolved: LiveVectorState {
        LiveVectorResolver.resolve(
            preset: preset,
            value: value,
            maxValue: maxValue,
            secondaryValue: secondaryValue,
            fallbackTone: tone
        )
    }

    private var primaryColor: Color {
        if themeSpec != .default {
            return DesignTokens.toneColor(resolved.tone, theme: theme)
        }
        return DesignTokens.toneColor(resolved.tone, accent: accentColor)
    }

    public var body: some View {
        let state = resolved
        let hasTitle = title.map { !$0.isEmpty } ?? false
        let headerEntryActive = HolmAiModuleHeaderGate.showsInlineButton(renderContext)
            || HolmAiModuleHeaderGate.showsHoverCapsule(renderContext)
        VStack(alignment: .leading, spacing: 8) {
            if hasTitle || headerEntryActive {
                HStack(alignment: .firstTextBaseline) {
                    if hasTitle, let title {
                        Text(title)
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                            .holmAiHeaderLeadingCluster()
                    }
                    Spacer()
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        if let irNodeId, let renderContext {
                            HolmAiModuleInlineButton(irNodeId: irNodeId, context: renderContext)
                        }
                        Text(percentOrStageLabel(for: state))
                            .font(.caption.monospacedDigit().weight(.medium))
                            .foregroundStyle(primaryColor)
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
                .aspectRatio(1.15, contentMode: .fit)
                .frame(minHeight: 132, maxHeight: 220)
                .overlay {
                    TimelineView(.animation(minimumInterval: 1.0 / 30.0, paused: reduceMotion)) { timeline in
                        let phase = reduceMotion ? 0.0 : timeline.date.timeIntervalSinceReferenceDate * 2.2
                        Canvas { context, size in
                            switch state.preset {
                            case .liquidCup:
                                drawLiquidCup(context: &context, size: size, state: state, phase: phase)
                            case .sproutPot:
                                drawSproutPot(context: &context, size: size, state: state, phase: phase)
                            case .budgetOrb:
                                drawBudgetOrb(context: &context, size: size, state: state, phase: phase)
                            }
                        }
                    }
                }
                .clipped()
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(accessibilityLabel(for: state))
                .accessibilityValue(percentOrStageLabel(for: state))
                .accessibilityHint(Self.accessibilityHint(for: state.preset, reduceMotion: reduceMotion, isEnglish: HolmKitL10n.isEnglish()))

            if let caption, !caption.isEmpty {
                Text(caption)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
        }
        .padding(14)
        .holmThemedCard(theme: theme, radius: theme.radiusLG)
    }

    // MARK: - Presets Drawing

    private func drawLiquidCup(context: inout GraphicsContext, size: CGSize, state: LiveVectorState, phase: Double) {
        let w = size.width
        let h = size.height
        let side = min(w, h)
        let cupW = side * 0.56
        let cupH = side * 0.66
        let topY = (h - cupH) * 0.5 + side * 0.03
        let bottomY = topY + cupH
        let cx = w * 0.48
        let topHalf = cupW * 0.5
        let botHalf = cupW * 0.41

        // Cup handle.
        var handle = Path()
        handle.addArc(
            center: CGPoint(x: cx + topHalf * 0.94, y: topY + cupH * 0.44),
            radius: cupH * 0.19,
            startAngle: .degrees(-78),
            endAngle: .degrees(78),
            clockwise: false
        )
        context.stroke(
            handle,
            with: .color(Color.secondary.opacity(0.55)),
            style: StrokeStyle(lineWidth: max(3.5, side * 0.042), lineCap: .round)
        )

        // Cup outer silhouette.
        var cupPath = Path()
        cupPath.move(to: CGPoint(x: cx - topHalf, y: topY))
        cupPath.addLine(to: CGPoint(x: cx - botHalf, y: bottomY - 10))
        cupPath.addQuadCurve(
            to: CGPoint(x: cx - botHalf + 12, y: bottomY),
            control: CGPoint(x: cx - botHalf, y: bottomY)
        )
        cupPath.addLine(to: CGPoint(x: cx + botHalf - 12, y: bottomY))
        cupPath.addQuadCurve(
            to: CGPoint(x: cx + botHalf, y: bottomY - 10),
            control: CGPoint(x: cx + botHalf, y: bottomY)
        )
        cupPath.addLine(to: CGPoint(x: cx + topHalf, y: topY))
        cupPath.closeSubpath()

        // Base glass fill (paper-toned in light mode, clean glass in dark mode).
        context.fill(
            cupPath,
            with: .color(colorScheme == .dark ? Color.white.opacity(0.08) : theme.subtleColor.opacity(0.82))
        )

        // Clipped liquid body.
        var liquidLayer = context
        liquidLayer.clip(to: cupPath)
        let fillTopY = bottomY - CGFloat(state.ratio) * (cupH - 8)
        let liquidBaseColor: Color = state.tone == .warning
            ? Color.orange
            : primaryColor

        // Back sine wave layer.
        if state.ratio > 0.005 {
            let amp: CGFloat = reduceMotion ? 0.0 : CGFloat(min(4.5, max(2.0, side * 0.025)))
            let backWave = makeWavePath(
                minX: cx - topHalf - 4,
                maxX: cx + topHalf + 4,
                baseY: fillTopY + 1.5,
                bottomY: bottomY + 4,
                amplitude: amp * 0.85,
                frequency: 2.0,
                phase: phase + 1.8
            )
            liquidLayer.fill(backWave, with: .color(liquidBaseColor.opacity(0.45)))

            let frontWave = makeWavePath(
                minX: cx - topHalf - 4,
                maxX: cx + topHalf + 4,
                baseY: fillTopY,
                bottomY: bottomY + 4,
                amplitude: amp,
                frequency: 1.6,
                phase: phase
            )
            liquidLayer.fill(
                frontWave,
                with: .linearGradient(
                    Gradient(colors: [liquidBaseColor.opacity(0.85), liquidBaseColor]),
                    startPoint: CGPoint(x: cx, y: fillTopY),
                    endPoint: CGPoint(x: cx, y: bottomY)
                )
            )

            // Calm rising bubbles only when motion is allowed.
            if !reduceMotion && state.ratio > 0.15 {
                for idx in 0..<4 {
                    let seed = Double(idx) * 1.7
                    let progress = (phase * 0.16 + seed).truncatingRemainder(dividingBy: 1.0)
                    let bx = cx + CGFloat(sin(seed * 3.1) * Double(botHalf) * 0.58)
                    let by = bottomY - CGFloat(progress) * (bottomY - fillTopY - 4) - 4
                    let br = CGFloat(2.0 + Double(idx % 2) * 1.2)
                    let bubble = Path(ellipseIn: CGRect(x: bx - br, y: by - br, width: br * 2, height: br * 2))
                    liquidLayer.fill(bubble, with: .color(.white.opacity(0.42 * (1.0 - progress))))
                }
            }
        }

        // Glass rim, ticks, and specular streak.
        context.stroke(
            cupPath,
            with: .color(state.tone == .warning ? Color.orange.opacity(0.75) : Color.secondary.opacity(0.45)),
            style: StrokeStyle(lineWidth: 2.2, lineJoin: .round)
        )

        var specular = Path()
        specular.move(to: CGPoint(x: cx - topHalf * 0.72, y: topY + cupH * 0.16))
        specular.addLine(to: CGPoint(x: cx - botHalf * 0.68, y: bottomY - cupH * 0.22))
        context.stroke(
            specular,
            with: .color(.white.opacity(colorScheme == .dark ? 0.30 : 0.65)),
            style: StrokeStyle(lineWidth: 3.0, lineCap: .round)
        )

        // Threshold marker line at 80%.
        let warnY = bottomY - 0.8 * (cupH - 8)
        var warnLine = Path()
        warnLine.move(to: CGPoint(x: cx + topHalf * 0.55, y: warnY))
        warnLine.addLine(to: CGPoint(x: cx + topHalf * 0.88, y: warnY))
        context.stroke(
            warnLine,
            with: .color(Color.orange.opacity(0.55)),
            style: StrokeStyle(lineWidth: 1.5, lineCap: .round, dash: [2, 2])
        )
    }

    private func drawSproutPot(context: inout GraphicsContext, size: CGSize, state: LiveVectorState, phase: Double) {
        let w = size.width
        let h = size.height
        let side = min(w, h)
        let cx = w * 0.5
        let soilY = h * 0.66
        let potTopW = side * 0.48
        let potBotW = side * 0.34
        let potH = side * 0.26
        let sway: CGFloat = reduceMotion ? 0.0 : CGFloat(sin(phase * 0.7) * 3.0)

        // Soft saucer shadow.
        let saucer = Path(
            roundedRect: CGRect(x: cx - potBotW * 0.62, y: soilY + potH - 3, width: potBotW * 1.24, height: 7),
            cornerRadius: 3.5
        )
        context.fill(saucer, with: .color(Color(red: 0.70, green: 0.42, blue: 0.30).opacity(0.65)))

        // Terracotta pot body.
        var pot = Path()
        pot.move(to: CGPoint(x: cx - potTopW * 0.48, y: soilY))
        pot.addLine(to: CGPoint(x: cx - potBotW * 0.5, y: soilY + potH))
        pot.addLine(to: CGPoint(x: cx + potBotW * 0.5, y: soilY + potH))
        pot.addLine(to: CGPoint(x: cx + potTopW * 0.48, y: soilY))
        pot.closeSubpath()
        context.fill(
            pot,
            with: .linearGradient(
                Gradient(colors: [
                    Color(red: 0.85, green: 0.51, blue: 0.36),
                    Color(red: 0.71, green: 0.39, blue: 0.27),
                ]),
                startPoint: CGPoint(x: cx - potTopW * 0.5, y: soilY),
                endPoint: CGPoint(x: cx + potTopW * 0.5, y: soilY + potH)
            )
        )

        // Pot rim lip.
        let rim = Path(
            roundedRect: CGRect(x: cx - potTopW * 0.54, y: soilY - 9, width: potTopW * 1.08, height: 12),
            cornerRadius: 4
        )
        context.fill(rim, with: .color(Color(red: 0.88, green: 0.56, blue: 0.41)))

        // Rich soil mound.
        let soil = Path(ellipseIn: CGRect(x: cx - potTopW * 0.42, y: soilY - 12, width: potTopW * 0.84, height: 11))
        context.fill(soil, with: .color(Color(red: 0.36, green: 0.25, blue: 0.18)))

        let stemGreen = Color(red: 0.28, green: 0.66, blue: 0.38)
        let leafBright = Color(red: 0.42, green: 0.78, blue: 0.46)
        let stage = max(0, min(5, state.stage))

        if stage == 0 {
            // Stage 0: Dormant seed tucked into warm soil.
            let seed = Path(ellipseIn: CGRect(x: cx - 7, y: soilY - 16, width: 14, height: 9))
            context.fill(seed, with: .color(Color(red: 0.78, green: 0.62, blue: 0.36)))
            return
        }

        // Compute stem tip per stage (pixel-clean crisp geometry).
        let stemHeight: CGFloat = switch stage {
        case 1: side * 0.13
        case 2: side * 0.23
        case 3: side * 0.33
        case 4: side * 0.40
        default: side * 0.45
        }
        let tip = CGPoint(x: cx + sway, y: soilY - 10 - stemHeight)
        let control = CGPoint(x: cx + sway * 0.4, y: soilY - 10 - stemHeight * 0.5)
        var stem = Path()
        stem.move(to: CGPoint(x: cx, y: soilY - 9))
        stem.addQuadCurve(to: tip, control: control)
        context.stroke(
            stem,
            with: .color(stemGreen),
            style: StrokeStyle(lineWidth: max(3.5, side * 0.036), lineCap: .round)
        )

        if stage >= 1 {
            // First emerging shoot leaf.
            drawLeaf(context: &context, origin: CGPoint(x: tip.x, y: tip.y + 4), angle: -0.65, length: side * 0.11, color: leafBright)
        }
        if stage >= 2 {
            // Twin cotyledon leaves.
            drawLeaf(context: &context, origin: CGPoint(x: tip.x, y: tip.y + 5), angle: 0.68, length: side * 0.12, color: leafBright)
        }
        if stage >= 3 {
            // Branching mid-stem leaves.
            let midY = soilY - 10 - stemHeight * 0.52
            let midX = cx + sway * 0.35
            drawLeaf(context: &context, origin: CGPoint(x: midX, y: midY), angle: -1.05, length: side * 0.16, color: stemGreen)
            drawLeaf(context: &context, origin: CGPoint(x: midX, y: midY - 2), angle: 1.05, length: side * 0.16, color: stemGreen)
        }
        if stage == 4 {
            // Closed rose/coral bud.
            let bud = Path(ellipseIn: CGRect(x: tip.x - 8, y: tip.y - 16, width: 16, height: 18))
            context.fill(bud, with: .color(Color(red: 0.95, green: 0.56, blue: 0.52)))
        }
        if stage >= 5 {
            // Full blooming 5-petal flower with golden center.
            let petalDist = side * 0.075
            let petalR = side * 0.058
            for idx in 0..<5 {
                let theta = Double(idx) * (2.0 * .pi / 5.0) - .pi / 2.0
                let px = tip.x + CGFloat(cos(theta)) * petalDist
                let py = tip.y - 4 + CGFloat(sin(theta)) * petalDist
                let petal = Path(ellipseIn: CGRect(x: px - petalR, y: py - petalR, width: petalR * 2, height: petalR * 2))
                context.fill(petal, with: .color(Color(red: 0.98, green: 0.66, blue: 0.58)))
            }
            let centerR = side * 0.048
            let center = Path(ellipseIn: CGRect(x: tip.x - centerR, y: tip.y - 4 - centerR, width: centerR * 2, height: centerR * 2))
            context.fill(center, with: .color(Color(red: 0.98, green: 0.80, blue: 0.28)))
        }
    }

    private func drawLeaf(context: inout GraphicsContext, origin: CGPoint, angle: Double, length: CGFloat, color: Color) {
        var leafContext = context
        leafContext.translateBy(x: origin.x, y: origin.y)
        leafContext.rotate(by: .radians(angle))
        var path = Path()
        path.move(to: .zero)
        path.addQuadCurve(
            to: CGPoint(x: 0, y: -length),
            control: CGPoint(x: -length * 0.55, y: -length * 0.45)
        )
        path.addQuadCurve(
            to: .zero,
            control: CGPoint(x: length * 0.55, y: -length * 0.45)
        )
        leafContext.fill(path, with: .color(color))
    }

    private func drawBudgetOrb(context: inout GraphicsContext, size: CGSize, state: LiveVectorState, phase: Double) {
        let w = size.width
        let h = size.height
        let side = min(w, h)
        let radius = side * 0.36
        let center = CGPoint(x: w * 0.5, y: h * 0.5)
        let orbRect = CGRect(x: center.x - radius, y: center.y - radius, width: radius * 2, height: radius * 2)
        let orbPath = Path(ellipseIn: orbRect)

        // Optional remaining-days outer track.
        if let secRatio = state.secondaryRatio {
            let outerR = radius + 8
            var track = Path()
            track.addArc(center: center, radius: outerR, startAngle: .degrees(0), endAngle: .degrees(360), clockwise: false)
            context.stroke(track, with: .color(Color.secondary.opacity(0.18)), lineWidth: 3.5)

            var arc = Path()
            arc.addArc(
                center: center,
                radius: outerR,
                startAngle: .degrees(-90),
                endAngle: .degrees(-90 + 360 * secRatio),
                clockwise: false
            )
            context.stroke(
                arc,
                with: .color(primaryColor.opacity(0.7)),
                style: StrokeStyle(lineWidth: 3.5, lineCap: .round)
            )
        }

        // Translucent orb interior.
        context.fill(
            orbPath,
            with: .radialGradient(
                Gradient(colors: [
                    Color.white.opacity(colorScheme == .dark ? 0.14 : 0.72),
                    colorScheme == .dark ? Color.white.opacity(0.05) : Color.black.opacity(0.05),
                ]),
                center: CGPoint(x: center.x - radius * 0.25, y: center.y - radius * 0.25),
                startRadius: 2,
                endRadius: radius
            )
        )

        // Clipped wave liquid inside orb.
        var orbClip = context
        orbClip.clip(to: orbPath)
        let fillY = orbRect.maxY - CGFloat(state.ratio) * orbRect.height
        let orbColor: Color = switch state.tone {
        case .critical: .red
        case .warning: .orange
        default: .green
        }

        if state.ratio > 0.005 {
            let amp: CGFloat = reduceMotion ? 0.0 : CGFloat(min(4.5, max(2.0, side * 0.025)))
            let back = makeWavePath(
                minX: orbRect.minX - 6,
                maxX: orbRect.maxX + 6,
                baseY: fillY + 2,
                bottomY: orbRect.maxY + 6,
                amplitude: amp * 0.85,
                frequency: 2.0,
                phase: phase + 2.1
            )
            orbClip.fill(back, with: .color(orbColor.opacity(0.42)))

            let front = makeWavePath(
                minX: orbRect.minX - 6,
                maxX: orbRect.maxX + 6,
                baseY: fillY,
                bottomY: orbRect.maxY + 6,
                amplitude: amp,
                frequency: 1.7,
                phase: phase
            )
            orbClip.fill(
                front,
                with: .linearGradient(
                    Gradient(colors: [orbColor.opacity(0.84), orbColor]),
                    startPoint: CGPoint(x: center.x, y: fillY),
                    endPoint: CGPoint(x: center.x, y: orbRect.maxY)
                )
            )
        }

        // Glass outer border & top highlight glint.
        context.stroke(orbPath, with: .color(orbColor.opacity(0.55)), lineWidth: 2.0)

        let glint = Path(
            ellipseIn: CGRect(
                x: center.x - radius * 0.48,
                y: center.y - radius * 0.64,
                width: radius * 0.42,
                height: radius * 0.22
            )
        )
        context.fill(glint, with: .color(.white.opacity(colorScheme == .dark ? 0.25 : 0.65)))
    }

    private func makeWavePath(
        minX: CGFloat,
        maxX: CGFloat,
        baseY: CGFloat,
        bottomY: CGFloat,
        amplitude: CGFloat,
        frequency: Double,
        phase: Double
    ) -> Path {
        var path = Path()
        let span = max(1.0, maxX - minX)
        let steps = 28
        for idx in 0...steps {
            let t = CGFloat(idx) / CGFloat(steps)
            let x = minX + t * span
            let y = baseY + sin(Double(t) * .pi * 2.0 * frequency + phase) * amplitude
            if idx == 0 {
                path.move(to: CGPoint(x: x, y: y))
            } else {
                path.addLine(to: CGPoint(x: x, y: y))
            }
        }
        path.addLine(to: CGPoint(x: maxX, y: bottomY))
        path.addLine(to: CGPoint(x: minX, y: bottomY))
        path.closeSubpath()
        return path
    }

    private func percentOrStageLabel(for state: LiveVectorState) -> String {
        switch state.preset {
        case .sproutPot:
            let stageNamesEn = ["Seed", "Sprout", "Twin Leaves", "Stem", "Bud", "Bloom"]
            let stageNamesZh = ["种子", "破土", "双叶", "枝叶", "花苞", "绽放"]
            let idx = max(0, min(5, state.stage))
            return HolmKitL10n.isEnglish() ? stageNamesEn[idx] : stageNamesZh[idx]
        case .liquidCup, .budgetOrb:
            let pctDouble = state.rawRatio.isFinite ? min(999.0, max(0.0, state.rawRatio * 100.0)) : 0.0
            let pct = Int(pctDouble.rounded())
            return "\(pct)%"
        }
    }

    public static func accessibilityHint(for preset: LiveVectorPreset, reduceMotion: Bool, isEnglish: Bool) -> String {
        let motionNote = reduceMotion
            ? (isEnglish ? " (still display)" : "（静止展示）")
            : ""
        switch preset {
        case .liquidCup:
            return (isEnglish ? "Reflects current intake level relative to your target" : "展示当前摄入进度与目标液面") + motionNote
        case .sproutPot:
            return (isEnglish ? "Reflects growth stage as consecutive days accumulate" : "随连续天数成长并展示当前阶段") + motionNote
        case .budgetOrb:
            return (isEnglish ? "Reflects spending ratio against your budget" : "展示当前支出占预算的比例状态") + motionNote
        }
    }

    private func accessibilityLabel(for state: LiveVectorState) -> String {
        if let title, !title.isEmpty { return title }
        switch state.preset {
        case .liquidCup:
            return HolmKitL10n.isEnglish() ? "Liquid cup level" : "液面刻度杯"
        case .sproutPot:
            return HolmKitL10n.isEnglish() ? "Growth sprout pot" : "成长盆栽"
        case .budgetOrb:
            return HolmKitL10n.isEnglish() ? "Budget water orb" : "预算水位球"
        }
    }
}
