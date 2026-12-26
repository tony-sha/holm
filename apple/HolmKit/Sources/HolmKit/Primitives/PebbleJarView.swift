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
/// - On both macOS and iOS (when Reduce Motion is off), supports direct dragging/flinging of pebbles
///   plus a "Shake" impulse button, automatically halting frame callbacks once all pebbles settle (0% idle CPU).
/// - Whenever Reduce Motion is enabled, displays a deterministic pre-settled static stack
///   with **zero** animation frame callbacks.
/// - Strictly bounded with INV-11 `.clipped()`.
public struct PebbleJarView: View {
    public let title: String?
    public let jarShape: PebbleJarShape
    public let items: [PebbleItemModel]
    public let capacity: Int
    public let shakeEnabled: Bool
    public let accentColor: Color
    public let irNodeId: String?
    public let renderContext: RenderContext?
    public let onPebbleTap: (@MainActor (PebbleItemModel) -> Void)?
    /// Optional deterministic observability seam for the shake action (Item 100 hit tests).
    /// Production callers may leave it nil; it does not alter the physics impulse.
    public let onShake: (@MainActor () -> Void)?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// Item 100 hosted-test seam: deterministic override for Reduce Motion because the public
    /// `\.accessibilityReduceMotion` key path is read-only in the Xcode 26 SDK.
    @Environment(\.holmPebbleJarReduceMotionOverride) private var reduceMotionOverride
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.holmThemeSpec) private var themeSpec

    @State private var engine: PebblePhysicsEngine
    @State private var lastFrameDate: Date?
    @State private var highlightedId: String?
    @State private var inspectedPebble: PebbleBody?
    @State private var selectedHabitFilter: String?
    @State private var dragStartLocation: CGPoint?
    @State private var dragLastLocation: CGPoint?
    @State private var dragLastTime: Date?
    @State private var dragVelocity: CGSize = .zero
    @State private var isDraggingPebble: Bool = false
    #if os(iOS) && canImport(CoreMotion)
    @State private var motionMonitor = PebbleMotionMonitor()
    #endif

    private static let mineralJadePalette: [Color] = [
        HolmRGB(hex: "#2B6244").color, // Copperplate pine green
        HolmRGB(hex: "#3E6B4F").color, // Mineral jade
        HolmRGB(hex: "#58866B").color, // Moss celadon
        HolmRGB(hex: "#9C6B3B").color, // Warm amber ochre
        HolmRGB(hex: "#3E6478").color, // Slate teal
        HolmRGB(hex: "#B55742").color, // Terracotta cinnabar
    ]

    public init(
        title: String? = nil,
        jarShape: PebbleJarShape = .mason,
        items: [PebbleItemModel],
        capacity: Int = PebblePhysicsEngine.maxPebbles,
        shakeEnabled: Bool = true,
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onPebbleTap: (@MainActor (PebbleItemModel) -> Void)? = nil,
        onShake: (@MainActor () -> Void)? = nil
    ) {
        self.title = title
        self.jarShape = jarShape
        self.items = items
        self.capacity = max(1, min(PebblePhysicsEngine.maxPebbles, capacity))
        self.shakeEnabled = shakeEnabled
        self.accentColor = accentColor
        self.irNodeId = irNodeId
        self.renderContext = renderContext
        self.onPebbleTap = onPebbleTap
        self.onShake = onShake

        _engine = State(
            initialValue: PebblePhysicsEngine(
                items: items,
                capacity: max(1, min(PebblePhysicsEngine.maxPebbles, capacity)),
                width: 280,
                height: 320,
                jarShape: jarShape,
                preSettle: true
            )
        )
    }

    public init(
        props: PebbleJarProps,
        items: [PebbleItemModel] = [],
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onPebbleTap: (@MainActor (PebbleItemModel) -> Void)? = nil
    ) {
        self.init(
            title: props.title,
            jarShape: PebbleJarShape(rawShape: props.jarShape),
            items: items,
            capacity: PebblePhysicsEngine.maxPebbles,
            shakeEnabled: props.shakeEnabled,
            accentColor: accentColor,
            irNodeId: irNodeId,
            renderContext: renderContext,
            onPebbleTap: onPebbleTap
        )
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var usesStaticMode: Bool {
        reduceMotionOverride ?? reduceMotion
    }

    private var habitLegendItems: [(label: String, count: Int, color: Color)] {
        var counts: [String: Int] = [:]
        var order: [String] = []
        for body in engine.bodies {
            let trimmed = body.label.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { continue }
            if counts[trimmed] == nil {
                order.append(trimmed)
            }
            counts[trimmed, default: 0] += 1
        }
        return order.prefix(6).map { label in
            let color = pebbleColor(for: .neutral, label: label, seed: label)
            return (label: label, count: counts[label] ?? 1, color: color)
        }
    }

    public var body: some View {
        let isEnglish = HolmKitL10n.isEnglish()
        VStack(alignment: .leading, spacing: 10) {
            headerRow
                .contentShape(Rectangle())
                .holmAiModifiableHeaderOnly(irNodeId: irNodeId, context: renderContext)

            if let inspected = inspectedPebble {
                HStack(spacing: 6) {
                    Circle()
                        .fill(pebbleColor(for: inspected.tone, label: inspected.label, seed: inspected.recordId))
                        .frame(width: 8, height: 8)
                    Text(inspected.label)
                        .font(.system(.caption, design: theme.bodyFontDesign, weight: .semibold))
                        .foregroundStyle(theme.textPrimaryColor)
                        .lineLimit(1)
                    if let dateLabel = inspected.dateLabel, !dateLabel.isEmpty {
                        Text("· \(dateLabel)")
                            .font(.system(.caption2, design: .monospaced))
                            .foregroundStyle(theme.textSecondaryColor)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 4)
                    Button {
                        inspectedPebble = nil
                        highlightedId = nil
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.caption)
                            .foregroundStyle(theme.textTertiaryColor)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(isEnglish ? "Dismiss pebble detail" : "关闭彩珠详情")
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(theme.subtleColor, in: Capsule())
                .overlay(Capsule().strokeBorder(theme.borderColor, lineWidth: 0.8))
            }

            Color.clear
                .frame(maxWidth: 340)
                .aspectRatio(0.88, contentMode: .fit)
                .frame(minHeight: 240, maxHeight: 380)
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
                .frame(maxWidth: .infinity, alignment: .center)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(title ?? (isEnglish ? "Pebble jar" : "彩珠玻璃罐"))
                .accessibilityValue(accessibilitySummary)
                .accessibilityHint(
                    usesStaticMode
                        ? (isEnglish
                            ? "Static summary view; tap a pebble to inspect details"
                            : "静止汇总视图，轻点彩珠可查看详情")
                        : (isEnglish
                            ? "Drag pebbles to toss them, tap to inspect, or shake the jar"
                            : "可拖拽甩动石子、轻点查看来源日期，或点击摇一摇罐子")
                )

            if !habitLegendItems.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(habitLegendItems, id: \.label) { entry in
                            let isSelected = selectedHabitFilter == entry.label
                            Button {
                                selectedHabitFilter = isSelected ? nil : entry.label
                                HolmSensoryEngine.shared.play(.tick)
                            } label: {
                                HStack(spacing: 5) {
                                    Circle()
                                        .fill(entry.color)
                                        .frame(width: 8, height: 8)
                                    Text(entry.label)
                                        .font(.system(.caption2, design: theme.bodyFontDesign, weight: isSelected ? .semibold : .regular))
                                        .foregroundStyle(isSelected ? theme.accentForegroundColor : theme.textPrimaryColor)
                                        .lineLimit(1)
                                    Text("\(entry.count)")
                                        .font(.system(.caption2, design: .monospaced))
                                        .foregroundStyle(isSelected ? theme.accentForegroundColor.opacity(0.85) : theme.textTertiaryColor)
                                }
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(
                                    isSelected ? theme.accentColor : theme.subtleColor,
                                    in: Capsule()
                                )
                                .overlay(
                                    Capsule().strokeBorder(theme.borderColor.opacity(isSelected ? 0 : 0.7), lineWidth: 0.8)
                                )
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("\(entry.label), \(entry.count)")
                            .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                        }
                    }
                }
            }
        }
        .padding(14)
        .holmThemedCard(theme: theme, radius: theme.radiusLG)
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
            Group {
                if let title, !title.isEmpty {
                    Text(title)
                        .font(.subheadline.weight(.semibold))
                        .lineLimit(1)
                } else {
                    Text(HolmKitL10n.isEnglish() ? "Collection Jar" : "收集瓶")
                        .font(.subheadline.weight(.semibold))
                }
            }
            .holmAiHeaderLeadingCluster()
            Spacer()
            HStack(spacing: 8) {
                if engine.overflowCount > 0 {
                    Text("+\(engine.overflowCount)")
                        .font(.caption.monospacedDigit().weight(.semibold))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(Capsule().fill(accentColor.opacity(0.16)))
                        .foregroundStyle(accentColor)
                        .accessibilityIdentifier("holm.pebbleJar.overflowBadge")
                        .accessibilityLabel(
                            HolmKitL10n.isEnglish()
                                ? "\(engine.overflowCount) additional entries not shown in the jar"
                                : "另有 \(engine.overflowCount) 条记录未在瓶内显示"
                        )
                }
                if shakeEnabled && !usesStaticMode && !items.isEmpty {
                    Button {
                        triggerShake(ax: 0.55, ay: -1.35)
                    } label: {
                        HStack(spacing: 4) {
                            Image(systemName: "waveform.path")
                                .font(.caption2.weight(.semibold))
                            Text(HolmKitL10n.isEnglish() ? "Shake" : "摇一摇")
                                .font(.caption2.weight(.semibold))
                        }
                        .foregroundStyle(theme.accentColor)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 5)
                        .background(theme.subtleColor, in: Capsule())
                        .overlay(Capsule().strokeBorder(theme.borderColor, lineWidth: 0.8))
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("holm.pebbleJar.shake")
                    .accessibilityLabel(HolmKitL10n.isEnglish() ? "Shake jar" : "摇一摇罐子")
                    .accessibilityHint(HolmKitL10n.isEnglish() ? "Applies a real shake impulse to toss the pebbles" : "给罐中石子施加真实物理冲量重新排列")
                }
            }
            .holmAiHeaderTrailingCluster()
        }
    }

    // MARK: - Canvas & Physics Loop

    @ViewBuilder
    private func jarContent() -> some View {
        if usesStaticMode {
            // Zero animation frame callbacks when Reduce Motion is enabled.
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
            #if os(macOS)
            .onContinuousHover { phase in
                guard !isDraggingPebble else { return }
                switch phase {
                case let .active(loc):
                    if let body = engine.hitTest(point: loc, touchMargin: 4) {
                        highlightedId = body.recordId
                        inspectedPebble = body
                    } else if inspectedPebble != nil {
                        highlightedId = nil
                    }
                case .ended:
                    highlightedId = nil
                }
            }
            #endif
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        let now = Date()
                        if dragStartLocation == nil {
                            dragStartLocation = value.startLocation
                            dragLastLocation = value.location
                            dragLastTime = now
                            dragVelocity = .zero
                            if let grabbed = engine.beginDrag(at: value.location) {
                                highlightedId = grabbed.recordId
                                inspectedPebble = grabbed
                            }
                        }
                        let dist = hypot(
                            value.location.x - (dragStartLocation?.x ?? value.location.x),
                            value.location.y - (dragStartLocation?.y ?? value.location.y)
                        )
                        if dist >= 6.0 {
                            isDraggingPebble = true
                        }
                        if let prevLoc = dragLastLocation, let prevTime = dragLastTime {
                            let dt = max(0.008, now.timeIntervalSince(prevTime))
                            dragVelocity = CGSize(
                                width: (value.location.x - prevLoc.x) / dt,
                                height: (value.location.y - prevLoc.y) / dt
                            )
                        }
                        if isDraggingPebble {
                            lastFrameDate = nil
                            engine.updateDrag(to: value.location, velocity: dragVelocity)
                        }
                        dragLastLocation = value.location
                        dragLastTime = now
                    }
                    .onEnded { value in
                        let wasDragging = isDraggingPebble
                        let vel = dragVelocity
                        dragStartLocation = nil
                        dragLastLocation = nil
                        dragLastTime = nil
                        isDraggingPebble = false
                        dragVelocity = .zero

                        if wasDragging {
                            lastFrameDate = nil
                            engine.endDrag(velocity: vel)
                            HolmSensoryEngine.shared.play(.tick)
                        } else {
                            engine.endDrag(velocity: .zero)
                            handleTap(at: value.location)
                        }
                    }
            )
        }
    }

    private func jarCanvas() -> some View {
        ZStack {
            Canvas { context, canvasSize in
                let path = makeJarPath(in: canvasSize, shape: jarShape)

                // Warm paper-toned glass vessel backdrop (zero muddy gray in light mode).
                context.fill(
                    path,
                    with: .linearGradient(
                        Gradient(colors: [
                            colorScheme == .dark ? Color.white.opacity(0.08) : theme.cardColor.opacity(0.95),
                            colorScheme == .dark ? Color.white.opacity(0.03) : theme.subtleColor.opacity(0.85),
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
        let baseColor = pebbleColor(for: body.tone, label: body.label, seed: body.recordId)
        let isFilteredOut = selectedHabitFilter != nil
            && body.label.trimmingCharacters(in: .whitespacesAndNewlines) != selectedHabitFilter
        let effectiveAlpha: Double = isFilteredOut ? 0.28 : 1.0
        let center = CGPoint(x: body.x, y: body.y)
        let r = CGFloat(body.radius)
        let rect = CGRect(x: center.x - r, y: center.y - r, width: r * 2, height: r * 2)
        let circle = Path(ellipseIn: rect)

        context.fill(
            circle,
            with: .radialGradient(
                Gradient(colors: [
                    baseColor.opacity(0.82 * effectiveAlpha),
                    baseColor.opacity(effectiveAlpha),
                ]),
                center: CGPoint(x: center.x - r * 0.28, y: center.y - r * 0.28),
                startRadius: 1,
                endRadius: r * 1.1
            )
        )

        let isSelected = highlightedId == body.recordId || engine.grabbedRecordId == body.recordId
        context.stroke(
            circle,
            with: .color(isSelected ? .white : Color.white.opacity(0.38 * effectiveAlpha)),
            lineWidth: isSelected ? 2.6 : 1.0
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

    private func pebbleColor(for tone: SemanticTone, label: String, seed: String) -> Color {
        if theme.isMonochrome {
            return theme.textPrimaryColor
        }
        let trimmedLabel = label.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedLabel.isEmpty {
            let idx = PebblePhysicsEngine.habitColorIndex(for: trimmedLabel, paletteCount: Self.mineralJadePalette.count)
            return Self.mineralJadePalette[idx]
        }
        if tone != .neutral {
            return DesignTokens.toneColor(tone, theme: theme)
        }
        let idx = Int(PebblePhysicsEngine.fnv1aHash(seed) % UInt64(Self.mineralJadePalette.count))
        return Self.mineralJadePalette[idx]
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
        inspectedPebble = body
        HolmSensoryEngine.shared.play(.tick)
        if let item = items.first(where: { $0.recordId == body.recordId }) {
            onPebbleTap?(item)
        }
    }

    private func triggerShake(ax: Double, ay: Double) {
        lastFrameDate = nil
        engine.applyShakeImpulse(ax: ax, ay: ay, strength: 1.0)
        HolmSensoryEngine.shared.play(.tick)
        onShake?()
    }

    private func startMotionIfNeeded() {
        #if os(iOS) && canImport(CoreMotion)
        guard shakeEnabled, !usesStaticMode, motionMonitor.isAvailable else { return }
        motionMonitor.start { ax, ay in
            triggerShake(ax: ax, ay: ay)
        }
        #endif
    }

    /// Pure VoiceOver summary text suitable for both live and reduced-motion static states.
    public static func accessibilitySummary(
        count: Int,
        overflowCount: Int,
        isStatic: Bool,
        isEnglish: Bool
    ) -> String {
        if isEnglish {
            let base: String
            if overflowCount > 0 {
                base = "\(count) pebbles shown, plus \(overflowCount) more"
            } else {
                base = "\(count) pebble\(count == 1 ? "" : "s")"
            }
            return isStatic ? "\(base), settled static layout" : base
        } else {
            let base: String
            if overflowCount > 0 {
                base = "显示 \(count) 颗彩珠，另有 \(overflowCount) 条"
            } else {
                base = "共 \(count) 颗彩珠"
            }
            return isStatic ? "\(base)，静止排布" : base
        }
    }

    private var accessibilitySummary: String {
        Self.accessibilitySummary(
            count: engine.bodies.count,
            overflowCount: engine.overflowCount,
            isStatic: usesStaticMode || engine.isSleeping,
            isEnglish: HolmKitL10n.isEnglish()
        )
    }
}

private struct HolmAiPebbleJarReduceMotionOverrideKey: EnvironmentKey {
    static let defaultValue: Bool? = nil
}

extension EnvironmentValues {
    /// Item 100 test seam: force the PebbleJar animated/static mode regardless of the system
    /// Reduce Motion setting. `nil` (default) honors `accessibilityReduceMotion`.
    var holmPebbleJarReduceMotionOverride: Bool? {
        get { self[HolmAiPebbleJarReduceMotionOverrideKey.self] }
        set { self[HolmAiPebbleJarReduceMotionOverrideKey.self] = newValue }
    }
}

extension View {
    /// Hosted-test seam to deterministically force PebbleJar animation mode (`false`) or static
    /// mode (`true`).
    func holmPebbleJarReduceMotion(_ override: Bool) -> some View {
        environment(\.holmPebbleJarReduceMotionOverride, override)
    }
}
