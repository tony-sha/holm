import SwiftUI

/// Native zero-WebView mini-widget rendered inside agent chat bubbles and routine briefings.
///
/// Design invariants:
/// - Renders scalar snapshots only (`< 65_536 B`, strictly zero base64, zero `attachment_id`).
/// - Crisp top-right **`钉到首页`** button triggers deterministic `preparePinMiniWidget`
///   and opens the `✨ 塑岛` sandbox preview for human confirmation (reversible anytime).
/// - Zero engineering jargon in user-visible copy.
public struct MiniWidgetBubbleView: View {
    public let payload: MiniWidgetPayload
    public let accentColor: Color
    public let pinButtonTitle: String?
    public let isPinning: Bool
    public let onPin: ((MiniWidgetPayload) -> Void)?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        payload: MiniWidgetPayload,
        accentColor: Color = .accentColor,
        pinButtonTitle: String? = nil,
        isPinning: Bool = false,
        onPin: ((MiniWidgetPayload) -> Void)? = nil
    ) {
        self.payload = payload
        self.accentColor = accentColor
        self.pinButtonTitle = pinButtonTitle
        self.isPinning = isPinning
        self.onPin = onPin
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    private var resolvedPinTitle: String {
        if let pinButtonTitle, !pinButtonTitle.isEmpty {
            return pinButtonTitle
        }
        return isEnglish ? "Pin to Home" : "钉到首页"
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            headerRow

            switch payload.widgetKind {
            case .metricCard:
                metricContent(payload.metricSnapshot)
            case .visualPlot:
                plotContent(payload.plotSnapshot)
            case .progressBar:
                progressContent(payload.progressSnapshot)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
        .accessibilityElement(children: .contain)
    }

    private var headerRow: some View {
        HStack(alignment: .center, spacing: DesignTokens.Spacing.xs) {
            Image(systemName: iconName)
                .font(.caption.weight(.semibold))
                .foregroundStyle(resolvedTint(for: headerTone))

            Text(payload.title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .lineLimit(1)

            Spacer(minLength: 8)

            if let onPin {
                Button {
                    HolmReducedMotion.perform(.easeOut(duration: 0.16), reduceMotion: reduceMotion) {
                        onPin(payload)
                    }
                } label: {
                    HStack(spacing: 4) {
                        if isPinning {
                            ProgressView()
                                .controlSize(.mini)
                        } else {
                            Image(systemName: "pin")
                                .font(.system(size: 10, weight: .semibold))
                        }
                        Text(resolvedPinTitle)
                            .font(.caption2.weight(.semibold))
                    }
                    .padding(.horizontal, 9)
                    .padding(.vertical, 4)
                    .background(accentColor.opacity(0.12), in: Capsule())
                    .foregroundStyle(accentColor)
                }
                .buttonStyle(.plain)
                .disabled(isPinning)
                .accessibilityLabel(resolvedPinTitle)
            }
        }
    }

    private var iconName: String {
        switch payload.widgetKind {
        case .metricCard: return "number.square"
        case .visualPlot: return "chart.bar.xaxis"
        case .progressBar: return "gauge.with.needle"
        }
    }

    private var headerTone: SemanticTone {
        switch payload.widgetKind {
        case .metricCard: return payload.metricSnapshot.tone
        case .visualPlot: return payload.plotSnapshot.tone
        case .progressBar: return payload.progressSnapshot.tone
        }
    }

    private func resolvedTint(for tone: SemanticTone) -> Color {
        switch tone {
        case .accent: return accentColor
        case .neutral: return .secondary
        case .positive, .warning, .critical:
            return DesignTokens.toneColor(tone)
        }
    }

    // MARK: - Metric Card

    private func metricContent(_ snapshot: MiniWidgetMetricSnapshot) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(snapshot.value)
                .font(.system(size: 28, weight: .bold, design: .rounded).monospacedDigit())
                .foregroundStyle(.primary)
                .lineLimit(1)
                .minimumScaleFactor(0.7)

            if let subtitle = snapshot.subtitle, !subtitle.isEmpty {
                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
        }
    }

    // MARK: - Visual Plot (Pure SwiftUI Canvas, zero WebView)

    private func plotContent(_ snapshot: MiniWidgetPlotSnapshot) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            if snapshot.points.isEmpty {
                Text(isEnglish ? "No chart data yet" : "暂无可视化数据")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 72, alignment: .center)
            } else {
                let tint = resolvedTint(for: snapshot.tone)
                Canvas { context, size in
                    drawPlot(context: context, size: size, snapshot: snapshot, tint: tint)
                }
                .frame(height: 92)
                .accessibilityLabel(plotAccessibilitySummary(snapshot))

                HStack(spacing: 4) {
                    if let first = snapshot.points.first {
                        Text(first.x)
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 4)
                    if let refLabel = snapshot.referenceLabel, !refLabel.isEmpty {
                        Text(refLabel)
                            .font(.caption2.weight(.medium))
                            .foregroundStyle(DesignTokens.toneColor(.warning))
                            .lineLimit(1)
                    }
                    Spacer(minLength: 4)
                    if let last = snapshot.points.last, snapshot.points.count > 1 {
                        Text(last.x)
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                    }
                }
            }
        }
    }

    private func drawPlot(
        context: GraphicsContext,
        size: CGSize,
        snapshot: MiniWidgetPlotSnapshot,
        tint: Color
    ) {
        let points = snapshot.points
        guard !points.isEmpty, size.width > 12, size.height > 12 else { return }

        let insetTop: CGFloat = 10
        let insetBottom: CGFloat = 6
        let insetH: CGFloat = 4
        let plotW = max(1, size.width - insetH * 2)
        let plotH = max(1, size.height - insetTop - insetBottom)

        let rawValues = points.map(\.y) + (snapshot.referenceValue.map { [$0] } ?? [])
        let minVal = min(0, rawValues.min() ?? 0)
        let maxVal = max(minVal + 1, rawValues.max() ?? 1)
        let span = max(0.0001, maxVal - minVal)

        func yCoord(_ val: Double) -> CGFloat {
            let ratio = CGFloat((val - minVal) / span)
            return insetTop + plotH * (1 - min(max(ratio, 0), 1))
        }

        // Subtle baseline
        var baseline = Path()
        baseline.move(to: CGPoint(x: insetH, y: yCoord(minVal)))
        baseline.addLine(to: CGPoint(x: size.width - insetH, y: yCoord(minVal)))
        context.stroke(baseline, with: .color(Color.secondary.opacity(0.2)), lineWidth: 1)

        let mark = snapshot.mark.lowercased()
        if mark == "line" || mark == "area" {
            let step = points.count > 1 ? plotW / CGFloat(points.count - 1) : 0
            var linePath = Path()
            var areaPath = Path()
            var peakIndex = 0
            var peakValue = -Double.infinity

            for (idx, pt) in points.enumerated() {
                let x = insetH + (points.count > 1 ? CGFloat(idx) * step : plotW / 2)
                let y = yCoord(pt.y)
                if pt.y > peakValue {
                    peakValue = pt.y
                    peakIndex = idx
                }
                if idx == 0 {
                    linePath.move(to: CGPoint(x: x, y: y))
                    areaPath.move(to: CGPoint(x: x, y: yCoord(minVal)))
                    areaPath.addLine(to: CGPoint(x: x, y: y))
                } else {
                    linePath.addLine(to: CGPoint(x: x, y: y))
                    areaPath.addLine(to: CGPoint(x: x, y: y))
                }
            }

            if mark == "area" {
                let lastX = insetH + (points.count > 1 ? CGFloat(points.count - 1) * step : plotW / 2)
                areaPath.addLine(to: CGPoint(x: lastX, y: yCoord(minVal)))
                areaPath.closeSubpath()
                context.fill(
                    areaPath,
                    with: .linearGradient(
                        Gradient(colors: [tint.opacity(0.28), tint.opacity(0.02)]),
                        startPoint: CGPoint(x: 0, y: insetTop),
                        endPoint: CGPoint(x: 0, y: insetTop + plotH)
                    )
                )
            }

            context.stroke(
                linePath,
                with: .color(tint),
                style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round)
            )

            // Peak marker
            let peakX = insetH + (points.count > 1 ? CGFloat(peakIndex) * step : plotW / 2)
            let peakY = yCoord(points[peakIndex].y)
            let dotRect = CGRect(x: peakX - 3.5, y: peakY - 3.5, width: 7, height: 7)
            context.fill(Path(ellipseIn: dotRect), with: .color(tint))
        } else {
            let slotW = plotW / CGFloat(points.count)
            let barW = min(28, max(4, slotW * 0.62))
            let baseY = yCoord(minVal)
            let peakVal = points.map(\.y).max() ?? 0

            for (idx, pt) in points.enumerated() {
                let centerX = insetH + slotW * (CGFloat(idx) + 0.5)
                let topY = yCoord(pt.y)
                let height = max(2, baseY - topY)
                if mark == "lollipop" {
                    var stem = Path()
                    stem.move(to: CGPoint(x: centerX, y: baseY))
                    stem.addLine(to: CGPoint(x: centerX, y: topY))
                    context.stroke(stem, with: .color(tint.opacity(0.75)), lineWidth: 2)
                    context.fill(
                        Path(ellipseIn: CGRect(x: centerX - 3.5, y: topY - 3.5, width: 7, height: 7)),
                        with: .color(tint)
                    )
                } else {
                    let rect = CGRect(x: centerX - barW / 2, y: topY, width: barW, height: height)
                    let isPeak = pt.y == peakVal && points.count > 1
                    context.fill(
                        Path(roundedRect: rect, cornerRadius: min(4, barW / 2)),
                        with: .color(isPeak ? tint : tint.opacity(0.45))
                    )
                }
            }
        }

        if let ref = snapshot.referenceValue, ref.isFinite {
            let ry = yCoord(ref)
            var refPath = Path()
            refPath.move(to: CGPoint(x: insetH, y: ry))
            refPath.addLine(to: CGPoint(x: size.width - insetH, y: ry))
            context.stroke(
                refPath,
                with: .color(DesignTokens.toneColor(.warning)),
                style: StrokeStyle(lineWidth: 1.2, dash: [4, 3])
            )
        }
    }

    private func plotAccessibilitySummary(_ snapshot: MiniWidgetPlotSnapshot) -> String {
        let count = snapshot.points.count
        if isEnglish {
            return "\(payload.title), \(count) data points"
        }
        return "\(payload.title)，共 \(count) 个数据点"
    }

    // MARK: - Progress Bar

    private func progressContent(_ snapshot: MiniWidgetProgressSnapshot) -> some View {
        let tint = resolvedTint(for: snapshot.tone)
        let pct = Int((snapshot.ratio * 100).rounded())
        return VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline) {
                Text("\(MiniWidgetPayload.formatCompactNumber(snapshot.current)) / \(MiniWidgetPayload.formatCompactNumber(snapshot.target))")
                    .font(.subheadline.weight(.semibold).monospacedDigit())
                    .foregroundStyle(.primary)
                Spacer()
                Text("\(pct)%")
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .foregroundStyle(tint)
            }

            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule()
                        .fill(tint.opacity(0.14))
                    Capsule()
                        .fill(tint)
                        .frame(width: max(6, geo.size.width * snapshot.ratio))
                }
            }
            .frame(height: 8)
            .clipped()

            if let subtitle = snapshot.subtitle, !subtitle.isEmpty {
                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
    }
}
