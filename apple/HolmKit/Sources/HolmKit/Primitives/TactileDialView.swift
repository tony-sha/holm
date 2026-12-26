import SwiftUI
#if canImport(AppKit)
import AppKit
#endif

// MARK: - Pure Numeric Helpers (mirrors crates/holm-runtime/src/primitives_tactile.rs)

/// Deterministic step-quantization & formatting helpers for `HolmTactileDialView`.
public enum TactileDialMath {
    public static let maxDecimals = 10
    public static let fallbackStep = 1.0

    /// Returns the number of significant decimal places in a finite floating-point number.
    public static func decimalPlaces(for value: Double) -> Int {
        guard value.isFinite, value != 0 else { return 0 }
        let s = String(abs(value))
        let mantissa: Substring
        let exponent: Int
        if let eIdx = s.firstIndex(where: { $0 == "e" || $0 == "E" }) {
            mantissa = s[..<eIdx]
            exponent = Int(s[s.index(after: eIdx)...]) ?? 0
        } else {
            mantissa = Substring(s)
            exponent = 0
        }
        let fracLen: Int
        if let dotIdx = mantissa.firstIndex(of: ".") {
            var frac = mantissa[mantissa.index(after: dotIdx)...]
            while frac.last == "0" {
                frac = frac.dropLast()
            }
            fracLen = frac.count
        } else {
            fracLen = 0
        }
        return max(0, min(maxDecimals, fracLen - exponent))
    }

    public static func precision(min: Double, max: Double, step: Double) -> Int {
        Swift.min(
            maxDecimals,
            Swift.max(
                decimalPlaces(for: step),
                Swift.max(decimalPlaces(for: min), decimalPlaces(for: max))
            )
        )
    }

    public static func sanitizeBounds(min: Double, max: Double, step: Double) -> (min: Double, max: Double, step: Double) {
        let safeMin = min.isFinite ? min : 0.0
        let safeMax = (max.isFinite && max >= safeMin) ? max : safeMin
        let safeStep = (step.isFinite && step > 0.0) ? step : fallbackStep
        return (safeMin, safeMax, safeStep)
    }

    public static func roundToDecimals(_ value: Double, decimals: Int) -> Double {
        guard value.isFinite else { return 0.0 }
        let factor = pow(10.0, Double(Swift.max(0, Swift.min(maxDecimals, decimals))))
        let rounded = (value * factor).rounded() / factor
        if rounded == 0.0 || !rounded.isFinite {
            return 0.0
        }
        return rounded
    }

    /// Quantizes `raw` to exact `min + k * step`, clamps to `[min, max]`, and removes float tails.
    public static func quantize(_ raw: Double, min: Double, max: Double, step: Double) -> Double {
        let bounds = sanitizeBounds(min: min, max: max, step: step)
        let decimals = precision(min: bounds.min, max: bounds.max, step: bounds.step)
        guard raw.isFinite else {
            return roundToDecimals(bounds.min, decimals: decimals)
        }
        let clamped = Swift.min(bounds.max, Swift.max(bounds.min, raw))
        let index = ((clamped - bounds.min) / bounds.step).rounded()
        let snapped = bounds.min + index * bounds.step
        let bounded = Swift.min(bounds.max, Swift.max(bounds.min, snapped))
        let clean = roundToDecimals(bounded, decimals: decimals)
        let finalVal = Swift.min(bounds.max, Swift.max(bounds.min, clean))
        return finalVal == 0.0 ? 0.0 : finalVal
    }

