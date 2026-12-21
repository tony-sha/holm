import SwiftUI

// MARK: - Safe Bounded `tone_expr` Evaluator (<= 256 B)

/// Lightweight runtime evaluator for simple row/node `tone_expr` strings.
/// Supports literal tone names and simple ternaries (`field > 300 ? 'critical' : 'positive'`).
/// Never evaluates arbitrary code; strictly bounded to `holmMaxToneExprBytes` (256 B).
public enum HolmToneExprEvaluator {
    public static func evaluate(
        _ rawExpr: String?,
        values: [String: String] = [:],
        fallback: SemanticTone = .neutral
    ) -> SemanticTone {
        guard let raw = rawExpr?.trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty,
              raw.utf8.count <= holmMaxToneExprBytes else {
            return fallback
        }
        // Direct tone literal ("neutral" | "accent" | "positive" | "warning" | "critical" | "danger")
        if let direct = SemanticTone.fromExprString(raw.trimmingCharacters(in: CharacterSet(charactersIn: "'\""))) {
            return direct
        }
        // Simple ternary: cond ? trueBranch : falseBranch
        if let qIdx = raw.firstIndex(of: "?"),
           let cIdx = raw[qIdx...].firstIndex(of: ":") {
            let cond = raw[..<qIdx].trimmingCharacters(in: .whitespaces)
            let yesRaw = raw[raw.index(after: qIdx)..<cIdx].trimmingCharacters(in: .whitespaces)
            let noRaw = raw[raw.index(after: cIdx)...].trimmingCharacters(in: .whitespaces)
            let chosen = evalCondition(cond, values: values) ? yesRaw : noRaw
            return evaluate(chosen, values: values, fallback: fallback)
        }
        return fallback
    }

    private static func evalCondition(_ cond: String, values: [String: String]) -> Bool {
        let ops = [">=", "<=", "!=", "==", ">", "<"]
        for op in ops {
            if let range = cond.range(of: op) {
                let lhsStr = resolveToken(String(cond[..<range.lowerBound]), values: values)
                let rhsStr = resolveToken(String(cond[range.upperBound...]), values: values)
                if let l = Double(lhsStr), let r = Double(rhsStr), l.isFinite, r.isFinite {
                    switch op {
                    case ">=": return l >= r
                    case "<=": return l <= r
                    case ">": return l > r
                    case "<": return l < r
                    case "==": return l == r
                    case "!=": return l != r
                    default: return false
                    }
                }
                switch op {
                case "==": return lhsStr == rhsStr
                case "!=": return lhsStr != rhsStr
                default: return false
                }
            }
        }
        return false
    }

    private static func resolveToken(_ raw: String, values: [String: String]) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            .trimmingCharacters(in: CharacterSet(charactersIn: "'\""))
        if let direct = values[trimmed] { return direct }
        if trimmed.hasPrefix("item."), let mapped = values[String(trimmed.dropFirst(5))] {
            return mapped
        }
        return trimmed
    }
}

// MARK: - Orthogonal NodeStyle Modifier (6 axes + Reduced Motion)

/// Applies all orthogonal modifiers of IR v1.0 `NodeStyle` (`surface` incl. `inverted`,
/// `emphasis`, `shape` incl. `chamfer`, `pattern`, and `motion` strictly gated by `HolmReducedMotion`).
public struct HolmNodeStyleModifier: ViewModifier {
    public let style: NodeStyle?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var motionPhase = false

    public init(style: NodeStyle?) {
        self.style = style
    }

