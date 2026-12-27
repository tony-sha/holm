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
                    HStack(spacing: DesignTokens.Spacing.sm) {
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
                    .holmAiHeaderTrailingCluster()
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
        .holmAiHeaderLeadingCluster()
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
                    .holmAiHeaderLeadingCluster()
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
                            .holmAiHeaderLeadingCluster()
                    }
                    Spacer(minLength: DesignTokens.Spacing.sm)
                    if props.showPercentage {
                        Text(Self.percentText(ratio: ratio))
                            .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .semibold))
                            .monospacedDigit()
                            .foregroundStyle(tone)
                            .holmAiHeaderTrailingCluster()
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
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var optimisticOrderIds: [String]?
    @State private var dropTargetRecordId: String?
    @State private var hoveredRecordId: String?
    @State private var isCommittingReorder: Bool = false

    public init(node: FlatResolvedNode, props: ListProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    private var isEn: Bool { HolmKitL10n.isEnglish() }

    private func filteredRows(_ rows: [FlatResolvedNode]) -> [FlatResolvedNode] {
        // Honor explicit cross-filter target OR User Manual audience perspective channel.
        if let audienceVal = crossFilterStore?.value(for: "manual_audience"),
           !audienceVal.isEmpty,
           context.store.currentIslandId == "user_manual" {
            let isSelf = audienceVal == "rhythm" || audienceVal == "日常节奏"
            let selfTokens = ["rhythm", "recharge", "日常节奏", "恢复能量", "作息", "休息", "充电"]
            let collabTokens = ["communication", "focus", "沟通方式", "专注习惯", "合作", "沟通", "消息"]
            let tokens = isSelf ? selfTokens : collabTokens
            let matched = rows.filter { row in
                guard case let .recordRow(rp) = row.kind else { return true }
                let hay = ([rp.title, rp.subtitle ?? "", rp.badge ?? ""] + Array(rp.fieldValues.values)).joined(separator: " ").lowercased()
                return tokens.contains { hay.contains($0.lowercased()) }
            }
            if !matched.isEmpty {
                return matched
            }
        }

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
        let allChildren = context.children(of: node)
        let rows = filteredRows(allChildren)
        let childContext = context.entering(node)
        let hasActiveCrossFilter = !(crossFilterStore?.isEmpty ?? true)
        let hasActiveSearch = HolmListReorderPolicy.hasActiveSearch(
            arena: context.arena,
            viewState: context.store.viewState
        )
        let isReorderEnabled = HolmListReorderPolicy.canReorder(
            props: props,
            renderedRowCount: rows.count,
            unfilteredChildCount: allChildren.count,
            blocksBusinessInteraction: context.blocksBusinessInteraction,
            hasActiveCrossFilter: hasActiveCrossFilter,
            hasActiveSearch: hasActiveSearch
        )

        Group {
            if rows.isEmpty {
                let effectiveUnfilteredTotal = max(props.unfilteredTotalCount, UInt32(allChildren.count))
                if let emptyIdx = props.emptyStateIndex,
                   let emptyNode = context.node(at: emptyIdx) {
                    if case let .emptyState(emptyProps) = emptyNode.kind {
                        HolmEmptyStateView(
                            props: emptyProps,
                            context: childContext,
                            parentUnfilteredTotalCount: effectiveUnfilteredTotal
                        )
                        .holmNodeStyle(emptyNode.nodeStyle)
                        .holmSelectionAnchor(node: emptyNode, context: childContext)
                        .id(emptyNode.renderId)
                    } else {
                        ArenaNodeView(node: emptyNode, context: childContext)
                    }
                } else {
                    Text(isEn ? "No entries yet" : "暂无数据")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .center)
                        .padding(.vertical, DesignTokens.Spacing.lg)
                }
            } else if isReorderEnabled,
                      let sortEntity = props.sortEntity,
                      let sortField = props.sortField {
                sortableRowsStack(
                    rows: rows,
                    childContext: childContext,
                    sortEntity: sortEntity,
                    sortField: sortField
                )
            } else {
                LazyVStack(spacing: DesignTokens.Spacing.xs) {
                    ForEach(rows, id: \.renderId) { child in
                        ArenaNodeView(node: child, context: childContext)
                    }
                }
            }
        }
        .onChange(of: props.rowRecordIds) { _, _ in
            optimisticOrderIds = nil
            dropTargetRecordId = nil
        }
    }

    @ViewBuilder
    private func sortableRowsStack(
        rows: [FlatResolvedNode],
        childContext: RenderContext,
        sortEntity: String,
        sortField: String
    ) -> some View {
        let nodeByRecordId = Dictionary(uniqueKeysWithValues: zip(props.rowRecordIds, rows))
        let baseOrder = props.rowRecordIds
        let currentOrder: [String] = {
            if let optimistic = optimisticOrderIds,
               optimistic.count == baseOrder.count,
               Set(optimistic) == Set(baseOrder) {
                return optimistic
            }
            return baseOrder
        }()
        let orderedPairs: [(recordId: String, node: FlatResolvedNode)] = currentOrder.compactMap { id in
            guard let child = nodeByRecordId[id] else { return nil }
            return (id, child)
        }

        LazyVStack(spacing: DesignTokens.Spacing.xs) {
            ForEach(Array(orderedPairs.enumerated()), id: \.element.recordId) { index, pair in
                let recordId = pair.recordId
                let child = pair.node
                let canMoveUp = index > 0 && !isCommittingReorder
                let canMoveDown = index < orderedPairs.count - 1 && !isCommittingReorder
                let isDropTarget = dropTargetRecordId == recordId

                HStack(spacing: 6) {
                    // Leading 6-dot drag grip handle (pure SwiftUI, zero SF Symbol risk)
                    HolmDragHandleIcon(isHovered: hoveredRecordId == recordId)

                    ArenaNodeView(node: child, context: childContext)
                        .frame(maxWidth: .infinity, alignment: .leading)

                    #if os(macOS)
                    if hoveredRecordId == recordId {
                        reorderStepButtons(
                            index: index,
                            currentOrder: currentOrder,
                            canMoveUp: canMoveUp,
                            canMoveDown: canMoveDown,
                            sortEntity: sortEntity,
                            sortField: sortField
                        )
                        .transition(.opacity)
                    }
                    #else
                    reorderStepButtons(
                        index: index,
                        currentOrder: currentOrder,
                        canMoveUp: canMoveUp,
                        canMoveDown: canMoveDown,
                        sortEntity: sortEntity,
                        sortField: sortField
                    )
                    #endif
                }
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                        .strokeBorder(
                            isDropTarget ? context.accentColor.opacity(0.65) : Color.clear,
                            lineWidth: isDropTarget ? 1.5 : 0
                        )
                )
                .onHover { hovering in
                    if hovering {
                        hoveredRecordId = recordId
                    } else if hoveredRecordId == recordId {
                        hoveredRecordId = nil
                    }
                }
                .draggable(recordId)
                .dropDestination(for: String.self) { droppedItems, _ in
                    guard let sourceId = droppedItems.first,
                          !isCommittingReorder,
                          let nextOrder = HolmListReorderPolicy.moving(
                              recordId: sourceId,
                              toPositionOf: recordId,
                              in: currentOrder
                          )
                    else {
                        return false
                    }
                    commitReorder(
                        nextOrder: nextOrder,
                        sortEntity: sortEntity,
                        sortField: sortField
                    )
                    return true
                } isTargeted: { targeted in
                    if targeted {
                        dropTargetRecordId = recordId
                    } else if dropTargetRecordId == recordId {
                        dropTargetRecordId = nil
                    }
                }
                .accessibilityAction(named: Text(isEn ? "Move up" : "上移")) {
                    guard canMoveUp,
                          let nextOrder = HolmListReorderPolicy.swapping(index: index, delta: -1, in: currentOrder)
                    else { return }
                    commitReorder(nextOrder: nextOrder, sortEntity: sortEntity, sortField: sortField)
                }
                .accessibilityAction(named: Text(isEn ? "Move down" : "下移")) {
                    guard canMoveDown,
                          let nextOrder = HolmListReorderPolicy.swapping(index: index, delta: 1, in: currentOrder)
                    else { return }
                    commitReorder(nextOrder: nextOrder, sortEntity: sortEntity, sortField: sortField)
                }
            }
        }
        .holmMotionAnimation(.snappy(duration: 0.2), value: currentOrder)
    }

    @ViewBuilder
    private func reorderStepButtons(
        index: Int,
        currentOrder: [String],
        canMoveUp: Bool,
        canMoveDown: Bool,
        sortEntity: String,
        sortField: String
    ) -> some View {
        HStack(spacing: 2) {
            Button {
                guard let nextOrder = HolmListReorderPolicy.swapping(index: index, delta: -1, in: currentOrder) else { return }
                commitReorder(nextOrder: nextOrder, sortEntity: sortEntity, sortField: sortField)
            } label: {
                Image(systemName: "arrow.up")
                    .font(.caption2.weight(.semibold))
                    .frame(width: 22, height: 22)
            }
            .buttonStyle(.borderless)
            .disabled(!canMoveUp)
            .accessibilityLabel(isEn ? "Move up" : "上移")

            Button {
                guard let nextOrder = HolmListReorderPolicy.swapping(index: index, delta: 1, in: currentOrder) else { return }
                commitReorder(nextOrder: nextOrder, sortEntity: sortEntity, sortField: sortField)
            } label: {
                Image(systemName: "arrow.down")
                    .font(.caption2.weight(.semibold))
                    .frame(width: 22, height: 22)
            }
            .buttonStyle(.borderless)
            .disabled(!canMoveDown)
            .accessibilityLabel(isEn ? "Move down" : "下移")
        }
    }

    @MainActor
    private func commitReorder(
        nextOrder: [String],
        sortEntity: String,
        sortField: String
    ) {
        HolmSensoryEngine.shared.play(.tick)
        HolmReducedMotion.perform(.snappy(duration: 0.20), reduceMotion: reduceMotion) {
            optimisticOrderIds = nextOrder
        }
        isCommittingReorder = true
        Task { @MainActor in
            let ok = await context.store.reorderRecords(
                entity: sortEntity,
                sortField: sortField,
                orderedRecordIds: nextOrder
            )
            if !ok {
                HolmReducedMotion.perform(.snappy(duration: 0.20), reduceMotion: reduceMotion) {
                    optimisticOrderIds = nil
                }
            }
            isCommittingReorder = false
        }
    }
}