    /// Steps `current` by `deltaSteps` ticks, cleanly quantized and clamped.
    public static func stepValue(
        from current: Double,
        deltaSteps: Int,
        min: Double,
        max: Double,
        step: Double
    ) -> Double {
        let bounds = sanitizeBounds(min: min, max: max, step: step)
        let base = quantize(current, min: bounds.min, max: bounds.max, step: bounds.step)
        let baseIndex = Int(((base - bounds.min) / bounds.step).rounded())
        let (nextIndex, overflow) = baseIndex.addingReportingOverflow(deltaSteps)
        let safeIndex = overflow ? (deltaSteps >= 0 ? Int.max : Int.min) : nextIndex
        let candidate = bounds.min + Double(safeIndex) * bounds.step
        return quantize(candidate, min: bounds.min, max: bounds.max, step: bounds.step)
    }

    public static func fraction(for value: Double, min: Double, max: Double) -> Double {
        guard value.isFinite, min.isFinite, max.isFinite, max > min else { return 0.0 }
        return Swift.min(1.0, Swift.max(0.0, (value - min) / (max - min)))
    }

    public static func format(_ value: Double, min: Double, max: Double, step: Double) -> String {
        let bounds = sanitizeBounds(min: min, max: max, step: step)
        let decimals = precision(min: bounds.min, max: bounds.max, step: bounds.step)
        let q = quantize(value, min: bounds.min, max: bounds.max, step: bounds.step)
        if decimals == 0 {
            return String(format: "%.0f", locale: Locale(identifier: "en_US_POSIX"), q)
        }
        return String(format: "%.\(decimals)f", locale: Locale(identifier: "en_US_POSIX"), q)
    }

    /// Formats a step/delta value without clamping it into `[min, max]` (Visual-P1-1).
    public static func formatPlain(_ value: Double) -> String {
        guard value.isFinite else { return "1" }
        let normalized = value == 0.0 ? 0.0 : value
        let decimals = decimalPlaces(for: normalized)
        if decimals == 0 {
            return String(format: "%.0f", locale: Locale(identifier: "en_US_POSIX"), normalized)
        }
        return String(format: "%.\(decimals)f", locale: Locale(identifier: "en_US_POSIX"), normalized)
    }

    /// Humanizes a bare `snake_case` field name if a static label is absent (INV-11).
    public static func humanizeBareField(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: "_")))
        guard !trimmed.isEmpty else { return "" }
        return trimmed
            .split(whereSeparator: { $0 == "_" || $0 == "-" })
            .map { part in
                let s = String(part)
                guard let first = s.first else { return "" }
                return first.uppercased() + s.dropFirst()
            }
            .joined(separator: " ")
    }

    public static func resolveLabel(
        _ label: String,
        field: String? = nil,
        stateKey: String? = nil,
        isEnglish: Bool = HolmKitL10n.isEnglish()
    ) -> String {
        let trimmed = label.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty { return trimmed }
        if let f = field {
            let h = humanizeBareField(f)
            if !h.isEmpty { return h }
        }
        if let k = stateKey {
            let h = humanizeBareField(k)
            if !h.isEmpty { return h }
        }
        return isEnglish ? "Value" : "数值调节"
    }
}

// MARK: - Props Model

/// Pure Swift props mirroring `FlatNodeKind::TactileDial`.
public struct TactileDialProps: Sendable, Equatable, Hashable, Codable {
    public let field: String?
    public let stateKey: String?
    public let label: String
    public let value: Double
    public let min: Double
    public let max: Double
    public let step: Double
    public let unit: String?
    public let tone: SemanticTone?

    public init(
        field: String? = nil,
        stateKey: String? = nil,
        label: String,
        value: Double,
        min: Double,
        max: Double,
        step: Double,
        unit: String? = nil,
        tone: SemanticTone? = nil
    ) {
        let bounds = TactileDialMath.sanitizeBounds(min: min, max: max, step: step)
        self.field = field?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
        self.stateKey = stateKey?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
        self.label = label
        self.min = bounds.min
        self.max = bounds.max
        self.step = bounds.step
        self.value = TactileDialMath.quantize(value, min: bounds.min, max: bounds.max, step: bounds.step)
        self.unit = unit?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
        self.tone = tone
    }

