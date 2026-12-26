import Observation
import SwiftUI

// MARK: - Ephemeral Cross-Filter Store (0 SQLite Writes, 0 oplog Pollution)

/// Pure in-memory transient Cross-Filter store shared down the `ArenaRootView` subtree via SwiftUI Environment.
/// Never writes to SQLite, `oplog`, or `UserDefaults`.
@Observable
@MainActor
public final class HolmCrossFilterStore {
    public private(set) var activeValues: [String: String] = [:]

    public init() {}

    public func value(for channel: String) -> String? {
        activeValues[channel]
    }

    /// Sets `channel` to `value`, or clears it if the same value is tapped again (re-tap to reset).
    public func toggle(channel: String, value: String) {
        guard !channel.isEmpty else { return }
        if activeValues[channel] == value {
            activeValues.removeValue(forKey: channel)
        } else {
            activeValues[channel] = value
        }
    }

    public func clear(channel: String) {
        activeValues.removeValue(forKey: channel)
    }

    public func clearAll() {
        activeValues.removeAll()
    }

    public var isEmpty: Bool {
        activeValues.isEmpty
    }
}

private struct HolmCrossFilterStoreKey: EnvironmentKey {
    static let defaultValue: HolmCrossFilterStore? = nil
}

public extension EnvironmentValues {
    var holmCrossFilterStore: HolmCrossFilterStore? {
        get { self[HolmCrossFilterStoreKey.self] }
        set { self[HolmCrossFilterStoreKey.self] = newValue }
    }
}

/// Top pill bar shown whenever one or more ephemeral Cross-Filter channels are active.
public struct HolmCrossFilterBannerView: View {
    public let store: HolmCrossFilterStore
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(store: HolmCrossFilterStore) {
        self.store = store
    }

    public var body: some View {
        if !store.activeValues.isEmpty {
            let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
            let isEnglish = HolmKitL10n.isEnglish()
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: DesignTokens.Spacing.xs) {
                    ForEach(store.activeValues.keys.sorted(), id: \.self) { channel in
                        if let val = store.activeValues[channel] {
                            Button {
                                store.clear(channel: channel)
                            } label: {
                                HStack(spacing: 5) {
                                    Image(systemName: "line.3.horizontal.decrease.circle.fill")
                                        .font(.caption2)
                                    Text(isEnglish ? "Filtered: \(val)" : "已筛选：\(val)")
                                        .font(.system(.caption, design: theme.bodyFontDesign, weight: .medium))
                                    Image(systemName: "xmark")
                                        .font(.caption2.weight(.bold))
                                }
                                .foregroundStyle(theme.accentForegroundColor)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 5)
                                .background(theme.accentColor, in: Capsule())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(isEnglish ? "Clear filter \(val)" : "清除筛选 \(val)")
                            .accessibilityHint(isEnglish ? "Removes this filter from the view" : "点击移除此筛选条件")
                        }
                    }

                    if store.activeValues.count > 1 {
                        Button(isEnglish ? "Reset all" : "全部复位") {
                            store.clearAll()
                        }
                        .font(.system(.caption, design: theme.bodyFontDesign))
                        .foregroundStyle(theme.textSecondaryColor)
                        .buttonStyle(.plain)
                        .accessibilityLabel(isEnglish ? "Reset all filters" : "重置全部筛选")
                        .accessibilityHint(isEnglish ? "Clears all active chart filters" : "清除当前全部图表筛选条件")
                    }
                }
                .padding(.vertical, 2)
                .accessibilityElement(children: .contain)
                .accessibilityLabel(isEnglish ? "Active filters" : "当前筛选条件")
            }
        }
    }
}

// MARK: - Pure SwiftUI Canvas VisualPlot (7 marks + reference lines + band + annotations + cross-filter)

public struct HolmVisualPlotAnnotation: Sendable, Equatable {
    public let index: Int
    public let label: String
    public let tone: SemanticTone
}

/// Pure SwiftUI `Canvas` implementation of IR v1.0 `VisualPlot` (zero WebView, zero external chart library).
public struct HolmVisualPlotView: View {
    public let props: VisualPlotProps
    public let crossFilter: CrossFilterSpec?
    public let irNodeId: String?
    public let renderContext: RenderContext?
    public let onSelectPoint: (@MainActor (_ index: Int, _ point: ChartPoint) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.holmCrossFilterStore) private var crossFilterStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var selectedIndex: Int?
    @State private var scrubbedIndex: Int?

    public static let minimumAxisTouchTargetSize: CGFloat = 44.0

