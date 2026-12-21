import SwiftUI

/// Bounded micro-atom card layout renderer (IR v1.0).
/// Strictly enforces `depth <= 3`, container children `<= 6`, and total node budget `<= 16`.
public struct HolmMicroAtomView: View {
    public let root: MicroAtomNode
    public let fieldValues: [String: String]
    public let sparkData: [String: [Double]]
    public let fallbackTone: SemanticTone
    public let thumbnailLoader: ((String) -> Data?)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(
        root: MicroAtomNode,
        fieldValues: [String: String] = [:],
        sparkData: [String: [Double]] = [:],
        fallbackTone: SemanticTone = .neutral,
        thumbnailLoader: ((String) -> Data?)? = nil
    ) {
        self.root = root
        self.fieldValues = fieldValues
        self.sparkData = sparkData
        self.fallbackTone = fallbackTone
        self.thumbnailLoader = thumbnailLoader
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        var remaining = holmMaxMicroAtomNodes
        renderNode(root, depth: 1, remaining: &remaining, theme: theme)
    }

    /// Interpolates safe `{{item.<field>}}` placeholders using `fieldValues`.
    public static func interpolate(_ template: String, with values: [String: String]) -> String {
        guard template.contains("{{") else { return template }
        var out = template
        for (key, value) in values {
            out = out.replacingOccurrences(of: "{{item.\(key)}}", with: value)
            out = out.replacingOccurrences(of: "{{\(key)}}", with: value)
        }
        return out
    }

    private func renderNode(
        _ node: MicroAtomNode,
        depth: Int,
        remaining: inout Int,
        theme: HolmResolvedTheme
    ) -> AnyView {
        guard depth <= holmMaxMicroAtomDepth, remaining > 0 else {
            return AnyView(EmptyView())
        }
        remaining -= 1

        switch node {
        case let .row(spacing, children):
            let clamped = Array(children.prefix(holmMaxMicroAtomChildren))
            var built: [AnyView] = []
            for child in clamped {
                built.append(renderNode(child, depth: depth + 1, remaining: &remaining, theme: theme))
            }
            return AnyView(
                HStack(alignment: .center, spacing: CGFloat(spacing ?? 6)) {
                    ForEach(Array(built.enumerated()), id: \.offset) { _, view in
                        view
                    }
                }
            )

        case let .col(spacing, children):
            let clamped = Array(children.prefix(holmMaxMicroAtomChildren))
            var built: [AnyView] = []
            for child in clamped {
                built.append(renderNode(child, depth: depth + 1, remaining: &remaining, theme: theme))
            }
            return AnyView(
                VStack(alignment: .leading, spacing: CGFloat(spacing ?? 4)) {
                    ForEach(Array(built.enumerated()), id: \.offset) { _, view in
                        view
                    }
                }
            )

        case let .microText(value, style, maxLines, toneExpr):
            let resolved = Self.interpolate(value, with: fieldValues)
            let tone = HolmToneExprEvaluator.evaluate(toneExpr, values: fieldValues, fallback: fallbackTone)
            return AnyView(
                Text(resolved)
                    .font(DesignTokens.font(for: style ?? .caption, design: theme.bodyFontDesign))
                    .foregroundStyle(DesignTokens.toneColor(tone, theme: theme))
                    .lineLimit(Int(min(max(maxLines ?? 1, 1), 3)))
            )

        case let .microBadge(label, icon, toneExpr):
            let resolved = Self.interpolate(label, with: fieldValues)
            let tone = HolmToneExprEvaluator.evaluate(toneExpr, values: fieldValues, fallback: .accent)
            let color = DesignTokens.toneColor(tone, theme: theme)
            return AnyView(
                HStack(spacing: 3) {
                    if let icon {
                        Image(systemName: IconRegistry.symbolName(for: icon))
                            .font(.caption2)
                    }
                    Text(resolved)
                        .font(.system(.caption2, design: theme.bodyFontDesign, weight: .semibold))
                        .lineLimit(1)
                }
                .foregroundStyle(color)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(color.opacity(0.14), in: Capsule())
            )

        case let .microMeter(current, target, kind, toneExpr):
            let currVal = Double(Self.interpolate(current, with: fieldValues)) ?? 0
            let targetVal = max(Double(Self.interpolate(target, with: fieldValues)) ?? 1, 1e-6)
            let ratio = min(max(currVal.isFinite ? currVal / targetVal : 0, 0), 1)
            let tone = HolmToneExprEvaluator.evaluate(toneExpr, values: fieldValues, fallback: .accent)
            let color = DesignTokens.toneColor(tone, theme: theme)
            return AnyView(microMeterView(ratio: ratio, kind: kind ?? .bar, color: color, theme: theme))

        case let .microThumb(field, aspect):
            let raw = Self.interpolate(field, with: fieldValues)
            let dims: CGSize = switch aspect ?? .square {
            case .square: CGSize(width: 34, height: 34)
            case .portrait: CGSize(width: 28, height: 38)
            case .landscape: CGSize(width: 44, height: 28)
            }
            if VectorAssetsV10.isAllowedSticker(raw) {
                return AnyView(
                    HolmStickerView(stickerId: raw, size: min(dims.width, dims.height))
                        .frame(width: dims.width, height: dims.height)
                )
            }
            if let loader = thumbnailLoader, let data = loader(raw), let img = platformImage(from: data) {
                return AnyView(
                    img
                        .resizable()
                        .scaledToFill()
                        .frame(width: dims.width, height: dims.height)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                )
            }
            return AnyView(
                RoundedRectangle(cornerRadius: 6)
                    .fill(theme.subtleColor)
                    .frame(width: dims.width, height: dims.height)
                    .overlay(
                        Image(systemName: "photo")
                            .font(.caption2)
                            .foregroundStyle(theme.textTertiaryColor)
                    )
            )

        case let .microSpark(data, mark, toneExpr):
            let series = sparkData[data] ?? []
            let tone = HolmToneExprEvaluator.evaluate(toneExpr, values: fieldValues, fallback: .accent)
            let color = DesignTokens.toneColor(tone, theme: theme)
            return AnyView(MicroSparkCanvas(values: series, mark: mark ?? .line, color: color))

        case let .microSpacer(weight):
            let w = min(max(Int(weight ?? 1), 1), 4)
            return AnyView(Spacer(minLength: CGFloat(w * 4)))
        }
    }