    public var resolvedLabel: String {
        TactileDialMath.resolveLabel(label, field: field, stateKey: stateKey)
    }

    public var formattedValue: String {
        TactileDialMath.format(value, min: min, max: max, step: step)
    }
}

private extension String {
    var nilIfEmpty: String? { isEmpty ? nil : self }
}

// MARK: - TactileDial View

/// Precision mechanical tick-wheel / ruler dial supporting:
/// - Horizontal drag with per-step haptic & optional micro-sound feedback
/// - macOS scroll wheel stepping
/// - Keyboard `←` / `→` stepping when focused
/// - Tap-to-edit inline numeric input
/// - Monospaced-digit readout preventing layout jitter
/// - 12-theme linkage + full Accessibility `adjustableAction` + `HolmReducedMotion`
public struct HolmTactileDialView: View {
    public let props: TactileDialProps
    public let accentColor: Color
    public let isPreviewMode: Bool
    public let externalValue: Double?
    public let irNodeId: String?
    public let renderContext: RenderContext?
    public let onChange: ((Double) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var currentValue: Double
    @State private var dragStartValue: Double?
    @State private var isEditingInline = false
    @State private var inlineText = ""
    @State private var bumpOffset: CGFloat = 0
    @FocusState private var isInlineFieldFocused: Bool

    private let totalTicks = 36

    public init(
        props: TactileDialProps,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        externalValue: Double? = nil,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onChange: ((Double) -> Void)? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.externalValue = externalValue
        self.irNodeId = irNodeId
        self.renderContext = renderContext
        self.onChange = onChange
        let initial = TactileDialMath.quantize(
            externalValue ?? props.value,
            min: props.min,
            max: props.max,
            step: props.step
        )
        self._currentValue = State(initialValue: initial)
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var usesCustomTheme: Bool { themeSpec != .default }

    private var effectiveTint: Color {
        if theme.isMonochrome {
            return theme.textPrimaryColor
        }
        if usesCustomTheme {
            return DesignTokens.toneColor(props.tone ?? .accent, theme: theme)
        }
        return DesignTokens.toneColor(props.tone ?? .accent, accent: accentColor)
    }

    private var isSquareStyle: Bool {
        themeSpec.style == .swissBrutal || themeSpec.style == .retroArcade || themeSpec.style == .blueprintArch
    }

    private var displayValueString: String {
        TactileDialMath.format(currentValue, min: props.min, max: props.max, step: props.step)
    }

    private var minString: String {
        TactileDialMath.format(props.min, min: props.min, max: props.max, step: props.step)
    }

    private var maxString: String {
        TactileDialMath.format(props.max, min: props.min, max: props.max, step: props.step)
    }

    private var progressFraction: Double {
        TactileDialMath.fraction(for: currentValue, min: props.min, max: props.max)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            headerRow
                .contentShape(Rectangle())
                .holmAiModifiableHeaderOnly(irNodeId: irNodeId, context: renderContext)
            tickTrack
            boundsRow
        }
        .padding(14)
        .holmThemedCard(theme: theme)
        .focusable(!isPreviewMode && !isEditingInline)
        .onKeyPress(.leftArrow) {
            guard !isPreviewMode, !isEditingInline else { return .ignored }
            step(by: -1)
            return .handled
        }
        .onKeyPress(.rightArrow) {
            guard !isPreviewMode, !isEditingInline else { return .ignored }
            step(by: 1)
            return .handled
        }
        .onChange(of: externalValue) { _, newValue in
            guard let newValue else { return }
            let quantized = TactileDialMath.quantize(newValue, min: props.min, max: props.max, step: props.step)
            if abs(quantized - currentValue) > 1e-12 {
                currentValue = quantized
            }
        }
        .onChange(of: props.value) { _, newValue in
            guard externalValue == nil else { return }
            let quantized = TactileDialMath.quantize(newValue, min: props.min, max: props.max, step: props.step)
            if abs(quantized - currentValue) > 1e-12 {
                currentValue = quantized
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(props.resolvedLabel)
        .accessibilityValue(
            props.unit.map { "\(displayValueString) \($0)" } ?? displayValueString
        )
        .accessibilityAdjustableAction { direction in
            guard !isPreviewMode else { return }
            switch direction {
            case .increment:
                step(by: 1)
            case .decrement:
                step(by: -1)
            @unknown default:
                break
            }
        }
    }

    private var headerRow: some View {
        HStack(alignment: .center, spacing: 8) {
            Text(props.resolvedLabel)
                .font(.system(.subheadline, design: theme.headingFontDesign, weight: .semibold))
                .foregroundStyle(theme.textPrimaryColor)
                .lineLimit(1)
                .holmAiHeaderLeadingCluster()

            Spacer(minLength: 8)

            HStack(alignment: .center, spacing: 8) {
                if isEditingInline {
                    inlineEditor
                } else {
                    Button {
                        guard !isPreviewMode else { return }
                        inlineText = displayValueString
                        isEditingInline = true
                        isInlineFieldFocused = true
                    } label: {
                        HStack(alignment: .firstTextBaseline, spacing: 3) {
                            Text(displayValueString)
                                .font(.system(size: 20, weight: .bold, design: .monospaced))
                                .monospacedDigit()
                                .foregroundStyle(effectiveTint)
                                .contentTransition(reduceMotion ? .identity : .numericText())
                            if let unit = props.unit {
                                Text(unit)
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(theme.textSecondaryColor)
                            }
                        }
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(
                            RoundedRectangle(cornerRadius: isSquareStyle ? 2 : 7, style: .continuous)
                                .fill(effectiveTint.opacity(0.10))
                        )
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("holm.tactileDial.value")
                    .disabled(isPreviewMode)
                    .help(HolmKitL10n.isEnglish() ? "Click to enter value" : "点击直接输入数值")
                }

                HStack(spacing: 4) {
                    stepButton(systemImage: "minus", delta: -1, enabled: currentValue > props.min + 1e-12)
                    stepButton(systemImage: "plus", delta: 1, enabled: currentValue < props.max - 1e-12)
                }
            }
            .holmAiHeaderTrailingCluster()
        }
    }

    private var inlineEditor: some View {
        HStack(spacing: 4) {
            TextField("", text: $inlineText)
                .font(.system(size: 16, weight: .semibold, design: .monospaced))
                .monospacedDigit()
                .multilineTextAlignment(.trailing)
                .textFieldStyle(.roundedBorder)
                .frame(width: 82)
                .focused($isInlineFieldFocused)
                .onSubmit { commitInlineEdit() }
                .onKeyPress(.escape) {
                    isEditingInline = false
                    return .handled
                }
            Button(HolmKitL10n.isEnglish() ? "OK" : "确定") {
                commitInlineEdit()
            }
            .buttonStyle(.borderedProminent)
            .tint(effectiveTint)
            .controlSize(.small)
        }
    }

    private func stepButton(systemImage: String, delta: Int, enabled: Bool) -> some View {
        Button {
            guard !isPreviewMode else { return }
            step(by: delta)
        } label: {
            Image(systemName: systemImage)
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(enabled ? theme.textPrimaryColor : theme.textTertiaryColor)
                .frame(width: 26, height: 26)
                .background(
                    RoundedRectangle(cornerRadius: isSquareStyle ? 2 : 7, style: .continuous)
                        .fill(theme.subtleColor)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: isSquareStyle ? 2 : 7, style: .continuous)
                        .strokeBorder(theme.borderColor, lineWidth: max(0.5, min(theme.borderWidth, 1.5)))
                )
        }
        .buttonStyle(.plain)
        .disabled(isPreviewMode || !enabled)
        .accessibilityIdentifier(delta > 0 ? "holm.tactileDial.stepPlus" : "holm.tactileDial.stepMinus")
        .accessibilityLabel(
            delta > 0
                ? (HolmKitL10n.isEnglish() ? "Increase" : "增加")
                : (HolmKitL10n.isEnglish() ? "Decrease" : "减少")
        )
    }

    private var tickTrack: some View {
        GeometryReader { geo in
            let width = max(1, geo.size.width)
            let height = max(1, geo.size.height)
            ZStack {
                RoundedRectangle(cornerRadius: isSquareStyle ? 2 : 10, style: .continuous)
                    .fill(theme.subtleColor)
                    .overlay(
                        RoundedRectangle(cornerRadius: isSquareStyle ? 2 : 10, style: .continuous)
                            .strokeBorder(theme.borderColor, lineWidth: max(0.5, min(theme.borderWidth, 1.25)))
                    )

                Canvas { context, size in
                    let padX: CGFloat = 10
                    let usable = max(1, size.width - padX * 2)
                    let activeX = padX + usable * CGFloat(progressFraction)
                    let centerY = size.height * 0.56

                    // Precision graduated ruler ticks.
                    for i in 0...totalTicks {
                        let t = CGFloat(i) / CGFloat(totalTicks)
                        let x = padX + usable * t
                        let isMajor = i.isMultiple(of: 6)
                        let isMedium = i.isMultiple(of: 3)
                        let tickHeight: CGFloat = isMajor ? 18 : (isMedium ? 12 : 7)
                        let isActive = x <= activeX + 0.5

                        var path = Path()
                        path.move(to: CGPoint(x: x, y: centerY - tickHeight * 0.5))
                        path.addLine(to: CGPoint(x: x, y: centerY + tickHeight * 0.5))

                        let color: Color = isActive
                            ? effectiveTint.opacity(isMajor ? 1.0 : 0.72)
                            : theme.textTertiaryColor.opacity(isMajor ? 0.58 : 0.32)
                        context.stroke(
                            path,
                            with: .color(color),
                            lineWidth: isMajor ? 2.0 : 1.1
                        )
                    }

                    // Active tactile indicator needle.
                    let needleW: CGFloat = isSquareStyle ? 4 : 3.5
                    let needleRect = CGRect(
                        x: activeX - needleW * 0.5,
                        y: 6,
                        width: needleW,
                        height: max(10, size.height - 12)
                    )
                    let needleShape = RoundedRectangle(cornerRadius: isSquareStyle ? 0 : 2)
                        .path(in: needleRect)
                    context.fill(needleShape, with: .color(effectiveTint))

                    // Tactile pointer cap.
                    let capSize: CGFloat = isSquareStyle ? 8 : 9
                    let capRect = CGRect(
                        x: activeX - capSize * 0.5,
                        y: 3,
                        width: capSize,
                        height: capSize
                    )
                    let capPath = isSquareStyle
                        ? Path(capRect)
                        : Circle().path(in: capRect)
                    context.fill(capPath, with: .color(effectiveTint))
                    context.stroke(capPath, with: .color(theme.cardColor), lineWidth: 1.5)
                }
                .offset(x: bumpOffset)

                #if os(macOS)
                DialScrollWheelOverlay { delta in
                    guard !isPreviewMode else { return }
                    step(by: delta)
                }
                #endif
            }
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { gesture in
                        guard !isPreviewMode, !isEditingInline else { return }
                        if dragStartValue == nil {
                            dragStartValue = currentValue
                        }
                        let padX: CGFloat = 10
                        let usable = max(1, width - padX * 2)
                        let clampedX = Swift.min(usable, Swift.max(0, gesture.location.x - padX))
                        let ratio = Double(clampedX / usable)
                        let raw = props.min + ratio * (props.max - props.min)
                        applyValue(raw, triggerBoundary: true)
                    }
                    .onEnded { _ in
                        dragStartValue = nil
                    }
            )
            .frame(width: width, height: height)
        }
        .frame(height: 44)
    }

    private var boundsRow: some View {
        HStack {
            Text(minString)
            Spacer()
            if let unit = props.unit {
                Text("\(HolmKitL10n.isEnglish() ? "Step" : "步进") \(TactileDialMath.formatPlain(props.step)) \(unit)")
            } else {
                Text("\(HolmKitL10n.isEnglish() ? "Step" : "步进") \(TactileDialMath.formatPlain(props.step))")
            }
            Spacer()
            Text(maxString)
        }
        .font(.system(size: 10, weight: .medium, design: .monospaced))
        .monospacedDigit()
        .foregroundStyle(theme.textSecondaryColor)
    }

    private func step(by deltaSteps: Int) {
        let next = TactileDialMath.stepValue(
            from: currentValue,
            deltaSteps: deltaSteps,
            min: props.min,
            max: props.max,
            step: props.step
        )
        if abs(next - currentValue) < 1e-12 {
            HolmSensoryEngine.shared.play(.boundary)
            triggerBoundaryBump(direction: deltaSteps >= 0 ? 1 : -1)
            return
        }
        commit(next)
    }

    private func applyValue(_ raw: Double, triggerBoundary: Bool) {
        let next = TactileDialMath.quantize(raw, min: props.min, max: props.max, step: props.step)
        if abs(next - currentValue) < 1e-12 {
            if triggerBoundary && (raw < props.min - 1e-9 || raw > props.max + 1e-9) {
                HolmSensoryEngine.shared.play(.boundary)
            }
            return
        }
        commit(next)
    }

    private func commit(_ next: Double) {
        let anim = HolmReducedMotion.animation(
            .spring(response: 0.22, dampingFraction: 0.78),
            reduceMotion: reduceMotion
        )
        if let anim {
            withAnimation(anim) {
                currentValue = next
            }
        } else {
            currentValue = next
        }
        HolmSensoryEngine.shared.play(.tick)
        onChange?(next)
    }

    private func commitInlineEdit() {
        let cleaned = inlineText.trimmingCharacters(in: .whitespacesAndNewlines)
        if let parsed = Double(cleaned), parsed.isFinite {
            applyValue(parsed, triggerBoundary: true)
        }
        isEditingInline = false
    }

    private func triggerBoundaryBump(direction: CGFloat) {
        guard !reduceMotion else { return }
        withAnimation(.easeOut(duration: 0.06)) {
            bumpOffset = direction * 3.5
        }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(65))
            withAnimation(.spring(response: 0.24, dampingFraction: 0.6)) {
                bumpOffset = 0
            }
        }
    }
}

#if os(macOS)
/// Transparent AppKit overlay capturing discrete scroll wheel ticks for `HolmTactileDialView`.
private struct DialScrollWheelOverlay: NSViewRepresentable {
    let onStep: (Int) -> Void

    func makeNSView(context: Context) -> ScrollWheelCatcherView {
        let view = ScrollWheelCatcherView()
        view.onStep = onStep
        return view
    }

    func updateNSView(_ nsView: ScrollWheelCatcherView, context: Context) {
        nsView.onStep = onStep
    }

    final class ScrollWheelCatcherView: NSView {
        var onStep: ((Int) -> Void)?
        private var accumulator: CGFloat = 0

        override func scrollWheel(with event: NSEvent) {
            let delta = abs(event.scrollingDeltaX) > abs(event.scrollingDeltaY)
                ? -event.scrollingDeltaX
                : event.scrollingDeltaY
            accumulator += delta
            let threshold: CGFloat = event.hasPreciseScrollingDeltas ? 14 : 0.5
            while accumulator >= threshold {
                accumulator -= threshold
                onStep?(1)
            }
            while accumulator <= -threshold {
                accumulator += threshold
                onStep?(-1)
            }
        }
    }
}
#endif
