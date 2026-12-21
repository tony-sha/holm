import Charts
import SwiftUI

public struct HolmMetricGridView: View {
    public let node: FlatResolvedNode
    public let props: MetricGridProps
    public let context: RenderContext

    public init(node: FlatResolvedNode, props: MetricGridProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let childContext = context.entering(node)
        let count = max(1, min(props.columns, 4))
        #if os(iOS)
        let columns = Array(repeating: GridItem(.flexible(), spacing: DesignTokens.Spacing.sm), count: min(count, 2))
        #else
        let columns = Array(repeating: GridItem(.flexible(), spacing: DesignTokens.Spacing.sm), count: count)
        #endif

        LazyVGrid(columns: columns, spacing: DesignTokens.Spacing.sm) {
            ForEach(context.children(of: node), id: \.renderId) { child in
                ArenaNodeView(node: child, context: childContext)
            }
        }
    }
}

public struct HolmMetricCardView: View {
    public let node: FlatResolvedNode
    public let props: MetricCardProps
    public let context: RenderContext

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(node: FlatResolvedNode, props: MetricCardProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let resolvedTone = HolmToneExprEvaluator.evaluate(
            node.toneExpr,
            values: ["value": props.value, "label": props.label],
            fallback: props.tone
        )
        let fgTone = usesCustomTheme
            ? DesignTokens.toneColor(resolvedTone, theme: theme)
            : DesignTokens.toneColor(resolvedTone, accent: context.accentColor)
        let variant = props.variant ?? .tile

        Group {
            switch variant {
            case .hero:
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                    metricHeader(theme: theme, usesCustomTheme: usesCustomTheme, fgTone: fgTone)
                    Text(props.value)
                        .font(.system(.largeTitle, design: theme.headingFontDesign, weight: .bold).monospacedDigit())
                        .foregroundStyle(fgTone)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                    if let subtitle = props.subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.system(.footnote, design: theme.bodyFontDesign))
                            .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                    }
                }
            case .gauge:
                let ratio = min(max((props.targetRatio ?? 0.65).isFinite ? (props.targetRatio ?? 0.65) : 0, 0), 1)
                VStack(alignment: .leading, spacing: 6) {
                    metricHeader(theme: theme, usesCustomTheme: usesCustomTheme, fgTone: fgTone)
                    HStack(alignment: .lastTextBaseline, spacing: 8) {
                        Text(props.value)
                            .font(.system(.title3, design: theme.headingFontDesign, weight: .bold).monospacedDigit())
                            .foregroundStyle(fgTone)
                        Spacer()
                        Text("\(Int((ratio * 100).rounded()))%")
                            .font(.caption.weight(.semibold).monospacedDigit())
                            .foregroundStyle(theme.textSecondaryColor)
                    }
                    GeometryReader { proxy in
                        ZStack(alignment: .leading) {
                            Capsule().fill(fgTone.opacity(0.16))
                            Capsule().fill(fgTone).frame(width: max(0, proxy.size.width * ratio))
                        }
                    }
                    .frame(height: 7)
                }
            case .ring:
                let ratio = min(max((props.targetRatio ?? 0.68).isFinite ? (props.targetRatio ?? 0.68) : 0, 0), 1)
                HStack(spacing: DesignTokens.Spacing.sm) {
                    ZStack {
                        Circle().stroke(fgTone.opacity(0.18), lineWidth: 5)
                        Circle()
                            .trim(from: 0, to: ratio)
                            .stroke(fgTone, style: StrokeStyle(lineWidth: 5, lineCap: .round))
                            .rotationEffect(.degrees(-90))
                    }
                    .frame(width: 40, height: 40)
                    VStack(alignment: .leading, spacing: 2) {
                        metricHeader(theme: theme, usesCustomTheme: usesCustomTheme, fgTone: fgTone)
                        Text(props.value)
                            .font(.system(.title3, design: theme.headingFontDesign, weight: .bold).monospacedDigit())
                            .foregroundStyle(fgTone)
                    }
                }
            case .spark:
                VStack(alignment: .leading, spacing: 6) {
                    metricHeader(theme: theme, usesCustomTheme: usesCustomTheme, fgTone: fgTone)
                    HStack(alignment: .bottom) {
                        Text(props.value)
                            .font(.system(.title3, design: theme.headingFontDesign, weight: .bold).monospacedDigit())
                            .foregroundStyle(fgTone)
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                        Spacer(minLength: 4)
                        MicroSparkCanvas(values: props.sparkValues, mark: .area, color: fgTone)
                    }
                }
            case .ticker:
                HStack(spacing: DesignTokens.Spacing.sm) {
                    metricHeader(theme: theme, usesCustomTheme: usesCustomTheme, fgTone: fgTone)
                    Spacer()
                    Text(props.value)
                        .font(.system(.headline, design: .monospaced, weight: .bold).monospacedDigit())
                        .foregroundStyle(fgTone)
                    if let subtitle = props.subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(fgTone.opacity(0.14), in: Capsule())
                            .foregroundStyle(fgTone)
                    }
                }
            case .tile:
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                    metricHeader(theme: theme, usesCustomTheme: usesCustomTheme, fgTone: fgTone)
                    Text(props.value)
                        .font(.system(.title3, design: themeSpec.style == .swissBrutal ? .monospaced : theme.headingFontDesign, weight: themeSpec.style == .swissBrutal ? .heavy : .bold).monospacedDigit())
                        .foregroundStyle(fgTone)
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                    if let subtitle = props.subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.system(.caption2, design: theme.bodyFontDesign))
                            .foregroundStyle(usesCustomTheme ? theme.textTertiaryColor : .secondary)
                            .lineLimit(2)
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(theme.cardPadding)
        .modifier(ThemedOrDefaultCardModifier(theme: theme, usesCustomTheme: usesCustomTheme))
        .holmAiModifiable(irNodeId: node.irNodeId, context: context)
    }

    private func metricHeader(theme: HolmResolvedTheme, usesCustomTheme: Bool, fgTone: Color) -> some View {
        HStack(spacing: DesignTokens.Spacing.xs) {
            if let icon = props.icon {
                Image(systemName: IconRegistry.symbolName(for: icon))
                    .font(.caption)
                    .foregroundStyle(fgTone)
            }
            Text(props.label)
                .font(.system(.caption, design: theme.bodyFontDesign, weight: .medium))
                .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                .lineLimit(1)
        }
    }
}