    @ViewBuilder
    private func microMeterView(
        ratio: Double,
        kind: MicroMeterKind,
        color: Color,
        theme: HolmResolvedTheme
    ) -> some View {
        switch kind {
        case .bar:
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule().fill(color.opacity(0.16))
                    Capsule().fill(color).frame(width: max(0, proxy.size.width * ratio))
                }
            }
            .frame(minWidth: 44, maxWidth: 96, maxHeight: 6)
            .frame(height: 6)
        case .ring:
            ZStack {
                Circle().stroke(color.opacity(0.18), lineWidth: 3)
                Circle()
                    .trim(from: 0, to: ratio)
                    .stroke(color, style: StrokeStyle(lineWidth: 3, lineCap: .round))
                    .rotationEffect(.degrees(-90))
            }
            .frame(width: 18, height: 18)
        case .dots:
            HStack(spacing: 3) {
                ForEach(0..<5, id: \.self) { idx in
                    Circle()
                        .fill(Double(idx + 1) / 5.0 <= ratio + 0.05 ? color : theme.gridLineColor)
                        .frame(width: 5, height: 5)
                }
            }
        }
    }

    private func platformImage(from data: Data) -> Image? {
        #if os(macOS)
        guard let ns = NSImage(data: data) else { return nil }
        return Image(nsImage: ns)
        #else
        guard let ui = UIImage(data: data) else { return nil }
        return Image(uiImage: ui)
        #endif
    }
}

/// Compact inline sparkline Canvas used by both `MicroAtomNode.microSpark` and `MetricCard(variant: .spark)`.
public struct MicroSparkCanvas: View {
    public let values: [Double]
    public let mark: SparkMark
    public let color: Color

    public init(values: [Double], mark: SparkMark = .line, color: Color = .accentColor) {
        self.values = values
        self.mark = mark
        self.color = color
    }

    public var body: some View {
        let finite = values.filter(\.isFinite)
        Canvas { ctx, size in
            guard !finite.isEmpty else { return }
            let lo = finite.min() ?? 0
            let hi = max(finite.max() ?? 1, lo + 1e-6)
            let span = hi - lo

            func x(_ i: Int) -> CGFloat {
                finite.count == 1 ? size.width / 2 : size.width * CGFloat(i) / CGFloat(finite.count - 1)
            }
            func y(_ v: Double) -> CGFloat {
                size.height - 2 - (size.height - 4) * CGFloat((v - lo) / span)
            }

            switch mark {
            case .bar:
                let barW = max(2, size.width / CGFloat(finite.count) * 0.65)
                for (i, v) in finite.enumerated() {
                    let top = y(v)
                    ctx.fill(Path(roundedRect: CGRect(x: x(i) - barW / 2, y: top, width: barW, height: max(2, size.height - top)), cornerRadius: 1), with: .color(color))
                }
            case .line, .area:
                var path = Path()
                for (i, v) in finite.enumerated() {
                    let p = CGPoint(x: x(i), y: y(v))
                    if i == 0 { path.move(to: p) } else { path.addLine(to: p) }
                }
                if mark == .area {
                    var area = path
                    area.addLine(to: CGPoint(x: x(finite.count - 1), y: size.height))
                    area.addLine(to: CGPoint(x: x(0), y: size.height))
                    area.closeSubpath()
                    ctx.fill(area, with: .color(color.opacity(0.20)))
                }
                ctx.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: 1.8, lineCap: .round, lineJoin: .round))
            }
        }
        .frame(width: 68, height: 22)
    }
}