/// Item 129 / R5-F01 (Apple): wraps the tappable main body of a record row in a native plain `Button`
/// when the row has an `on_tap` action, so the accessibility tree exposes an `AXButton` with `AXPress`
/// (VoiceOver, keyboard focus, background `AXPress`). Rows without `on_tap` stay static content.
struct HolmRecordRowTapWrapper<Content: View>: View {
    let isButton: Bool
    let action: () -> Void
    let content: Content

    init(isButton: Bool, action: @escaping () -> Void, @ViewBuilder content: () -> Content) {
        self.isButton = isButton
        self.action = action
        self.content = content()
    }

    var body: some View {
        if isButton {
            Button(action: action) {
                content.contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        } else {
            content
        }
    }
}

public struct HolmRecordRowView: View {
    public let node: FlatResolvedNode
    public let props: RecordRowProps
    public let context: RenderContext

    @State private var isRowHovered: Bool = false
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(node: FlatResolvedNode, props: RecordRowProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    /// How the main row body is exposed to the accessibility tree.
    public enum TapStyle: Equatable, Sendable {
        /// `on_tap` present: native plain `Button` (`AXButton` + `AXPress`).
        case nativeButton
        /// No `on_tap`: static, non-interactive row content.
        case staticRow
    }

    nonisolated public static func tapStyle(for props: RecordRowProps) -> TapStyle {
        props.onTapAction != nil ? .nativeButton : .staticRow
    }

    /// The action a primary press (click or `AXPress`) triggers, or `nil` when blocked
    /// (ghost preview / selection mode) or when the row has no `on_tap`.
    nonisolated public static func tapAction(for props: RecordRowProps, blocksBusinessInteraction: Bool) -> ActionInvocation? {
        guard !blocksBusinessInteraction else { return nil }
        return props.onTapAction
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
        let isTabooRow = badgeTone == .critical
            || props.badge == "禁忌"
            || props.badge?.lowercased() == "avoid"
            || props.badge?.lowercased() == "taboo"
        let isNordicLedgerRow = theme.usesNordicLedgerRules && (themeSpec.typography == .mono || context.store.currentIslandId == "daily_ledger")

        let hasTap = Self.tapStyle(for: props) == .nativeButton
        let performTap: () -> Void = {
            guard let action = Self.tapAction(for: props, blocksBusinessInteraction: context.blocksBusinessInteraction) else { return }
            Task {
                await context.triggerAction(action)
            }
        }

        let rowContent: AnyView = if let layout = props.cardLayout {
            AnyView(
                HolmRecordRowTapWrapper(isButton: hasTap, action: performTap) {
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
                }
            )
        } else {
            AnyView(VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                HolmRecordRowTapWrapper(isButton: hasTap, action: performTap) {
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
                            .font(.system(.subheadline, design: (themeSpec.style == .swissBrutal || isNordicLedgerRow) ? .monospaced : theme.bodyFontDesign, weight: .semibold).monospacedDigit())
                            .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                            .multilineTextAlignment(.trailing)
                    }

                    if props.onTapAction != nil {
                        Image(systemName: "chevron.right")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(usesCustomTheme ? theme.textTertiaryColor : Color.secondary.opacity(0.6))
                    }
                  }
                }

                if !context.isPreviewMode, (props.onDeleteAction != nil || props.onTapAction != nil) {
                    #if os(macOS)
                    if isRowHovered {
                        HStack(spacing: 2) {
                            if let del = props.onDeleteAction {
                                Button(role: .destructive) {
                                    guard !context.blocksBusinessInteraction else { return }
                                    Task {
                                        await context.triggerAction(del)
                                    }
                                } label: {
                                    Image(systemName: "trash")
                                        .font(.caption)
                                        .foregroundStyle(usesCustomTheme ? DesignTokens.toneColor(.critical, theme: theme).opacity(0.85) : .red.opacity(0.8))
                                        .frame(width: 24, height: 24)
                                        .background(Color.red.opacity(0.08), in: RoundedRectangle(cornerRadius: 6))
                                }
                                .buttonStyle(.plain)
                                .allowsHitTesting(!context.isSelectionMode)
                                .accessibilityLabel(HolmKitL10n.pick(en: "Delete", zhHans: "删除"))
                                .help(HolmKitL10n.pick(en: "Delete this entry", zhHans: "删除此记录"))
                            }

                            Menu {
                                if let tap = props.onTapAction {
                                    Button {
                                        Task { await context.triggerAction(tap) }
                                    } label: {
                                        Label(HolmKitL10n.pick(en: "Edit", zhHans: "编辑"), systemImage: "pencil")
                                    }
                                }
                                if let del = props.onDeleteAction {
                                    Button(role: .destructive) {
                                        Task { await context.triggerAction(del) }
                                    } label: {
                                        Label(HolmKitL10n.pick(en: "Delete", zhHans: "删除"), systemImage: "trash")
                                    }
                                }
                            } label: {
                                Image(systemName: "ellipsis")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(DesignTokens.Brand.inkSecondary)
                                    .frame(width: 24, height: 24)
                                    .background(DesignTokens.Brand.pineMist.opacity(0.7), in: RoundedRectangle(cornerRadius: 6))
                            }
                            .menuStyle(.borderlessButton)
                            .menuIndicator(.hidden)
                            .fixedSize()
                            .allowsHitTesting(!context.isSelectionMode)
                            .accessibilityLabel(HolmKitL10n.pick(en: "Row actions", zhHans: "记录操作"))
                        }
                        .transition(.opacity)
                    }
                    #else
                    Menu {
                        if let tap = props.onTapAction {
                            Button {
                                Task { await context.triggerAction(tap) }
                            } label: {
                                Label(HolmKitL10n.pick(en: "Edit", zhHans: "编辑"), systemImage: "pencil")
                            }
                        }
                        if let del = props.onDeleteAction {
                            Button(role: .destructive) {
                                Task { await context.triggerAction(del) }
                            } label: {
                                Label(HolmKitL10n.pick(en: "Delete", zhHans: "删除"), systemImage: "trash")
                            }
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(DesignTokens.Brand.inkSecondary)
                            .frame(width: 28, height: 28)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .allowsHitTesting(!context.isSelectionMode)
                    .accessibilityLabel(HolmKitL10n.pick(en: "Row actions", zhHans: "记录操作"))
                    #endif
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
        .overlay(alignment: .leading) {
            if isTabooRow {
                RoundedRectangle(cornerRadius: 2)
                    .fill(HolmRGB(hex: theme.isDark ? "#F87171" : "#C62E24").color)
                    .frame(width: 3.5)
                    .padding(.vertical, 4)
                    .padding(.leading, 1)
            }
        }
        .overlay(alignment: .bottom) {
            if isNordicLedgerRow && !isTabooRow {
                Rectangle()
                    .fill(theme.borderColor.opacity(0.8))
                    .frame(height: 1)
            }
        }
        .overlay(
            RoundedRectangle(cornerRadius: rowRadius)
                .strokeBorder(
                    isTabooRow
                        ? HolmRGB(hex: theme.isDark ? "#F87171" : "#C62E24").color.opacity(0.45)
                        : (usesCustomTheme ? theme.borderColor.opacity(themeSpec.style == .swissBrutal || themeSpec.style == .einkMono ? 0.9 : 0.55) : (props.variant == .ticket ? badgeColor.opacity(0.45) : .clear)),
                    style: props.variant == .ticket
                        ? StrokeStyle(lineWidth: 1, dash: [4, 3])
                        : StrokeStyle(lineWidth: isTabooRow ? 1 : (usesCustomTheme ? max(0.75, min(theme.borderWidth, 1.5)) : 0))
                )
        ))
        }

        rowContent
            .contentShape(Rectangle())
            #if os(macOS)
            .onHover { hovering in
                withAnimation(.easeOut(duration: 0.12)) {
                    isRowHovered = hovering
                }
            }
            #endif
            .onTapGesture {
                guard !context.blocksBusinessInteraction, let action = props.onTapAction else { return }
                Task {
                    await context.triggerAction(action)
                }
            }
            .allowsHitTesting(!context.isSelectionMode)
            .contextMenu {
                if !context.blocksBusinessInteraction {
                    let resolvedRecordId: String? = {
                        if let id = props.onTapAction?.args["record_id"]?.stringValue, !id.isEmpty {
                            return id
                        }
                        if let id = props.onDeleteAction?.args["record_id"]?.stringValue, !id.isEmpty {
                            return id
                        }
                        if !props.recordKey.isEmpty {
                            return props.recordKey
                        }
                        if let hashIdx = node.renderId.lastIndex(of: "#") {
                            let suffix = String(node.renderId[node.renderId.index(after: hashIdx)...])
                            return suffix.isEmpty ? nil : suffix
                        }
                        return nil
                    }()
                    if let tap = props.onTapAction {
                        Button {
                            Task { await context.triggerAction(tap) }
                        } label: {
                            Label(HolmKitL10n.isEnglish() ? "Edit" : "编辑", systemImage: "pencil")
                        }
                    }
                    if let focusHandler = context.onFocusRecord, let recordId = resolvedRecordId {
                        Button {
                            focusHandler(node.irNodeId, recordId, props.title)
                        } label: {
                            Label(
                                HolmKitL10n.isEnglish() ? "Ask AI about this entry" : "用 AI 处理这条记录",
                                systemImage: "sparkles"
                            )
                        }
                    }
                    if let del = props.onDeleteAction {
                        Button(role: .destructive) {
                            Task { await context.triggerAction(del) }
                        } label: {
                            Label(HolmKitL10n.isEnglish() ? "Delete" : "删除", systemImage: "trash")
                        }
                    }
                    if let handler = context.onRequestAiModify {
                        Divider()
                        Button {
                            handler(node.irNodeId, nil)
                        } label: {
                            Label(
                                HolmKitL10n.isEnglish() ? "Edit list layout with AI" : "AI 修改此列表样式",
                                systemImage: "sparkles"
                            )
                        }
                    }
                }
            }
    }
}

public struct HolmEmptyStateView: View {
    public let props: EmptyStateProps
    public let context: RenderContext
    public let parentUnfilteredTotalCount: UInt32?

    @State private var starterPageIndex: Int = 0
    @Environment(\.holmFormPrefillCoordinator) private var formPrefillCoordinator
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        props: EmptyStateProps,
        context: RenderContext,
        parentUnfilteredTotalCount: UInt32? = nil
    ) {
        self.props = props
        self.context = context
        self.parentUnfilteredTotalCount = parentUnfilteredTotalCount
    }

    private var isEn: Bool { HolmKitL10n.isEnglish() }

    private var showsStarterPrompts: Bool {
        HolmStarterPromptPolicy.shouldShow(
            starterPrompts: props.starterPrompts,
            parentUnfilteredTotalCount: parentUnfilteredTotalCount
        )
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default

        if showsStarterPrompts {
            starterPromptsView(theme: theme, usesCustomTheme: usesCustomTheme)
        } else {
            standardEmptyStateView(theme: theme, usesCustomTheme: usesCustomTheme)
        }
    }

    @ViewBuilder
    private func starterPromptsView(
        theme: HolmResolvedTheme,
        usesCustomTheme: Bool
    ) -> some View {
        let visibleItems = HolmStarterPromptPolicy.visibleSlice(
            from: props.starterPrompts,
            pageIndex: starterPageIndex
        )
        let hasMultiplePages = HolmStarterPromptPolicy.pageCount(totalCount: props.starterPrompts.count) > 1
        let cornerRadius = usesCustomTheme ? theme.radiusMD : DesignTokens.Radius.md
        let containerFill = usesCustomTheme ? theme.subtleColor : CapturePackPalette.warmPaperFill(for: colorScheme)
        let containerBorder = usesCustomTheme ? theme.borderColor : CapturePackPalette.warmPaperBorder(for: colorScheme)

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
            HStack(alignment: .firstTextBaseline, spacing: DesignTokens.Spacing.sm) {
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Image(systemName: IconRegistry.symbolName(for: props.icon))
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(usesCustomTheme ? theme.accentColor : context.accentColor)
                        Text(props.title)
                            .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .semibold))
                            .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                    }
                    if !props.message.isEmpty {
                        Text(props.message)
                            .font(.system(.caption, design: theme.bodyFontDesign))
                            .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                    }
                }