    public init(
        props: VisualPlotProps,
        crossFilter: CrossFilterSpec? = nil,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onSelectPoint: (@MainActor (_ index: Int, _ point: ChartPoint) -> Void)? = nil
    ) {
        self.props = props
        self.crossFilter = crossFilter
        self.irNodeId = irNodeId
        self.renderContext = renderContext
        self.onSelectPoint = onSelectPoint
    }

    private var activeChannel: String? {
        if case let .source(channel, _) = crossFilter { return channel }
        return props.crossFilterKey
    }

    /// Computes deterministic annotations (`Peak`, `Trough`, `Anomaly` safely skipped when `< 4` samples, `PointIndex`).
    public static func resolveAnnotations(
        points: [ChartPoint],
        specs: [PlotAnnotation]
    ) -> [HolmVisualPlotAnnotation] {
        guard !points.isEmpty else { return [] }
        let finite = points.enumerated().compactMap { idx, pt in
            pt.y.isFinite ? (idx, pt.y) : nil
        }
        var out: [HolmVisualPlotAnnotation] = []
        for spec in specs {
            switch spec {
            case let .peak(label, tone):
                if let maxItem = finite.max(by: { $0.1 < $1.1 }) {
                    out.append(.init(index: maxItem.0, label: label ?? "峰值", tone: tone ?? .accent))
                }
            case let .trough(label, tone):
                if let minItem = finite.min(by: { $0.1 < $1.1 }) {
                    out.append(.init(index: minItem.0, label: label ?? "谷值", tone: tone ?? .neutral))
                }
            case let .anomaly(zThreshold, label, tone):
                // Guard: fewer than 4 finite samples never flags anomalies (prevents NaN / noise).
                guard finite.count >= 4 else { continue }
                let mean = finite.reduce(0.0) { $0 + $1.1 } / Double(finite.count)
                let variance = finite.reduce(0.0) { $0 + ($1.1 - mean) * ($1.1 - mean) } / Double(finite.count)
                let stdDev = variance.squareRoot()
                guard stdDev.isFinite, stdDev > 1e-9 else { continue }
                let thresh = max(zThreshold ?? 2.0, 0.5)
                for (idx, value) in finite where abs((value - mean) / stdDev) >= thresh {
                    out.append(.init(index: idx, label: label ?? "异常", tone: tone ?? .critical))
                }
            case let .pointIndex(index, label, tone):
                if points.indices.contains(index) {
                    out.append(.init(index: index, label: label, tone: tone ?? .accent))
                }
            }
        }
        return out
    }

    /// Deterministic VoiceOver summary covering data point count, band range, and reference lines.
    public static func accessibilitySummary(props: VisualPlotProps, isEnglish: Bool) -> String {
        guard !props.points.isEmpty else {
            return isEnglish ? "No chart data available" : "暂无图表数据"
        }
        var parts: [String] = []
        let count = props.points.count
        parts.append(isEnglish ? "\(count) data point\(count == 1 ? "" : "s")" : "共 \(count) 个数据点")

        let validBands = props.bandRanges.filter { $0.low.isFinite && $0.high.isFinite && $0.low <= $0.high }
        if let minLow = validBands.map(\.low).min(), let maxHigh = validBands.map(\.high).max() {
            let lowText = formatNumber(minLow)
            let highText = formatNumber(maxHigh)
            parts.append(isEnglish ? "safe band \(lowText) to \(highText)" : "警戒带范围 \(lowText) 至 \(highText)")
        }

        let validRefs = props.referenceLines.filter { $0.value.isFinite }
        if !validRefs.isEmpty {
            let refDescriptions = validRefs.map { ref in
                let valText = formatNumber(ref.value)
                if let label = ref.label, !label.isEmpty {
                    return isEnglish ? "\(label) \(valText)" : "\(label) \(valText)"
                }
                return valText
            }
            let joined = refDescriptions.joined(separator: isEnglish ? ", " : "、")
            parts.append(isEnglish ? "target line \(joined)" : "参考线 \(joined)")
        }

        return parts.joined(separator: isEnglish ? ", " : "，")
    }

    public static func accessibilityPointLabel(point: ChartPoint, isEnglish: Bool) -> String {
        let name = (point.label?.isEmpty == false ? point.label : nil) ?? point.x
        let value = formatNumber(point.y)
        return isEnglish ? "\(name), value \(value)" : "\(name)，数值 \(value)"
    }