private struct ThemedOrDefaultCardModifier: ViewModifier {
    let theme: HolmResolvedTheme
    let usesCustomTheme: Bool

    func body(content: Content) -> some View {
        if usesCustomTheme {
            content.holmThemedCard(theme: theme, radius: theme.radiusMD)
        } else {
            content
                .background(DesignTokens.surfaceBackground.opacity(0.65), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                        .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                )
        }
    }
}

public struct HolmChartView: View {
    public let node: FlatResolvedNode
    public let props: ChartProps
    public let context: RenderContext

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(node: FlatResolvedNode, props: ChartProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    // MARK: Layout helpers (pure, unit-tested)

    /// Fixed height per chart shape. `pie` is taller to fit its legend; `horizontal_bar` grows with the
    /// number of categories (capped) so many rows never get cramped.
    static func chartHeight(for type: ChartType, pointCount: Int) -> CGFloat {
        switch type {
        case .bar, .line, .area:
            return 180
        case .pie:
            return 220
        case .horizontalBar:
            return min(320, max(160, CGFloat(pointCount) * 34))
        }
    }

    /// Strictly positive, finite sectors with their original index (indices keep identity stable even
    /// when several points share the same `x` label).
    static func pieSlices(_ points: [ChartPoint]) -> [(index: Int, point: ChartPoint)] {
        points.enumerated().compactMap { index, point in
            point.y.isFinite && point.y > 0 ? (index, point) : nil
        }
    }

    /// Empty-state message for the given data, or `nil` when the chart has something to draw.
    static func emptyMessage(for props: ChartProps) -> String? {
        if props.points.isEmpty { return "暂无数据" }
        if props.chartType == .pie, pieSlices(props.points).isEmpty { return "暂无可占比的数据" }
        return nil
    }

    private var indexedPoints: [(offset: Int, element: ChartPoint)] {
        Array(props.points.enumerated())
    }

    public var body: some View {
        let theme = resolvedTheme
        let usesCustomTheme = themeSpec != .default
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            if let title = props.title, !title.isEmpty {
                Text(title)
                    .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .medium))
                    .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
            }