                Spacer(minLength: 8)

                if hasMultiplePages {
                    Button {
                        HolmSensoryEngine.shared.play(.tick)
                        HolmReducedMotion.perform(.easeOut(duration: 0.18), reduceMotion: reduceMotion) {
                            starterPageIndex = HolmStarterPromptPolicy.nextPageIndex(
                                current: starterPageIndex,
                                totalCount: props.starterPrompts.count
                            )
                        }
                    } label: {
                        HStack(spacing: 4) {
                            Image(systemName: "arrow.triangle.2.circlepath")
                                .font(.caption2.weight(.semibold))
                            Text(isEn ? "More ideas" : "换一批灵感")
                                .font(.caption.weight(.medium))
                        }
                        .foregroundStyle(usesCustomTheme ? theme.accentColor : context.accentColor)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(
                            (usesCustomTheme ? theme.accentColor : context.accentColor).opacity(0.10),
                            in: Capsule()
                        )
                    }
                    .buttonStyle(.plain)
                    .allowsHitTesting(!context.isSelectionMode)
                }
            }

            #if os(macOS)
            LazyVGrid(
                columns: [
                    GridItem(.flexible(), spacing: 10),
                    GridItem(.flexible(), spacing: 10),
                    GridItem(.flexible(), spacing: 10),
                ],
                spacing: 10
            ) {
                ForEach(visibleItems) { item in
                    starterCardButton(item: item, theme: theme, usesCustomTheme: usesCustomTheme)
                }
            }
            #else
            VStack(spacing: 8) {
                ForEach(visibleItems) { item in
                    starterCardButton(item: item, theme: theme, usesCustomTheme: usesCustomTheme)
                }
            }
            #endif

            if (props.actionLabel != nil && props.action != nil) || (!context.isPreviewMode && context.onOpenBatchImport != nil) {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    if let label = props.actionLabel, let action = props.action {
                        Button(label) {
                            guard !context.blocksBusinessInteraction else { return }
                            Task {
                                await context.triggerAction(action)
                            }
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .allowsHitTesting(!context.isSelectionMode)
                    }
                    if !context.isPreviewMode, let onOpenBatchImport = context.onOpenBatchImport {
                        Button {
                            guard !context.blocksBusinessInteraction else { return }
                            onOpenBatchImport()
                        } label: {
                            Label(
                                isEn ? "Paste / Import CSV" : "粘贴或 CSV 批量导入",
                                systemImage: "square.and.arrow.down.on.square"
                            )
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .allowsHitTesting(!context.isSelectionMode)
                    }
                    Spacer(minLength: 0)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(DesignTokens.Spacing.md)
        .background(containerFill, in: RoundedRectangle(cornerRadius: cornerRadius))
        .overlay(
            RoundedRectangle(cornerRadius: cornerRadius)
                .strokeBorder(
                    containerBorder,
                    style: StrokeStyle(lineWidth: 1.2, dash: [5, 4])
                )
        )
    }

    @ViewBuilder
    private func starterCardButton(
        item: PromptStarterItem,
        theme: HolmResolvedTheme,
        usesCustomTheme: Bool
    ) -> some View {
        let cardFill = usesCustomTheme ? theme.cardColor : DesignTokens.surfaceBackground
        let cardBorder = usesCustomTheme ? theme.borderColor.opacity(0.75) : DesignTokens.subtleBorder
        let accent = usesCustomTheme ? theme.accentColor : context.accentColor

        Button {
            guard !context.blocksBusinessInteraction else { return }
            HolmSensoryEngine.shared.play(.tick)
            let prefillValues = item.parsedPrefillValues()
            if let targetFormId = item.targetFormId, !targetFormId.isEmpty {
                formPrefillCoordinator?.dispatch(
                    targetFormId: targetFormId,
                    prefillValues: prefillValues,
                    promptTitle: item.title
                )
            } else if let fallbackAction = props.action {
                Task {
                    await context.triggerAction(fallbackAction)
                }
            }
        } label: {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 6) {
                    if let badge = item.badge, !badge.isEmpty {
                        Text(badge)
                            .font(.caption2.weight(.medium))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(accent.opacity(0.12), in: Capsule())
                            .foregroundStyle(accent)
                    }
                    Spacer(minLength: 0)
                    Image(systemName: "arrow.up.right")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }

                Text(item.title)
                    .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .semibold))
                    .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                    .multilineTextAlignment(.leading)
                    .lineLimit(2)

                if let hint = item.hint, !hint.isEmpty {
                    Text(hint)
                        .font(.system(.caption, design: theme.bodyFontDesign))
                        .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                        .multilineTextAlignment(.leading)
                        .lineLimit(2)
                }

                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(DesignTokens.Spacing.sm)
            .background(cardFill, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                    .strokeBorder(cardBorder, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .allowsHitTesting(!context.isSelectionMode)
    }

    @ViewBuilder
    private func standardEmptyStateView(
        theme: HolmResolvedTheme,
        usesCustomTheme: Bool
    ) -> some View {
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
                                isEn ? "Paste / Import CSV" : "粘贴或 CSV 批量导入",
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