    private static func formatNumber(_ value: Double) -> String {
        guard value.isFinite else { return "—" }
        if value == value.rounded() {
            return String(Int(value.rounded()))
        }
        return String(format: "%.1f", value)
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let primaryColor = usesCustomTheme
            ? DesignTokens.toneColor(props.tone ?? .accent, theme: theme)
            : DesignTokens.toneColor(props.tone ?? .accent, accent: theme.accentColor)
        let annotations = Self.resolveAnnotations(points: props.points, specs: props.annotations)
        let activeFilterValue = activeChannel.flatMap { crossFilterStore?.value(for: $0) }
        let isEnglish = HolmKitL10n.isEnglish()
        let plotTitle = (props.title?.isEmpty == false ? props.title! : nil)
            ?? (isEnglish ? "Chart" : "数据图表")
        let summaryText = Self.accessibilitySummary(props: props, isEnglish: isEnglish)

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack {
                if let title = props.title, !title.isEmpty {
                    Text(title)
                        .font(.system(.subheadline, design: theme.headingFontDesign, weight: .semibold))
                        .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                        .accessibilityAddTraits(.isHeader)
                        .holmAiHeaderLeadingCluster()
                }
                Spacer()
                if let yLabel = props.yLabel, !yLabel.isEmpty {
                    Text(yLabel)
                        .font(.system(.caption2, design: theme.bodyFontDesign))
                        .foregroundStyle(usesCustomTheme ? theme.textTertiaryColor : .secondary)
                        .holmAiHeaderTrailingCluster()
                }
            }
            .contentShape(Rectangle())
            .holmAiModifiableHeaderOnly(irNodeId: irNodeId, context: renderContext)
            .accessibilityElement(children: .combine)

            if props.points.isEmpty {
                Text(isEnglish ? "No plot data" : "暂无图表数据")
                    .font(.system(.footnote, design: theme.bodyFontDesign))
                    .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                    .frame(maxWidth: .infinity, minHeight: 120)
                    .accessibilityLabel(plotTitle)
                    .accessibilityValue(summaryText)
            } else {
                let activeScrubIdx = scrubbedIndex ?? selectedIndex
                if let activeScrubIdx, props.points.indices.contains(activeScrubIdx) {
                    scrubberReadoutBar(
                        point: props.points[activeScrubIdx],
                        theme: theme,
                        primaryColor: primaryColor,
                        isEnglish: isEnglish
                    )
                }

                GeometryReader { geo in
                    let plotSize = geo.size
                    Canvas { ctx, size in
                        drawPlot(
                            in: &ctx,
                            size: size,
                            theme: theme,
                            primaryColor: primaryColor,
                            annotations: annotations,
                            activeFilterValue: activeFilterValue,
                            cursorIndex: activeScrubIdx
                        )
                    }
                    .contentShape(Rectangle())
                    .gesture(
                        DragGesture(minimumDistance: 0)
                            .onChanged { drag in
                                handleScrub(at: drag.location, size: plotSize)
                            }
                            .onEnded { drag in
                                let moved = hypot(drag.translation.width, drag.translation.height)
                                if moved < 6 {
                                    handleTap(at: drag.location, size: plotSize)
                                } else if let idx = scrubbedIndex {
                                    selectedIndex = idx
                                }
                                scrubbedIndex = nil
                            }
                    )
                }
                .frame(height: props.resolvedMark == .arc ? 200 : 190)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(plotTitle)
                .accessibilityValue(
                    activeScrubIdx.flatMap { idx -> String? in
                        guard props.points.indices.contains(idx) else { return nil }
                        return Self.accessibilityPointLabel(point: props.points[idx], isEnglish: isEnglish) + ", " + summaryText
                    } ?? summaryText
                )
                .accessibilityHint(
                    activeChannel != nil
                        ? (isEnglish ? "Drag along chart or swipe up and down to inspect points and filter records" : "拖动游标或上下轻扫查看各时刻数值，并可筛选关联记录")
                        : (isEnglish ? "Drag along chart or swipe up and down to inspect recorded values" : "拖动游标或上下轻扫查看各时刻数值与参考线对比")
                )
                .accessibilityAdjustableAction { direction in
                    guard !props.points.isEmpty else { return }
                    let current = selectedIndex ?? -1
                    switch direction {
                    case .increment:
                        let next = min(props.points.count - 1, current + 1)
                        emitSelection(index: next, toggleOffIfSame: false)
                    case .decrement:
                        let prev = max(0, current - 1)
                        emitSelection(index: prev, toggleOffIfSame: false)
                    @unknown default:
                        break
                    }
                }

                if props.resolvedMark != .arc {
                    let count = props.points.count
                    let maxLabels = 9
                    let strideStep = count > maxLabels ? Int((Double(count) / Double(maxLabels)).rounded(.up)) : 1
                    let sampledIndices = (0..<count).filter { idx in
                        idx == 0 || idx == count - 1 || idx % strideStep == 0
                    }
                    GeometryReader { axisGeo in
                        let padLeading: CGFloat = 14
                        let padTrailing: CGFloat = 14
                        let plotW = max(1, axisGeo.size.width - padLeading - padTrailing)
                        ZStack(alignment: .topLeading) {
                            ForEach(sampledIndices, id: \.self) { idx in
                                let pt = props.points[idx]
                                let rawX: CGFloat = count == 1
                                    ? padLeading + plotW / 2
                                    : padLeading + plotW * CGFloat(idx) / CGFloat(count - 1)
                                let clampedX = min(max(rawX, 24), max(24, axisGeo.size.width - 24))
                                let isFiltered = activeFilterValue == pt.x || activeFilterValue == pt.label || selectedIndex == idx || scrubbedIndex == idx
                                Button {
                                    emitSelection(index: idx)
                                } label: {
                                    Text(shortLabel(pt.x))
                                        .font(.system(size: 11, weight: isFiltered ? .bold : .regular, design: theme.bodyFontDesign))
                                        .foregroundStyle(isFiltered ? primaryColor : theme.textSecondaryColor)
                                        .lineLimit(1)
                                        .padding(.horizontal, 4)
                                        .frame(minWidth: Self.minimumAxisTouchTargetSize, minHeight: Self.minimumAxisTouchTargetSize)
                                        .background(
                                            isFiltered ? primaryColor.opacity(0.12) : Color.clear,
                                            in: RoundedRectangle(cornerRadius: theme.radiusSM)
                                        )
                                        .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                .position(x: clampedX, y: Self.minimumAxisTouchTargetSize / 2)
                                .accessibilityLabel(Self.accessibilityPointLabel(point: pt, isEnglish: isEnglish))
                                .accessibilityValue(
                                    isFiltered
                                        ? (isEnglish ? "Selected" : "已选中")
                                        : (isEnglish ? "Not selected" : "未选中")
                                )
                                .accessibilityHint(
                                    activeChannel != nil
                                        ? (isEnglish ? "Double tap to toggle filter for this data point" : "轻点以按此数据点筛选或取消筛选")
                                        : (isEnglish ? "Double tap to inspect this data point" : "轻点以选中查看此数据点")
                                )
                                .accessibilityAddTraits(isFiltered ? [.isSelected] : [])
                            }
                        }
                    }
                    .frame(height: Self.minimumAxisTouchTargetSize)
                    .accessibilityElement(children: .contain)
                }
            }
        }
        .padding(usesCustomTheme ? theme.cardPadding : DesignTokens.Spacing.md)
        .modifier(VisualPlotCardModifier(theme: theme, usesCustomTheme: usesCustomTheme))
        .accessibilityElement(children: .contain)
        .holmMotionAnimation(.easeOut(duration: 0.18), value: selectedIndex)
    }