            if let message = Self.emptyMessage(for: props) {
                Text(message)
                    .font(.system(.footnote, design: theme.bodyFontDesign))
                    .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                    .frame(maxWidth: .infinity, minHeight: 96, alignment: .center)
            } else {
                chartBody
                    .frame(height: Self.chartHeight(for: props.chartType, pointCount: props.points.count))
            }
        }
        .holmAiModifiable(irNodeId: node.irNodeId, context: context)
    }

    @ViewBuilder
    private var chartBody: some View {
        switch props.chartType {
        case .bar, .line, .area:
            cartesianChart
        case .pie:
            pieChart
        case .horizontalBar:
            horizontalBarChart
        }
    }

    private var resolvedTheme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var toneColor: Color {
        if themeSpec != .default {
            return DesignTokens.toneColor(props.tone, theme: resolvedTheme)
        }
        return DesignTokens.toneColor(props.tone, accent: context.accentColor)
    }

    static func compactAxisLabel(_ raw: String) -> String {
        // Format ISO date strings "YYYY-MM-DD" as compact "MM-DD" so all 7 bar labels fit cleanly.
        let bytes = Array(raw.utf8)
        if bytes.count == 10,
           bytes[4] == UInt8(ascii: "-"),
           bytes[7] == UInt8(ascii: "-"),
           bytes[0...3].allSatisfy({ $0 >= 48 && $0 <= 57 }),
           bytes[5...6].allSatisfy({ $0 >= 48 && $0 <= 57 }),
           bytes[8...9].allSatisfy({ $0 >= 48 && $0 <= 57 }) {
            return String(raw.dropFirst(5))
        }
        return raw
    }

    private var lineInterpolation: InterpolationMethod {
        switch resolvedTheme.morphology.chartGeometry {
        case .stepped: return .stepEnd
        case .smooth, .capsule: return .catmullRom
        case .crisp, .hatched, .auto: return .linear
        }
    }

    private var cartesianChart: some View {
        let chartStyle = resolvedTheme.chart
        let barColor: AnyShapeStyle = chartStyle.usesMonochromeInk
            ? AnyShapeStyle(resolvedTheme.textPrimaryColor)
            : AnyShapeStyle(toneColor.gradient)

        return Chart {
            ForEach(indexedPoints, id: \.offset) { _, point in
                let axisLabel = Self.compactAxisLabel(point.x)
                switch props.chartType {
                case .bar:
                    BarMark(
                        x: .value(props.xLabel ?? "日期", axisLabel),
                        y: .value(props.yLabel ?? "数值", point.y)
                    )
                    .foregroundStyle(barColor)
                    .cornerRadius(chartStyle.barCornerRadius)
                case .area:
                    AreaMark(
                        x: .value(props.xLabel ?? "日期", axisLabel),
                        y: .value(props.yLabel ?? "数值", point.y)
                    )
                    .foregroundStyle(
                        LinearGradient(
                            colors: [toneColor.opacity(chartStyle.areaOpacity), toneColor.opacity(0.02)],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    )
                    .interpolationMethod(lineInterpolation)

                    if chartStyle.usesGlowingLine {
                        LineMark(
                            x: .value(props.xLabel ?? "日期", axisLabel),
                            y: .value(props.yLabel ?? "数值", point.y)
                        )
                        .foregroundStyle(toneColor.opacity(0.28))
                        .lineStyle(StrokeStyle(lineWidth: 6, lineCap: .round, lineJoin: .round))
                        .interpolationMethod(lineInterpolation)
                    }

                    LineMark(
                        x: .value(props.xLabel ?? "日期", axisLabel),
                        y: .value(props.yLabel ?? "数值", point.y)
                    )
                    .foregroundStyle(toneColor)
                    .lineStyle(StrokeStyle(lineWidth: chartStyle.lineStrokeWidth, lineCap: .round, lineJoin: .round))
                    .interpolationMethod(lineInterpolation)
                default:
                    if chartStyle.usesGlowingLine {
                        LineMark(
                            x: .value(props.xLabel ?? "日期", axisLabel),
                            y: .value(props.yLabel ?? "数值", point.y)
                        )
                        .foregroundStyle(toneColor.opacity(0.28))
                        .lineStyle(StrokeStyle(lineWidth: 6, lineCap: .round, lineJoin: .round))
                        .interpolationMethod(lineInterpolation)
                    }

                    LineMark(
                        x: .value(props.xLabel ?? "日期", axisLabel),
                        y: .value(props.yLabel ?? "数值", point.y)
                    )
                    .foregroundStyle(toneColor)
                    .lineStyle(StrokeStyle(lineWidth: chartStyle.lineStrokeWidth, lineCap: chartStyle.usesSteppedLine ? .square : .round))
                    .interpolationMethod(lineInterpolation)

                    PointMark(
                        x: .value(props.xLabel ?? "日期", axisLabel),
                        y: .value(props.yLabel ?? "数值", point.y)
                    )
                    .symbol(chartStyle.usesSteppedLine ? .square : .circle)
                    .symbolSize(chartStyle.usesGlowingLine ? 46 : 28)
                    .foregroundStyle(toneColor)
                }
            }

            if let threshold = props.thresholdLine {
                RuleMark(y: .value("Threshold", threshold.value))
                    .lineStyle(StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                    .foregroundStyle(
                        themeSpec != .default
                            ? DesignTokens.toneColor(threshold.tone, theme: resolvedTheme)
                            : DesignTokens.toneColor(threshold.tone, accent: context.accentColor)
                    )
                    .annotation(position: .top, alignment: .trailing) {
                        thresholdAnnotation(threshold)
                    }
            }
        }
    }

    private var pieChart: some View {
        // `thresholdLine` is meaningless for a pie and is intentionally ignored.
        let chartStyle = resolvedTheme.chart
        let slices = Self.pieSlices(props.points)
        let domain = slices.map { $0.point.x }
        let uniqueDomain = Array(NSOrderedSet(array: domain)) as? [String] ?? domain
        let palette = resolvedTheme.pieColors
        let rangeColors: [Color] = uniqueDomain.enumerated().map { idx, _ in
            palette[idx % max(palette.count, 1)]
        }

        return Chart {
            ForEach(slices, id: \.index) { _, point in
                SectorMark(
                    angle: .value(props.yLabel ?? "数值", point.y),
                    innerRadius: .ratio(chartStyle.pieInnerRadiusRatio),
                    angularInset: chartStyle.pieAngularInset
                )
                .foregroundStyle(by: .value(props.xLabel ?? "分类", point.x))
                .cornerRadius(chartStyle.pieCornerRadius)
            }
        }
        .chartForegroundStyleScale(domain: uniqueDomain, range: rangeColors)
    }

    private var horizontalBarChart: some View {
        // IR keeps `x` = category and `y` = value; only the rendering axes are swapped.
        let chartStyle = resolvedTheme.chart
        let barColor: AnyShapeStyle = chartStyle.usesMonochromeInk
            ? AnyShapeStyle(resolvedTheme.textPrimaryColor)
            : AnyShapeStyle(toneColor.gradient)

        return Chart {
            ForEach(indexedPoints, id: \.offset) { _, point in
                BarMark(
                    x: .value(props.yLabel ?? "数值", point.y),
                    y: .value(props.xLabel ?? "分类", point.x),
                    height: .fixed(chartStyle.horizontalBarHeight)
                )
                .foregroundStyle(barColor)
                .cornerRadius(chartStyle.barCornerRadius)
            }

            if let threshold = props.thresholdLine {
                RuleMark(x: .value("Threshold", threshold.value))
                    .lineStyle(StrokeStyle(lineWidth: 1.5, dash: [5, 4]))
                    .foregroundStyle(
                        themeSpec != .default
                            ? DesignTokens.toneColor(threshold.tone, theme: resolvedTheme)
                            : DesignTokens.toneColor(threshold.tone, accent: context.accentColor)
                    )
                    .annotation(position: .top, alignment: .trailing) {
                        thresholdAnnotation(threshold)
                    }
            }
        }
    }

    @ViewBuilder
    private func thresholdAnnotation(_ threshold: ChartThreshold) -> some View {
        if let label = threshold.label {
            Text(label)
                .font(.caption2.weight(.medium))
                .foregroundStyle(DesignTokens.toneColor(threshold.tone, accent: context.accentColor))
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(.thinMaterial, in: Capsule())
        }
    }
}

public struct HolmProgressBarView: View {
    public let node: FlatResolvedNode
    public let props: ProgressBarProps
    public let context: RenderContext

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(node: FlatResolvedNode, props: ProgressBarProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    /// `ratio.isFinite ? clamp(ratio, 0...1) : 0` (defence in depth; the runtime never sends `NaN`).
    static func safeRatio(_ ratio: Double) -> Double {
        ratio.isFinite ? min(max(ratio, 0), 1) : 0
    }

    static func percentText(ratio: Double) -> String {
        "\(Int((safeRatio(ratio) * 100).rounded()))%"
    }

    /// Track height. Explicitly fixed: a bare `GeometryReader` is greedy and would inflate the card.
    static let trackHeight: CGFloat = 8

    public var body: some View {
        let ratio = Self.safeRatio(props.ratio)
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let tone = usesCustomTheme
            ? DesignTokens.toneColor(props.tone, theme: theme)
            : DesignTokens.toneColor(props.tone, accent: context.accentColor)
        let hasHeader = (props.label?.isEmpty == false) || props.showPercentage

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            if hasHeader {
                HStack(alignment: .firstTextBaseline) {
                    if let label = props.label, !label.isEmpty {
                        Text(label)
                            .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .medium))
                            .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                    }
                    Spacer(minLength: DesignTokens.Spacing.sm)
                    if props.showPercentage {
                        Text(Self.percentText(ratio: ratio))
                            .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .semibold))
                            .monospacedDigit()
                            .foregroundStyle(tone)
                    }
                }
            }

            GeometryReader { proxy in
                morphologicalProgressTrack(
                    width: proxy.size.width,
                    ratio: ratio,
                    tone: tone,
                    style: theme.morphology.progressStyle
                )
            }
            .frame(height: Self.trackHeight)
            .holmMotionAnimation(.snappy(duration: 0.3), value: ratio)

            if let subtitle = props.subtitle, !subtitle.isEmpty {
                Text(subtitle)
                    .font(.system(.caption, design: theme.bodyFontDesign))
                    .foregroundStyle(usesCustomTheme ? theme.textTertiaryColor : .secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(theme.cardPadding)
        .modifier(ThemedOrDefaultCardModifier(theme: theme, usesCustomTheme: usesCustomTheme))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(props.label ?? "进度")
        .accessibilityValue(Self.percentText(ratio: ratio))
        .holmAiModifiable(irNodeId: node.irNodeId, context: context)
    }

    @ViewBuilder
    private func morphologicalProgressTrack(
        width: CGFloat,
        ratio: Double,
        tone: Color,
        style: HolmThemeProgressStyle
    ) -> some View {
        switch style {
        case .barSharp:
            ZStack(alignment: .leading) {
                Rectangle().fill(tone.opacity(0.14))
                Rectangle().fill(tone).frame(width: max(0, width * ratio))
            }
        case .segmented:
            let count = 10
            let filled = Int((ratio * Double(count)).rounded(.up))
            HStack(spacing: 3) {
                ForEach(0..<count, id: \.self) { idx in
                    RoundedRectangle(cornerRadius: 1)
                        .fill(idx < filled ? tone : tone.opacity(0.14))
                }
            }
        case .ticks:
            let count = 20
            let filled = Int((ratio * Double(count)).rounded())
            HStack(spacing: 2) {
                ForEach(0..<count, id: \.self) { idx in
                    Rectangle()
                        .fill(idx < filled ? tone : tone.opacity(0.18))
                        .frame(maxWidth: .infinity)
                }
            }
        case .inkBrush:
            Canvas { ctx, sz in
                var bg = Path()
                bg.move(to: CGPoint(x: 2, y: sz.height / 2))
                bg.addLine(to: CGPoint(x: sz.width - 2, y: sz.height / 2))
                ctx.stroke(bg, with: .color(tone.opacity(0.15)), style: StrokeStyle(lineWidth: sz.height * 0.72, lineCap: .round))
                let endX = max(2, (sz.width - 4) * ratio)
                var fg = Path()
                fg.move(to: CGPoint(x: 2, y: sz.height / 2))
                fg.addQuadCurve(to: CGPoint(x: endX, y: sz.height / 2), control: CGPoint(x: endX * 0.5, y: sz.height * 0.25))
                ctx.stroke(fg, with: .color(tone), style: StrokeStyle(lineWidth: sz.height * 0.85, lineCap: .round))
            }
        case .barRounded, .auto:
            ZStack(alignment: .leading) {
                Capsule().fill(tone.opacity(0.14))
                Capsule().fill(tone.gradient).frame(width: max(0, width * ratio))
            }
        }
    }
}