    public func body(content: Content) -> some View {
        guard let style, !style.isDefault else {
            return AnyView(content)
        }
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let corner: CGFloat = switch style.shape {
        case .themeDefault: theme.radiusMD
        case .sharp: 0
        case .rounded: 16
        case .pill: 999
        case .chamfer: 6
        }
        let isInverted = style.surface == .inverted
        let fgOverride: Color? = isInverted ? theme.surfaceColor : nil

        let styled = content
            .foregroundStyle(fgOverride ?? Color.primary)
            .padding(style.emphasis == .hero ? 4 : 0)
            .background {
                ZStack {
                    switch style.surface {
                    case .inherit:
                        Color.clear
                    case .card:
                        RoundedRectangle(cornerRadius: corner).fill(theme.cardColor)
                    case .tinted:
                        RoundedRectangle(cornerRadius: corner).fill(theme.accentColor.opacity(theme.isDark ? 0.16 : 0.09))
                    case .translucent:
                        RoundedRectangle(cornerRadius: corner).fill(.ultraThinMaterial)
                    case .outlined:
                        RoundedRectangle(cornerRadius: corner).fill(Color.clear)
                    case .inverted:
                        RoundedRectangle(cornerRadius: corner).fill(theme.textPrimaryColor)
                    }
                    if style.pattern != .none {
                        HolmPatternBackgroundView(
                            pattern: style.pattern,
                            tint: isInverted ? theme.surfaceColor : theme.textPrimaryColor,
                            isDark: theme.isDark
                        )
                        .clipShape(RoundedRectangle(cornerRadius: corner))
                    }
                }
            }
            .overlay {
                if style.surface == .outlined {
                    RoundedRectangle(cornerRadius: corner)
                        .strokeBorder(theme.borderColor, lineWidth: max(1, theme.borderWidth))
                } else if style.shape == .chamfer {
                    RoundedRectangle(cornerRadius: corner)
                        .strokeBorder(theme.borderColor.opacity(0.6), lineWidth: 1)
                }
            }
            .shadow(
                color: emphasisShadowColor(style.emphasis, theme: theme),
                radius: emphasisShadowRadius(style.emphasis),
                y: emphasisShadowY(style.emphasis)
            )
            .opacity(style.emphasis == .subtle ? 0.86 : 1.0)
            .offset(y: (!reduceMotion && style.motion == .float && motionPhase) ? -3 : 0)
            .scaleEffect((!reduceMotion && style.motion == .pulse && motionPhase) ? 1.015 : 1.0)
            .onAppear {
                guard !reduceMotion else { return }
                switch style.motion {
                case .none:
                    break
                case .spring:
                    HolmReducedMotion.perform(.spring(response: 0.45, dampingFraction: 0.72), reduceMotion: reduceMotion) {
                        motionPhase = true
                    }
                case .float:
                    withAnimation(.easeInOut(duration: 2.8).repeatForever(autoreverses: true)) {
                        motionPhase = true
                    }
                case .pulse:
                    withAnimation(.easeInOut(duration: 2.0).repeatForever(autoreverses: true)) {
                        motionPhase = true
                    }
                }
            }

        return AnyView(styled)
    }

    private func emphasisShadowColor(_ emphasis: NodeEmphasis, theme: HolmResolvedTheme) -> Color {
        switch emphasis {
        case .subtle, .default: return .clear
        case .elevated: return Color.black.opacity(theme.isDark ? 0.34 : 0.09)
        case .hero: return theme.accentColor.opacity(theme.isDark ? 0.24 : 0.14)
        }
    }

    private func emphasisShadowRadius(_ emphasis: NodeEmphasis) -> CGFloat {
        switch emphasis {
        case .subtle, .default: return 0
        case .elevated: return 10
        case .hero: return 16
        }
    }

    private func emphasisShadowY(_ emphasis: NodeEmphasis) -> CGFloat {
        switch emphasis {
        case .subtle, .default: return 0
        case .elevated: return 4
        case .hero: return 6
        }
    }
}

public extension View {
    func holmNodeStyle(_ style: NodeStyle?) -> some View {
        modifier(HolmNodeStyleModifier(style: style))
    }
}

// MARK: - 5 Macro Page Archetypes (IR v1.0)

/// Renders the children of a `Page` node according to one of the 5 curated IR v1.0 macro archetypes:
/// `HeroCockpit` / `EditorialMagazine` / `ArtifactCard` / `JourneyPath` / `WorkbenchSplit`.
public struct HolmArchetypeLayoutView: View {
    public let archetype: PageArchetype
    public let children: [FlatResolvedNode]
    public let childContext: RenderContext
    public let isWide: Bool
    public let spacing: CGFloat

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(
        archetype: PageArchetype,
        children: [FlatResolvedNode],
        childContext: RenderContext,
        isWide: Bool,
        spacing: CGFloat
    ) {
        self.archetype = archetype
        self.children = children
        self.childContext = childContext
        self.isWide = isWide
        self.spacing = spacing
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)

