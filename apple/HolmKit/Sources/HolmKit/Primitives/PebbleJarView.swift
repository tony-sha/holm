import SwiftUI
#if os(iOS) && canImport(CoreMotion)
import CoreMotion
#endif

// MARK: - iOS Safe Accelerometer Monitor

#if os(iOS) && canImport(CoreMotion)
@MainActor
private final class PebbleMotionMonitor {
    private let manager = CMMotionManager()
    private var lastImpulseDate: Date = .distantPast

    var isAvailable: Bool {
        manager.isAccelerometerAvailable
    }

    func start(onShake: @escaping @MainActor (_ ax: Double, _ ay: Double) -> Void) {
        guard manager.isAccelerometerAvailable else { return }
        guard !manager.isAccelerometerActive else { return }
        manager.accelerometerUpdateInterval = 0.05 // 20 Hz
        manager.startAccelerometerUpdates(to: .main) { [weak self] data, _ in
            guard let data else { return }
            let ax = data.acceleration.x
            let ay = data.acceleration.y
            let az = data.acceleration.z
            let magnitude = sqrt(ax * ax + ay * ay + az * az)
            guard magnitude > 1.6 else { return }
            Task { @MainActor [weak self] in
                guard let self else { return }
                let now = Date()
                guard now.timeIntervalSince(self.lastImpulseDate) >= 0.35 else { return }
                self.lastImpulseDate = now
                onShake(ax, ay)
            }
        }
    }

    func stop() {
        if manager.isAccelerometerActive {
            manager.stopAccelerometerUpdates()
        }
    }
}
#endif

// MARK: - PebbleJarView

/// 2D rigid-body physics pebble jar (`PebbleJar`).
///
/// Platform & accessibility guarantees:
/// - Renders at most `60` labeled pebbles (excess displayed in a `+N` badge).
/// - On iOS (with Reduce Motion off), drives `TimelineView(.animation(paused:))` until all pebbles settle
///   and automatically halts frame callbacks (0% idle CPU). Supports gentle CoreMotion shake when available.
/// - On macOS and whenever Reduce Motion is enabled, displays a deterministic pre-settled static stack
///   with **zero** animation frame callbacks.
/// - Strictly bounded with INV-11 `.clipped()`.
public struct PebbleJarView: View {
    public let title: String?
    public let jarShape: PebbleJarShape
    public let items: [PebbleItemModel]
    public let capacity: Int
    public let shakeEnabled: Bool
    public let accentColor: Color
    public let onPebbleTap: (@MainActor (PebbleItemModel) -> Void)?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var colorScheme

    @State private var engine: PebblePhysicsEngine
    @State private var lastFrameDate: Date?
    @State private var highlightedId: String?
    #if os(iOS) && canImport(CoreMotion)
    @State private var motionMonitor = PebbleMotionMonitor()
    #endif

    public init(
        title: String? = nil,
        jarShape: PebbleJarShape = .mason,
        items: [PebbleItemModel],
        capacity: Int = PebblePhysicsEngine.maxPebbles,
        shakeEnabled: Bool = true,
        accentColor: Color = .accentColor,
        onPebbleTap: (@MainActor (PebbleItemModel) -> Void)? = nil
    ) {
        self.title = title
        self.jarShape = jarShape
        self.items = items
        self.capacity = max(1, min(PebblePhysicsEngine.maxPebbles, capacity))
        self.shakeEnabled = shakeEnabled
        self.accentColor = accentColor
        self.onPebbleTap = onPebbleTap

        #if os(iOS)
        let startStatic = false
        #else
        let startStatic = true
        #endif
        _engine = State(
            initialValue: PebblePhysicsEngine(
                items: items,
                capacity: max(1, min(PebblePhysicsEngine.maxPebbles, capacity)),
                width: 280,
                height: 320,
                jarShape: jarShape,
                preSettle: startStatic
            )
        )
    }

    public init(
        props: PebbleJarProps,
        items: [PebbleItemModel] = [],
        accentColor: Color = .accentColor,
        onPebbleTap: (@MainActor (PebbleItemModel) -> Void)? = nil
    ) {
        self.init(
            title: props.title,
            jarShape: PebbleJarShape(rawShape: props.jarShape),
            items: items,
            capacity: PebblePhysicsEngine.maxPebbles,
            shakeEnabled: props.shakeEnabled,
            accentColor: accentColor,
            onPebbleTap: onPebbleTap
        )
    }