public struct HolmListView: View {
    public let node: FlatResolvedNode
    public let props: ListProps
    public let context: RenderContext

    @Environment(\.holmCrossFilterStore) private var crossFilterStore

    public init(node: FlatResolvedNode, props: ListProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    private func filteredRows(_ rows: [FlatResolvedNode]) -> [FlatResolvedNode] {
        guard case let .target(channel, matchField)? = node.crossFilter,
              let activeVal = crossFilterStore?.value(for: channel),
              !activeVal.isEmpty else {
            return rows
        }
        return rows.filter { row in
            guard case let .recordRow(rp) = row.kind else { return true }
            if let field = rp.fieldValues[matchField], field.localizedCaseInsensitiveContains(activeVal) {
                return true
            }
            return rp.title.localizedCaseInsensitiveContains(activeVal)
                || (rp.subtitle?.localizedCaseInsensitiveContains(activeVal) ?? false)
                || (rp.badge?.localizedCaseInsensitiveContains(activeVal) ?? false)
        }
    }

    public var body: some View {
        let rows = filteredRows(context.children(of: node))
        let childContext = context.entering(node)
        if rows.isEmpty {
            if let emptyIdx = props.emptyStateIndex,
               let emptyNode = context.node(at: emptyIdx) {
                ArenaNodeView(node: emptyNode, context: childContext)
            } else {
                Text("暂无数据")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .center)
                    .padding(.vertical, DesignTokens.Spacing.lg)
            }
        } else {
            LazyVStack(spacing: DesignTokens.Spacing.xs) {
                ForEach(rows, id: \.renderId) { child in
                    ArenaNodeView(node: child, context: childContext)
                }
            }
        }
    }
}