        switch archetype {
        case .heroCockpit:
            heroCockpitBody
        case .editorialMagazine:
            editorialMagazineBody(theme: theme)
        case .artifactCard:
            artifactCardBody
        case .journeyPath:
            journeyPathBody(theme: theme)
        case .workbenchSplit:
            workbenchSplitBody
        }
    }

    private var heroCockpitBody: some View {
        VStack(alignment: .leading, spacing: spacing) {
            if let hero = children.first {
                ArenaNodeView(node: hero, context: childContext)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            let rest = Array(children.dropFirst())
            if isWide && rest.count >= 2 {
                HStack(alignment: .top, spacing: spacing) {
                    LazyVStack(alignment: .leading, spacing: spacing) {
                        ForEach(Array(rest.enumerated()).filter { $0.offset.isMultiple(of: 2) }, id: \.element.renderId) { _, child in
                            ArenaNodeView(node: child, context: childContext)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .topLeading)

                    LazyVStack(alignment: .leading, spacing: spacing) {
                        ForEach(Array(rest.enumerated()).filter { !$0.offset.isMultiple(of: 2) }, id: \.element.renderId) { _, child in
                            ArenaNodeView(node: child, context: childContext)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .topLeading)
                }
            } else {
                ForEach(rest, id: \.renderId) { child in
                    ArenaNodeView(node: child, context: childContext)
                }
            }
        }
    }

    private func editorialMagazineBody(theme: HolmResolvedTheme) -> some View {
        let splitIdx = max(1, (children.count * 2) / 3)
        let mainNodes = isWide && children.count > 2 ? Array(children.prefix(splitIdx)) : children
        let marginNodes = isWide && children.count > 2 ? Array(children.dropFirst(splitIdx)) : []

        return Group {
            if isWide && !marginNodes.isEmpty {
                HStack(alignment: .top, spacing: spacing * 1.5) {
                    LazyVStack(alignment: .leading, spacing: spacing * 1.15) {
                        ForEach(mainNodes, id: \.renderId) { child in
                            ArenaNodeView(node: child, context: childContext)
                        }
                    }
                    .frame(maxWidth: 720, alignment: .topLeading)

                    VStack(alignment: .leading, spacing: spacing) {
                        HolmThemedDivider(theme: theme)
                        ForEach(marginNodes, id: \.renderId) { child in
                            ArenaNodeView(node: child, context: childContext)
                        }
                    }
                    .frame(width: 240, alignment: .topLeading)
                }
                .frame(maxWidth: .infinity, alignment: .center)
            } else {
                LazyVStack(alignment: .leading, spacing: spacing * 1.15) {
                    ForEach(children, id: \.renderId) { child in
                        ArenaNodeView(node: child, context: childContext)
                    }
                }
                .frame(maxWidth: 720, alignment: .leading)
                .frame(maxWidth: .infinity, alignment: .center)
            }
        }
    }

    private var artifactCardBody: some View {
        LazyVStack(alignment: .center, spacing: spacing) {
            ForEach(children, id: \.renderId) { child in
                ArenaNodeView(node: child, context: childContext)
                    .frame(maxWidth: 640, alignment: .leading)
            }
        }
        .frame(maxWidth: .infinity, alignment: .center)
    }

    private func journeyPathBody(theme: HolmResolvedTheme) -> some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            ForEach(Array(children.enumerated()), id: \.element.renderId) { idx, child in
                HStack(alignment: .top, spacing: DesignTokens.Spacing.md) {
                    VStack(spacing: 0) {
                        Circle()
                            .fill(idx == 0 ? theme.accentColor : theme.borderColor)
                            .frame(width: 10, height: 10)
                            .padding(.top, 8)
                        if idx + 1 < children.count {
                            Rectangle()
                                .fill(theme.borderColor.opacity(0.65))
                                .frame(width: 2)
                                .frame(maxHeight: .infinity)
                        }
                    }
                    .frame(width: 14)

                    ArenaNodeView(node: child, context: childContext)
                        .padding(.bottom, spacing)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
    }

    private var workbenchSplitBody: some View {
        let sideNodes = children.count > 1 ? [children[0]] : []
        let mainNodes = children.count > 1 ? Array(children.dropFirst()) : children

        return Group {
            if isWide && !sideNodes.isEmpty {
                HStack(alignment: .top, spacing: spacing) {
                    LazyVStack(alignment: .leading, spacing: spacing) {
                        ForEach(sideNodes, id: \.renderId) { child in
                            ArenaNodeView(node: child, context: childContext)
                        }
                    }
                    .frame(width: 260, alignment: .topLeading)

                    LazyVStack(alignment: .leading, spacing: spacing) {
                        ForEach(mainNodes, id: \.renderId) { child in
                            ArenaNodeView(node: child, context: childContext)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .topLeading)
                }
            } else {
                LazyVStack(alignment: .leading, spacing: spacing) {
                    ForEach(children, id: \.renderId) { child in
                        ArenaNodeView(node: child, context: childContext)
                    }
                }
            }
        }
    }
}