    private func scrubberReadoutBar(
        point: ChartPoint,
        theme: HolmResolvedTheme,
        primaryColor: Color,
        isEnglish: Bool
    ) -> some View {
        let name = (point.label?.isEmpty == false ? point.label! : point.x)
        let valText = Self.formatNumber(point.y)
        let unitText = (props.yLabel?.isEmpty == false ? " \(props.yLabel!)" : "")
        let refStatus: (text: String, color: Color)? = {
            guard let ref = props.referenceLines.first(where: { $0.value.isFinite }) else { return nil }
            let refLabel = ref.label ?? Self.formatNumber(ref.value)
            let isBelow = point.y <= ref.value
            let toneColor = DesignTokens.toneColor(isBelow ? .positive : .warning, theme: theme)
            let statusText: String
            if isEnglish {
                statusText = isBelow ? "≤ \(refLabel)" : "> \(refLabel)"
            } else {
                statusText = isBelow ? "低于 \(refLabel)" : "高于 \(refLabel)"
            }
            return (statusText, toneColor)
        }()

        return HStack(spacing: 8) {
            Text(name)
                .font(.system(.caption, design: .monospaced, weight: .semibold))
                .foregroundStyle(theme.textPrimaryColor)
            Text("\(valText)\(unitText)")
                .font(.system(.caption, design: .monospaced, weight: .bold).monospacedDigit())
                .foregroundStyle(primaryColor)
            if let refStatus {
                Text(refStatus.text)
                    .font(.system(.caption2, design: theme.bodyFontDesign, weight: .medium))
                    .foregroundStyle(refStatus.color)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(refStatus.color.opacity(0.12), in: Capsule())
            }
            Spacer(minLength: 4)
            Button {
                selectedIndex = nil
                scrubbedIndex = nil
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(.caption2)
                    .foregroundStyle(theme.textTertiaryColor)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isEnglish ? "Clear cursor" : "关闭游标读数")
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(theme.subtleColor, in: RoundedRectangle(cornerRadius: theme.radiusSM))
        .overlay(RoundedRectangle(cornerRadius: theme.radiusSM).strokeBorder(theme.borderColor, lineWidth: 0.8))
    }

    private func nearestPointIndex(at location: CGPoint, size: CGSize) -> Int? {
        guard !props.points.isEmpty else { return nil }
        let padLeft: CGFloat = 14
        let padRight: CGFloat = 14
        let innerW = max(1, size.width - padLeft - padRight)
        let normX = min(max((location.x - padLeft) / innerW, 0), 1)
        let idx = min(props.points.count - 1, max(0, Int((normX * CGFloat(props.points.count - 1)).rounded())))
        return idx
    }

    private func handleScrub(at location: CGPoint, size: CGSize) {
        guard props.resolvedMark != .arc, let idx = nearestPointIndex(at: location, size: size) else { return }
        if scrubbedIndex != idx {
            scrubbedIndex = idx
            HolmSensoryEngine.shared.play(.tick)
        }
    }

    private func handleTap(at location: CGPoint, size: CGSize) {
        guard !props.points.isEmpty else { return }
        if props.resolvedMark == .arc {
            let center = CGPoint(x: size.width / 2, y: size.height / 2)
            let dx = Double(location.x - center.x)
            let dy = Double(location.y - center.y)
            var angle = atan2(dy, dx) + Double.pi / 2
            if angle < 0 { angle += Double.pi * 2 }
            let positives = props.points.enumerated().filter { $0.element.y.isFinite && $0.element.y > 0 }
            let total = positives.reduce(0.0) { $0 + $1.element.y }
            guard total > 0 else { return }
            var accum = 0.0
            for (idx, pt) in positives {
                accum += (pt.y / total) * Double.pi * 2
                if angle <= accum {
                    emitSelection(index: idx)
                    return
                }
            }
            return
        }
        if let idx = nearestPointIndex(at: location, size: size) {
            emitSelection(index: idx)
        }
    }

    private func emitSelection(index: Int, toggleOffIfSame: Bool = true) {
        guard props.points.indices.contains(index) else { return }
        let pt = props.points[index]
        HolmReducedMotion.perform(.snappy(duration: 0.18), reduceMotion: reduceMotion) {
            selectedIndex = (toggleOffIfSame && selectedIndex == index) ? nil : index
        }
        HolmSensoryEngine.shared.play(.tick)
        if let channel = activeChannel {
            let value = (pt.label?.isEmpty == false ? pt.label : nil) ?? pt.x
            crossFilterStore?.toggle(channel: channel, value: value)
        }
        onSelectPoint?(index, pt)
    }

    private func shortLabel(_ raw: String) -> String {
        if raw.count == 10, raw.dropFirst(4).first == "-", raw.dropFirst(7).first == "-" {
            return String(raw.dropFirst(5))
        }
        return raw.count > 6 ? String(raw.prefix(6)) : raw
    }

    private func drawPlot(
        in ctx: inout GraphicsContext,
        size: CGSize,
        theme: HolmResolvedTheme,
        primaryColor: Color,
        annotations: [HolmVisualPlotAnnotation],
        activeFilterValue: String?,
        cursorIndex: Int?
    ) {
        let mark = props.resolvedMark
        if mark == .arc {
            drawArcPlot(in: &ctx, size: size, theme: theme, activeFilterValue: activeFilterValue)
            return
        }

        let pad = EdgeInsets(top: 18, leading: 14, bottom: 14, trailing: 14)
        let w = max(1, size.width - pad.leading - pad.trailing)
        let h = max(1, size.height - pad.top - pad.bottom)

        let yCandidates = props.points.compactMap { $0.y.isFinite ? $0.y : nil }
            + props.referenceLines.compactMap { $0.value.isFinite ? $0.value : nil }
            + props.bandRanges.flatMap { [$0.low, $0.high].filter(\.isFinite) }

        let rawMin = min(0, yCandidates.min() ?? 0)
        let rawMax = max(yCandidates.max() ?? 1, rawMin + 1)
        let span = max(rawMax - rawMin, 1e-6)

        func xPos(_ i: Int) -> CGFloat {
            if props.points.count == 1 { return pad.leading + w / 2 }
            return pad.leading + w * CGFloat(i) / CGFloat(props.points.count - 1)
        }
        func yPos(_ val: Double) -> CGFloat {
            let safe = val.isFinite ? val : rawMin
            let norm = (safe - rawMin) / span
            return pad.top + h * CGFloat(1.0 - norm)
        }

        // Subtle horizontal baseline grid
        var grid = Path()
        for step in 0...2 {
            let gy = pad.top + h * CGFloat(step) / 2
            grid.move(to: CGPoint(x: pad.leading, y: gy))
            grid.addLine(to: CGPoint(x: pad.leading + w, y: gy))
        }
        ctx.stroke(grid, with: .color(theme.gridLineColor.opacity(0.6)), lineWidth: 0.7)

        // Optional safety band range (for `.band` mark or overlaid bands)
        if !props.bandRanges.isEmpty && props.bandRanges.count == props.points.count {
            var bandPath = Path()
            for (i, r) in props.bandRanges.enumerated() where r.low.isFinite && r.high.isFinite && r.low <= r.high {
                let p = CGPoint(x: xPos(i), y: yPos(r.high))
                if bandPath.isEmpty { bandPath.move(to: p) } else { bandPath.addLine(to: p) }
            }
            for (i, r) in props.bandRanges.enumerated().reversed() where r.low.isFinite && r.high.isFinite && r.low <= r.high {
                bandPath.addLine(to: CGPoint(x: xPos(i), y: yPos(r.low)))
            }
            bandPath.closeSubpath()
            ctx.fill(bandPath, with: .color(primaryColor.opacity(0.16)))
        }

        let geom = theme.morphology.chartGeometry
        let isHatched = geom == .hatched || theme.isMonochrome
        let strokeLine = geom == .crisp ? StrokeStyle(lineWidth: 2, lineCap: .square, lineJoin: .miter) : StrokeStyle(lineWidth: 2.2, lineCap: .round, lineJoin: .round)

        switch mark {
        case .bar:
            let barW = max(6, min(28, w / CGFloat(max(props.points.count, 1)) * 0.62))
            let baseY = yPos(0)
            for (i, pt) in props.points.enumerated() where pt.y.isFinite {
                let cx = xPos(i)
                let topY = yPos(pt.y)
                let rect = CGRect(x: cx - barW / 2, y: min(topY, baseY), width: barW, height: max(2, abs(baseY - topY)))
                let corner: CGFloat = geom == .capsule ? barW / 2 : (geom == .stepped || geom == .crisp ? 0 : theme.chart.barCornerRadius)
                let barPath = Path(roundedRect: rect, cornerRadius: corner)
                let dimmed = activeFilterValue != nil && activeFilterValue != pt.x && activeFilterValue != pt.label
                ctx.fill(barPath, with: .color((isHatched ? theme.textPrimaryColor : primaryColor).opacity(dimmed ? 0.25 : 0.92)))
                if isHatched {
                    ctx.drawLayer { layer in
                        layer.clip(to: barPath)
                        var hatch = Path()
                        var hx = rect.minX - rect.height
                        while hx <= rect.maxX + rect.height {
                            hatch.move(to: CGPoint(x: hx, y: rect.minY))
                            hatch.addLine(to: CGPoint(x: hx + rect.height, y: rect.maxY))
                            hx += 6
                        }
                        layer.stroke(hatch, with: .color(theme.cardColor.opacity(0.6)), lineWidth: 1)
                    }
                }
            }
        case .line, .area, .band:
            let linePath = buildSeriesPath(xPos: xPos, yPos: yPos, stepped: geom == .stepped, smooth: geom == .smooth || geom == .capsule)
            if mark == .area {
                var areaPath = linePath
                if let last = props.points.indices.last, let first = props.points.indices.first {
                    areaPath.addLine(to: CGPoint(x: xPos(last), y: yPos(rawMin)))
                    areaPath.addLine(to: CGPoint(x: xPos(first), y: yPos(rawMin)))
                    areaPath.closeSubpath()
                    ctx.fill(areaPath, with: .linearGradient(Gradient(colors: [primaryColor.opacity(0.28), primaryColor.opacity(0.02)]), startPoint: CGPoint(x: 0, y: pad.top), endPoint: CGPoint(x: 0, y: pad.top + h)))
                }
            }
            ctx.stroke(linePath, with: .color(primaryColor), style: strokeLine)
            for (i, pt) in props.points.enumerated() where pt.y.isFinite {
                let c = CGPoint(x: xPos(i), y: yPos(pt.y))
                let isSelected = selectedIndex == i || activeFilterValue == pt.x || activeFilterValue == pt.label
                let r: CGFloat = isSelected ? 5 : 3
                ctx.fill(Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: r * 2, height: r * 2)), with: .color(isSelected ? theme.accentColor : primaryColor))
            }
        case .point:
            for (i, pt) in props.points.enumerated() where pt.y.isFinite {
                let c = CGPoint(x: xPos(i), y: yPos(pt.y))
                let dimmed = activeFilterValue != nil && activeFilterValue != pt.x && activeFilterValue != pt.label
                let r: CGFloat = (selectedIndex == i) ? 7 : 5
                ctx.fill(Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: r * 2, height: r * 2)), with: .color(primaryColor.opacity(dimmed ? 0.25 : 0.9)))
            }
        case .lollipop:
            let baseY = yPos(0)
            for (i, pt) in props.points.enumerated() where pt.y.isFinite {
                let cx = xPos(i)
                let ty = yPos(pt.y)
                let dimmed = activeFilterValue != nil && activeFilterValue != pt.x && activeFilterValue != pt.label
                var stem = Path()
                stem.move(to: CGPoint(x: cx, y: baseY))
                stem.addLine(to: CGPoint(x: cx, y: ty))
                ctx.stroke(stem, with: .color(primaryColor.opacity(dimmed ? 0.25 : 0.72)), lineWidth: 2)
                let r: CGFloat = (selectedIndex == i) ? 6.5 : 5
                ctx.fill(Path(ellipseIn: CGRect(x: cx - r, y: ty - r, width: r * 2, height: r * 2)), with: .color(primaryColor.opacity(dimmed ? 0.3 : 1)))
            }
        case .arc:
            break
        }

        // Reference lines
        for ref in props.referenceLines where ref.value.isFinite {
            let ry = yPos(ref.value)
            let refColor = DesignTokens.toneColor(ref.tone ?? .warning, theme: theme)
            var p = Path()
            p.move(to: CGPoint(x: pad.leading, y: ry))
            p.addLine(to: CGPoint(x: pad.leading + w, y: ry))
            ctx.stroke(
                p,
                with: .color(refColor),
                style: StrokeStyle(lineWidth: 1.4, dash: ref.dashed ? [5, 4] : [])
            )
            if let lbl = ref.label, !lbl.isEmpty {
                let txt = Text(lbl).font(.system(size: 9, weight: .semibold)).foregroundStyle(refColor)
                ctx.draw(txt, at: CGPoint(x: pad.leading + w - 4, y: max(8, ry - 8)), anchor: .trailing)
            }
        }

        // Interactive scrubber crosshair hairline & snapped point highlight.
        if let cursorIndex, props.points.indices.contains(cursorIndex) {
            let pt = props.points[cursorIndex]
            if pt.y.isFinite {
                let cx = xPos(cursorIndex)
                let cy = yPos(pt.y)
                var vLine = Path()
                vLine.move(to: CGPoint(x: cx, y: pad.top))
                vLine.addLine(to: CGPoint(x: cx, y: pad.top + h))
                ctx.stroke(
                    vLine,
                    with: .color(primaryColor.opacity(0.65)),
                    style: StrokeStyle(lineWidth: 1.2, dash: [3, 3])
                )
                var hLine = Path()
                hLine.move(to: CGPoint(x: pad.leading, y: cy))
                hLine.addLine(to: CGPoint(x: pad.leading + w, y: cy))
                ctx.stroke(
                    hLine,
                    with: .color(primaryColor.opacity(0.32)),
                    style: StrokeStyle(lineWidth: 0.9, dash: [3, 3])
                )
                ctx.fill(Path(ellipseIn: CGRect(x: cx - 6, y: cy - 6, width: 12, height: 12)), with: .color(theme.cardColor))
                ctx.stroke(Path(ellipseIn: CGRect(x: cx - 6, y: cy - 6, width: 12, height: 12)), with: .color(primaryColor), lineWidth: 2.2)
            }
        }

        // Annotations (Peak / Trough / Anomaly / PointIndex)
        for ann in annotations where props.points.indices.contains(ann.index) {
            let pt = props.points[ann.index]
            guard pt.y.isFinite else { continue }
            let cx = xPos(ann.index)
            let cy = yPos(pt.y)
            let color = DesignTokens.toneColor(ann.tone, theme: theme)
            ctx.fill(Path(ellipseIn: CGRect(x: cx - 4.5, y: cy - 4.5, width: 9, height: 9)), with: .color(color))
            ctx.stroke(Path(ellipseIn: CGRect(x: cx - 6, y: cy - 6, width: 12, height: 12)), with: .color(theme.cardColor), lineWidth: 1.5)
            let labelText = Text(ann.label).font(.system(size: 9, weight: .bold)).foregroundStyle(color)
            let estHalfW: CGFloat = max(16, CGFloat(ann.label.count) * 5.2)
            let minX = pad.leading + 6
            let maxX = pad.leading + w - 6
            let anchor: UnitPoint
            let labelX: CGFloat
            if ann.index == 0 || cx - estHalfW < minX {
                anchor = .leading
                labelX = min(max(cx, minX), maxX)
            } else if ann.index == props.points.count - 1 || cx + estHalfW > maxX {
                anchor = .trailing
                labelX = min(max(cx, minX), maxX)
            } else {
                anchor = .center
                labelX = min(max(cx, minX + estHalfW), maxX - estHalfW)
            }
            ctx.draw(labelText, at: CGPoint(x: labelX, y: max(7, cy - 13)), anchor: anchor)
        }
    }

    private func buildSeriesPath(
        xPos: (Int) -> CGFloat,
        yPos: (Double) -> CGFloat,
        stepped: Bool,
        smooth: Bool
    ) -> Path {
        let coords = props.points.enumerated().compactMap { i, pt in
            pt.y.isFinite ? CGPoint(x: xPos(i), y: yPos(pt.y)) : nil
        }
        var path = Path()
        guard let first = coords.first else { return path }
        path.move(to: first)
        for i in 1..<coords.count {
            let prev = coords[i - 1]
            let curr = coords[i]
            if stepped {
                path.addLine(to: CGPoint(x: curr.x, y: prev.y))
                path.addLine(to: curr)
            } else if smooth {
                let midX = (prev.x + curr.x) / 2
                path.addCurve(to: curr, control1: CGPoint(x: midX, y: prev.y), control2: CGPoint(x: midX, y: curr.y))
            } else {
                path.addLine(to: curr)
            }
        }
        return path
    }

    private func drawArcPlot(
        in ctx: inout GraphicsContext,
        size: CGSize,
        theme: HolmResolvedTheme,
        activeFilterValue: String?
    ) {
        let positives = props.points.filter { $0.y.isFinite && $0.y > 0 }
        let total = positives.reduce(0.0) { $0 + $1.y }
        guard total > 0 else { return }
        let center = CGPoint(x: size.width / 2, y: size.height / 2)
        let outerR = min(size.width, size.height) * 0.42
        let innerR = outerR * CGFloat(max(0.42, theme.chart.pieInnerRadiusRatio))
        let palette = theme.pieColors
        var startDeg = -90.0
        for (i, pt) in positives.enumerated() {
            let sweep = (pt.y / total) * 360.0
            let endDeg = startDeg + sweep
            var slice = Path()
            slice.addArc(center: center, radius: outerR, startAngle: .degrees(startDeg + 1), endAngle: .degrees(max(startDeg + 1, endDeg - 1)), clockwise: false)
            slice.addArc(center: center, radius: innerR, startAngle: .degrees(max(startDeg + 1, endDeg - 1)), endAngle: .degrees(startDeg + 1), clockwise: true)
            slice.closeSubpath()
            let color = palette[i % max(palette.count, 1)]
            let dimmed = activeFilterValue != nil && activeFilterValue != pt.x && activeFilterValue != pt.label
            ctx.fill(slice, with: .color(color.opacity(dimmed ? 0.25 : 0.94)))
            startDeg = endDeg
        }
    }
}

private struct VisualPlotCardModifier: ViewModifier {
    let theme: HolmResolvedTheme
    let usesCustomTheme: Bool

    func body(content: Content) -> some View {
        if usesCustomTheme {
            content.holmThemedCard(theme: theme, radius: theme.radiusMD)
        } else {
            content
                .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
                .overlay(RoundedRectangle(cornerRadius: DesignTokens.Radius.md).strokeBorder(DesignTokens.subtleBorder, lineWidth: 1))
        }
    }
}