public struct HolmRecordRowView: View {
    public let node: FlatResolvedNode
    public let props: RecordRowProps
    public let context: RenderContext

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(node: FlatResolvedNode, props: RecordRowProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        let rowAccent = usesCustomTheme ? theme.accentColor : context.accentColor
        let badgeTone = HolmToneExprEvaluator.evaluate(
            node.toneExpr,
            values: props.fieldValues.merging(["title": props.title, "badge": props.badge ?? ""]) { a, _ in a },
            fallback: props.badgeTone ?? .accent
        )
        let badgeColor = usesCustomTheme
            ? DesignTokens.toneColor(badgeTone, theme: theme)
            : DesignTokens.toneColor(badgeTone, accent: context.accentColor)
        let rowRadius: CGFloat = switch props.variant ?? .list {
        case .bubble: 18
        case .card: usesCustomTheme ? theme.radiusMD : DesignTokens.Radius.md
        case .ticket: 4
        case .compact: max(4, (usesCustomTheme ? theme.radiusSM : DesignTokens.Radius.sm) - 2)
        case .list: usesCustomTheme ? theme.radiusSM : DesignTokens.Radius.sm
        }
        let verticalPad: CGFloat = (props.variant == .compact) ? 5 : DesignTokens.Spacing.sm

        let rowContent: AnyView = if let layout = props.cardLayout {
            AnyView(
                HolmMicroAtomView(
                    root: layout,
                    fieldValues: props.fieldValues.merging([
                        "title": props.title,
                        "subtitle": props.subtitle ?? "",
                        "trailing": props.trailing ?? "",
                        "badge": props.badge ?? "",
                    ]) { a, _ in a },
                    fallbackTone: badgeTone,
                    thumbnailLoader: context.store.localMediaCache.map { c in { id in c.loadThumbnailData(attachmentId: id) } }
                )
                .padding(.horizontal, DesignTokens.Spacing.md)
                .padding(.vertical, verticalPad)
                .background(
                    usesCustomTheme ? theme.subtleColor : DesignTokens.surfaceBackground.opacity(0.55),
                    in: RoundedRectangle(cornerRadius: rowRadius)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: rowRadius)
                        .strokeBorder(
                            usesCustomTheme ? theme.borderColor.opacity(0.65) : .clear,
                            lineWidth: usesCustomTheme ? max(0.75, min(theme.borderWidth, 1.5)) : 0
                        )
                )
            )
        } else {
            AnyView(VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                if let icon = props.icon {
                    Image(systemName: IconRegistry.symbolName(for: icon))
                        .font(.body)
                        .foregroundStyle(rowAccent)
                        .frame(width: 24)
                }

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(props.title)
                            .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .medium))
                            .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)

                        if let badge = props.badge, !badge.isEmpty {
                            Text(badge)
                                .font(.system(.caption2, design: theme.bodyFontDesign, weight: .medium))
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(
                                    usesCustomTheme ? theme.cardColor : badgeColor.opacity(0.14),
                                    in: Capsule()
                                )
                                .overlay(
                                    Capsule()
                                        .strokeBorder(
                                            usesCustomTheme ? theme.borderColor.opacity(0.85) : .clear,
                                            lineWidth: usesCustomTheme ? min(theme.borderWidth, 1) : 0
                                        )
                                )
                                .foregroundStyle(badgeColor)
                        }
                    }

                    if let subtitle = props.subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.system(.caption, design: theme.bodyFontDesign))
                            .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                    }
                }

                Spacer()

                if let trailing = props.trailing, !trailing.isEmpty {
                    Text(trailing)
                        .font(.system(.subheadline, design: themeSpec.style == .swissBrutal ? .monospaced : theme.bodyFontDesign, weight: .semibold).monospacedDigit())
                        .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                }

                if props.onTapAction != nil {
                    Image(systemName: "chevron.right")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(usesCustomTheme ? theme.textTertiaryColor : Color.secondary.opacity(0.6))
                }

                if !context.isPreviewMode, let del = props.onDeleteAction {
                    Button(role: .destructive) {
                        guard !context.blocksBusinessInteraction else { return }
                        Task {
                            await context.triggerAction(del)
                        }
                    } label: {
                        Image(systemName: "trash")
                            .font(.caption)
                            .foregroundStyle(usesCustomTheme ? DesignTokens.toneColor(.critical, theme: theme).opacity(0.85) : .red.opacity(0.8))
                            .padding(6)
                    }
                    .buttonStyle(.borderless)
                    .allowsHitTesting(!context.isSelectionMode)
                    .accessibilityLabel("删除")
                    .help("删除此记录")
                }
            }

            if let progress = props.progress {
                ProgressView(value: min(max(progress, 0), 1))
                    .tint(rowAccent)
                    .controlSize(.small)
            }
        }
        .padding(.horizontal, DesignTokens.Spacing.md)
        .padding(.vertical, verticalPad)
        .background(
            usesCustomTheme ? theme.subtleColor : DesignTokens.surfaceBackground.opacity(0.55),
            in: RoundedRectangle(cornerRadius: rowRadius)
        )
        .overlay(
            RoundedRectangle(cornerRadius: rowRadius)
                .strokeBorder(
                    usesCustomTheme ? theme.borderColor.opacity(themeSpec.style == .swissBrutal || themeSpec.style == .einkMono ? 0.9 : 0.55) : (props.variant == .ticket ? badgeColor.opacity(0.45) : .clear),
                    style: props.variant == .ticket
                        ? StrokeStyle(lineWidth: 1, dash: [4, 3])
                        : StrokeStyle(lineWidth: usesCustomTheme ? max(0.75, min(theme.borderWidth, 1.5)) : 0)
                )
        ))
        }

        rowContent
            .contentShape(Rectangle())
            .onTapGesture {
                guard !context.blocksBusinessInteraction, let action = props.onTapAction else { return }
                Task {
                    await context.triggerAction(action)
                }
            }
            .allowsHitTesting(!context.isSelectionMode)
            .contextMenu {
                if !context.blocksBusinessInteraction {
                    if let tap = props.onTapAction {
                        Button {
                            Task { await context.triggerAction(tap) }
                        } label: {
                            Label("编辑", systemImage: "pencil")
                        }
                    }
                    if let del = props.onDeleteAction {
                        Button(role: .destructive) {
                            Task { await context.triggerAction(del) }
                        } label: {
                            Label("删除", systemImage: "trash")
                        }
                    }
                    if let handler = context.onRequestAiModify {
                        Divider()
                        Button {
                            handler(node.irNodeId, nil)
                        } label: {
                            Label("AI 修改此列表样式", systemImage: "sparkles")
                        }
                    }
                }
            }
    }
}