    private var usesStaticMode: Bool {
        #if os(iOS)
        return reduceMotion
        #else
        return true
        #endif
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            headerRow

            Color.clear
                .frame(maxWidth: .infinity)
                .aspectRatio(0.88, contentMode: .fit)
                .frame(minHeight: 220, maxHeight: 380)
                .frame(maxWidth: .infinity, alignment: .center)
                .overlay {
                    GeometryReader { proxy in
                        let size = proxy.size
                        jarContent()
                            .onAppear {
                                engine.resize(
                                    width: max(80, Double(size.width)),
                                    height: max(80, Double(size.height)),
                                    jarShape: jarShape,
                                    preSettle: usesStaticMode
                                )
                            }
                            .onChange(of: size) { _, newSize in
                                engine.resize(
                                    width: max(80, Double(newSize.width)),
                                    height: max(80, Double(newSize.height)),
                                    jarShape: jarShape,
                                    preSettle: usesStaticMode
                                )
                            }
                    }
                }
                .clipped()
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(title ?? (HolmKitL10n.isEnglish() ? "Pebble jar" : "彩珠玻璃罐"))
                .accessibilityValue(accessibilitySummary)
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .fill(colorScheme == .dark ? Color.white.opacity(0.06) : Color.black.opacity(0.03))
        )
        .onChange(of: items) { _, nextItems in
            lastFrameDate = nil
            engine.updateItems(nextItems, capacity: capacity, preSettle: usesStaticMode)
        }
        .onChange(of: reduceMotion) { _, isReduced in
            if isReduced {
                engine.settleDeterministically()
                lastFrameDate = nil
                #if os(iOS) && canImport(CoreMotion)
                motionMonitor.stop()
                #endif
            } else {
                startMotionIfNeeded()
            }
        }
        .onAppear {
            if usesStaticMode {
                engine.settleDeterministically()
            }
            startMotionIfNeeded()
        }
        .onDisappear {
            #if os(iOS) && canImport(CoreMotion)
            motionMonitor.stop()
            #endif
        }
    }

    // MARK: - Header

    @ViewBuilder
    private var headerRow: some View {
        HStack(spacing: 8) {
            if let title, !title.isEmpty {
                Text(title)
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(1)
            } else {
                Text(HolmKitL10n.isEnglish() ? "Collection Jar" : "收集瓶")
                    .font(.subheadline.weight(.semibold))
            }
            Spacer()
            if engine.overflowCount > 0 {
                Text("+\(engine.overflowCount)")
                    .font(.caption.monospacedDigit().weight(.semibold))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(Capsule().fill(accentColor.opacity(0.16)))
                    .foregroundStyle(accentColor)
            }
            #if os(iOS)
            if shakeEnabled && !usesStaticMode && !items.isEmpty {
                Button {
                    triggerShake(ax: 0.45, ay: -1.1)
                } label: {
                    Image(systemName: "sparkles")
                        .font(.caption.weight(.semibold))
                        .padding(6)
                        .background(Circle().fill(Color.secondary.opacity(0.12)))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(HolmKitL10n.isEnglish() ? "Shake jar" : "轻晃瓶子")
            }
            #endif
        }
    }

    // MARK: - Canvas & Physics Loop

    @ViewBuilder
    private func jarContent() -> some View {
        if usesStaticMode {
            // Zero animation frame callbacks on macOS and when Reduce Motion is enabled.
            jarCanvas()
                .contentShape(Rectangle())
                .gesture(
                    SpatialTapGesture().onEnded { value in
                        handleTap(at: value.location)
                    }
                )
        } else {
            TimelineView(.animation(paused: engine.isSleeping)) { timeline in
                jarCanvas()
                    .onChange(of: timeline.date) { _, newDate in
                        guard !engine.isSleeping else {
                            lastFrameDate = nil
                            return
                        }
                        if let previous = lastFrameDate {
                            let dt = newDate.timeIntervalSince(previous)
                            engine.step(deltaTime: dt)
                        }
                        lastFrameDate = newDate
                    }
            }
            .contentShape(Rectangle())
            .gesture(
                SpatialTapGesture().onEnded { value in
                    handleTap(at: value.location)
                }
            )
        }
    }

    private func jarCanvas() -> some View {
        ZStack {
            Canvas { context, canvasSize in
                let path = makeJarPath(in: canvasSize, shape: jarShape)

                // Soft frosted vessel backdrop.
                context.fill(
                    path,
                    with: .linearGradient(
                        Gradient(colors: [
                            colorScheme == .dark ? Color.white.opacity(0.08) : Color.white.opacity(0.75),
                            colorScheme == .dark ? Color.white.opacity(0.03) : Color.black.opacity(0.03),
                        ]),
                        startPoint: CGPoint(x: 0, y: 0),
                        endPoint: CGPoint(x: canvasSize.width, y: canvasSize.height)
                    )
                )

                // Clipped pebbles layer.
                var inside = context
                inside.clip(to: path)
                for body in engine.bodies {
                    drawPebble(body, in: &inside)
                }

                // Glass rim & highlight streaks.
                context.stroke(
                    path,
                    with: .color(colorScheme == .dark ? Color.white.opacity(0.28) : Color.black.opacity(0.18)),
                    style: StrokeStyle(lineWidth: 2.2, lineJoin: .round)
                )

                var highlight = Path()
                highlight.move(to: CGPoint(x: canvasSize.width * 0.16, y: canvasSize.height * 0.25))
                highlight.addLine(to: CGPoint(x: canvasSize.width * 0.16, y: canvasSize.height * 0.78))
                context.stroke(
                    highlight,
                    with: .color(.white.opacity(colorScheme == .dark ? 0.22 : 0.65)),
                    style: StrokeStyle(lineWidth: 3.5, lineCap: .round)
                )

                // Jar lid / cork stopper.
                let lidWidth = jarShape == .flask ? canvasSize.width * 0.38 : canvasSize.width * 0.56
                let lidRect = CGRect(
                    x: (canvasSize.width - lidWidth) * 0.5,
                    y: max(4, canvasSize.height * 0.04),
                    width: lidWidth,
                    height: max(10, canvasSize.height * 0.055)
                )
                context.fill(
                    Path(roundedRect: lidRect, cornerRadius: 5),
                    with: .color(Color(red: 0.74, green: 0.58, blue: 0.42).opacity(0.86))
                )
            }

            if engine.bodies.isEmpty {
                VStack(spacing: 4) {
                    Text(HolmKitL10n.isEnglish() ? "Empty jar" : "瓶子还是空的")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(.secondary)
                    Text(HolmKitL10n.isEnglish() ? "New entries drop in as pebbles" : "每记一笔都会落入一颗彩珠")
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                }
                .multilineTextAlignment(.center)
                .padding(.horizontal, 24)
            }
        }
    }

    private func drawPebble(_ body: PebbleBody, in context: inout GraphicsContext) {
        let baseColor = pebbleColor(for: body.tone, seed: body.recordId)
        let center = CGPoint(x: body.x, y: body.y)
        let r = CGFloat(body.radius)
        let rect = CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2)
        let circle = Path(ellipseIn: rect)

        context.fill(
            circle,
            with: .radialGradient(
                Gradient(colors: [
                    baseColor.opacity(0.82),
                    baseColor,
                ]),
                center: CGPoint(x: center.x - r * 0.28, y: center.y - r * 0.28),
                startRadius: 1,
                endRadius: r * 1.1
            )
        )

        let isSelected = highlightedId == body.recordId
        context.stroke(
            circle,
            with: .color(isSelected ? .white : Color.white.opacity(0.35)),
            lineWidth: isSelected ? 2.5 : 1.0
        )

        // Subtle glass glint.
        let glint = Path(
            ellipseIn: CGRect(
                x: center.x - r * 0.48,
                y: center.y - r * 0.60,
                width: r * 0.44,
                height: r * 0.26
            )
        )
        context.fill(glint, with: .color(.white.opacity(0.45)))

        // Short legible label inside the pebble.
        let trimmed = shortLabel(body.label, radius: body.radius)
        if !trimmed.isEmpty {
            let fontSize = max(8.0, min(13.0, r * 0.56))
            let text = Text(trimmed)
                .font(.system(size: fontSize, weight: .semibold, design: .rounded))
                .foregroundColor(.white)
            var textContext = context
            textContext.translateBy(x: center.x, y: center.y)
            textContext.rotate(by: .radians(body.rotation))
            textContext.draw(text, at: .zero, anchor: .center)
        }
    }

    private func makeJarPath(in size: CGSize, shape: PebbleJarShape) -> Path {
        let w = size.width
        let h = size.height
        let top = h * 0.09
        let bottom = h - 8.0
        let sidePad: CGFloat = 10.0

        var path = Path()
        switch shape {
        case .mason:
            let neckHalf = w * 0.30
            let bodyLeft = sidePad
            let bodyRight = w - sidePad
            let shoulderY = top + (bottom - top) * 0.20
            path.move(to: CGPoint(x: w * 0.5 - neckHalf, y: top))
            path.addLine(to: CGPoint(x: w * 0.5 + neckHalf, y: top))
            path.addQuadCurve(
                to: CGPoint(x: bodyRight, y: shoulderY),
                control: CGPoint(x: bodyRight, y: top + (shoulderY - top) * 0.35)
            )
            path.addLine(to: CGPoint(x: bodyRight, y: bottom - 26))
            path.addQuadCurve(
                to: CGPoint(x: bodyRight - 26, y: bottom),
                control: CGPoint(x: bodyRight, y: bottom)
            )
            path.addLine(to: CGPoint(x: bodyLeft + 26, y: bottom))
            path.addQuadCurve(
                to: CGPoint(x: bodyLeft, y: bottom - 26),
                control: CGPoint(x: bodyLeft, y: bottom)
            )
            path.addLine(to: CGPoint(x: bodyLeft, y: shoulderY))
            path.addQuadCurve(
                to: CGPoint(x: w * 0.5 - neckHalf, y: top),
                control: CGPoint(x: bodyLeft, y: top + (shoulderY - top) * 0.35)
            )
            path.closeSubpath()

        case .flask:
            let neckHalf = w * 0.19
            let neckBottom = top + (bottom - top) * 0.26
            let bodyLeft = sidePad
            let bodyRight = w - sidePad
            path.move(to: CGPoint(x: w * 0.5 - neckHalf, y: top))
            path.addLine(to: CGPoint(x: w * 0.5 + neckHalf, y: top))
            path.addLine(to: CGPoint(x: w * 0.5 + neckHalf, y: neckBottom))
            path.addCurve(
                to: CGPoint(x: bodyRight, y: bottom - 28),
                control1: CGPoint(x: w * 0.72, y: neckBottom + 24),
                control2: CGPoint(x: bodyRight, y: bottom - 95)
            )
            path.addQuadCurve(
                to: CGPoint(x: bodyRight - 28, y: bottom),
                control: CGPoint(x: bodyRight, y: bottom)
            )
            path.addLine(to: CGPoint(x: bodyLeft + 28, y: bottom))
            path.addQuadCurve(
                to: CGPoint(x: bodyLeft, y: bottom - 28),
                control: CGPoint(x: bodyLeft, y: bottom)
            )
            path.addCurve(
                to: CGPoint(x: w * 0.5 - neckHalf, y: neckBottom),
                control1: CGPoint(x: bodyLeft, y: bottom - 95),
                control2: CGPoint(x: w * 0.28, y: neckBottom + 24)
            )
            path.closeSubpath()

        case .pill:
            let rect = CGRect(x: sidePad, y: top, width: w - sidePad * 2, height: bottom - top)
            path.addRoundedRect(in: rect, cornerSize: CGSize(width: rect.width * 0.5, height: rect.width * 0.5))
        }
        return path
    }

    private func pebbleColor(for tone: SemanticTone, seed: String) -> Color {
        if tone != .neutral {
            return DesignTokens.toneColor(tone, accent: accentColor)
        }
        let palette: [Color] = [
            Color(red: 0.35, green: 0.58, blue: 0.80),
            Color(red: 0.44, green: 0.68, blue: 0.54),
            Color(red: 0.86, green: 0.56, blue: 0.38),
            Color(red: 0.68, green: 0.48, blue: 0.72),
            Color(red: 0.82, green: 0.44, blue: 0.46),
            Color(red: 0.38, green: 0.66, blue: 0.68),
        ]
        let idx = Int(PebblePhysicsEngine.fnv1aHash(seed) % UInt64(palette.count))
        return palette[idx]
    }

    private func shortLabel(_ raw: String, radius: Double) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "" }
        let maxChars = radius >= 22 ? 3 : 2
        return String(trimmed.prefix(maxChars))
    }

    private func handleTap(at point: CGPoint) {
        guard let body = engine.hitTest(point: point) else { return }
        highlightedId = body.recordId
        HolmSensoryEngine.shared.play(.tick)
        if let item = items.first(where: { $0.recordId == body.recordId }) {
            onPebbleTap?(item)
        }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(260))
            if highlightedId == body.recordId {
                highlightedId = nil
            }
        }
    }

    private func triggerShake(ax: Double, ay: Double) {
        lastFrameDate = nil
        engine.applyShakeImpulse(ax: ax, ay: ay, strength: 1.0)
        HolmSensoryEngine.shared.play(.tick)
    }

    private func startMotionIfNeeded() {
        #if os(iOS) && canImport(CoreMotion)
        guard shakeEnabled, !usesStaticMode, motionMonitor.isAvailable else { return }
        motionMonitor.start { ax, ay in
            triggerShake(ax: ax, ay: ay)
        }
        #endif
    }

    private var accessibilitySummary: String {
        let count = engine.bodies.count
        if HolmKitL10n.isEnglish() {
            if engine.overflowCount > 0 {
                return "\(count) pebbles shown, plus \(engine.overflowCount) more"
            }
            return "\(count) pebbles"
        } else {
            if engine.overflowCount > 0 {
                return "显示 \(count) 颗彩珠，另有 \(engine.overflowCount) 条"
            }
            return "共 \(count) 颗彩珠"
        }
    }
}