public struct HolmEmptyStateView: View {
    public let props: EmptyStateProps
    public let context: RenderContext

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(props: EmptyStateProps, context: RenderContext) {
        self.props = props
        self.context = context
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        VStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: IconRegistry.symbolName(for: props.icon))
                .font(.title2)
                .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
            Text(props.title)
                .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .semibold))
                .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
            Text(props.message)
                .font(.system(.caption, design: theme.bodyFontDesign))
                .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                .multilineTextAlignment(.center)
            if (props.actionLabel != nil && props.action != nil) || (!context.isPreviewMode && context.onOpenBatchImport != nil) {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    if let label = props.actionLabel, let action = props.action {
                        Button(label) {
                            guard !context.blocksBusinessInteraction else { return }
                            Task {
                                await context.triggerAction(action)
                            }
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                        .tint(usesCustomTheme ? theme.accentColor : context.accentColor)
                        .allowsHitTesting(!context.isSelectionMode)
                    }
                    if !context.isPreviewMode, let onOpenBatchImport = context.onOpenBatchImport {
                        Button {
                            guard !context.blocksBusinessInteraction else { return }
                            onOpenBatchImport()
                        } label: {
                            Label(
                                HolmKitL10n.isEnglish() ? "Paste / Import CSV" : "粘贴或 CSV 批量导入",
                                systemImage: "square.and.arrow.down.on.square"
                            )
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .allowsHitTesting(!context.isSelectionMode)
                    }
                }
                .padding(.top, DesignTokens.Spacing.xs)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, DesignTokens.Spacing.xl)
        .padding(.horizontal, DesignTokens.Spacing.md)
    }
}

public struct HolmTextView: View {
    public let props: TextProps
    public let context: RenderContext

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(props: TextProps, context: RenderContext) {
        self.props = props
        self.context = context
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let fg = themeSpec != .default
            ? DesignTokens.toneColor(props.tone, theme: theme)
            : DesignTokens.toneColor(props.tone, accent: context.accentColor)
        Text(props.content)
            .font(DesignTokens.font(for: props.style, design: theme.bodyFontDesign))
            .foregroundStyle(fg)
    }
}
