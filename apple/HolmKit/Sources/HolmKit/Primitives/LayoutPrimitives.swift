import SwiftUI

public struct HolmPageView: View {
    public let node: FlatResolvedNode
    public let props: PageProps
    public let context: RenderContext

    @State private var isWideLayout: Bool = false
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(node: FlatResolvedNode, props: PageProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let childContext = context.entering(node)
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        // The toolbar lives outside the content tree (system navigation bar): it gets an isolated,
        // selection-free context so its buttons stay usable and never report anchors.
        let toolbarContext = context.with(isSelectionMode: false)
        let segments = DesktopLayoutPlanner.plan(
            pageNode: node,
            props: props,
            arena: context.arena,
            availableWidth: isWideLayout ? DesktopLayoutPlanner.wideLayoutThreshold : 0
        )

        ScrollView {
            LazyVStack(alignment: .leading, spacing: usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg) {
                if usesCustomTheme && theme.spec.banner != .none {
                    HolmAmbientBannerView(theme: theme)
                }
                if let subtitle = props.subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.system(.subheadline, design: theme.bodyFontDesign))
                        .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                        .padding(.horizontal, DesignTokens.Spacing.xs)
                }
                ForEach(Array(segments.enumerated()), id: \.offset) { _, segment in
                    switch segment {
                    case let .fullWidth(child):
                        ArenaNodeView(node: child, context: childContext)
                    case let .twoColumn(left, right):
                        HStack(alignment: .top, spacing: usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg) {
                            LazyVStack(alignment: .leading, spacing: usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg) {
                                ForEach(left, id: \.renderId) { child in
                                    ArenaNodeView(node: child, context: childContext)
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .topLeading)

                            LazyVStack(alignment: .leading, spacing: usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg) {
                                ForEach(right, id: \.renderId) { child in
                                    ArenaNodeView(node: child, context: childContext)
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .topLeading)
                        }
                    }
                }
            }
            .padding(usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg)
        }
        #if os(macOS)
        .onGeometryChange(for: Bool.self) { proxy in
            proxy.size.width >= DesktopLayoutPlanner.wideLayoutThreshold
        } action: { _, isWide in
            isWideLayout = isWide
        }
        #endif
        .background {
            if usesCustomTheme {
                HolmThemeCanvasBackground(theme: theme)
            } else {
                DesignTokens.surfaceBackground
            }
        }
        .scrollContentBackground(usesCustomTheme ? .hidden : .automatic)
        .navigationTitle(props.title)
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                ForEach(props.toolbarIndices.compactMap { context.node(at: $0) }, id: \.renderId) { tbNode in
                    ArenaNodeView(node: tbNode, context: toolbarContext)
                }
            }
        }
    }
}

public struct HolmSectionView: View {
    public let node: FlatResolvedNode
    public let props: SectionProps
    public let context: RenderContext

    @State private var isExpanded: Bool = true
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(node: FlatResolvedNode, props: SectionProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let childContext = context.entering(node)
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            if props.title != nil || props.subtitle != nil || (props.aiEditable && !context.isPreviewMode) {
                HStack(alignment: .firstTextBaseline) {
                    VStack(alignment: .leading, spacing: 2) {
                        if let title = props.title {
                            Text(title)
                                .font(.system(.headline, design: theme.headingFontDesign, weight: themeSpec.style == .swissBrutal ? .heavy : .semibold))
                                .foregroundStyle(usesCustomTheme ? theme.textPrimaryColor : .primary)
                        }
                        if let subtitle = props.subtitle {
                            Text(subtitle)
                                .font(.system(.caption, design: theme.bodyFontDesign))
                                .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                        }
                    }

                    Spacer()

                    if props.aiEditable, !context.isPreviewMode, let handler = context.onRequestAiModify {
                        Button {
                            guard !context.blocksBusinessInteraction else { return }
                            handler(node.irNodeId, nil)
                        } label: {
                            Label("AI 修改", systemImage: "sparkles")
                                .font(.system(.caption, design: theme.bodyFontDesign, weight: .medium))
                                .foregroundStyle(usesCustomTheme ? theme.accentColor : context.accentColor)
                        }
                        .buttonStyle(.plain)
                        .allowsHitTesting(!context.isSelectionMode)
                        .help("针对「\(props.title ?? node.irNodeId)」唤起 Shaper")
                    }

                    if props.collapsible {
                        Button {
                            guard !context.isSelectionMode else { return }
                            withAnimation(.snappy) {
                                isExpanded.toggle()
                            }
                        } label: {
                            Image(systemName: isExpanded ? "chevron.up" : "chevron.down")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                        }
                        .buttonStyle(.plain)
                        .allowsHitTesting(!context.isSelectionMode)
                    }
                }
            }

            if isExpanded {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                    ForEach(context.children(of: node), id: \.renderId) { child in
                        ArenaNodeView(node: child, context: childContext)
                    }
                }
            }
        }
        .padding(usesCustomTheme ? theme.cardPadding : DesignTokens.Spacing.md)
        .modifier(ThemedSectionCardModifier(theme: theme, usesCustomTheme: usesCustomTheme))
        .holmAiModifiable(irNodeId: node.irNodeId, enabled: props.aiEditable, context: context)
    }
}

private struct ThemedSectionCardModifier: ViewModifier {
    let theme: HolmResolvedTheme
    let usesCustomTheme: Bool

    func body(content: Content) -> some View {
        if usesCustomTheme {
            content.holmThemedCard(theme: theme, radius: theme.radiusMD)
        } else {
            content
                .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                        .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                )
        }
    }
}

public struct HolmVStackView: View {
    public let node: FlatResolvedNode
    public let props: StackProps
    public let context: RenderContext

    public init(node: FlatResolvedNode, props: StackProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let childContext = context.entering(node)
        VStack(alignment: horizontalAlignment(props.alignment), spacing: props.spacing ?? DesignTokens.Spacing.sm) {
            ForEach(context.children(of: node), id: \.renderId) { child in
                ArenaNodeView(node: child, context: childContext)
            }
        }
    }

    private func horizontalAlignment(_ align: StackAlignment) -> HorizontalAlignment {
        switch align {
        case .leading, .top: return .leading
        case .center: return .center
        case .trailing, .bottom: return .trailing
        }
    }
}

public struct HolmHStackView: View {
    public let node: FlatResolvedNode
    public let props: StackProps
    public let context: RenderContext

    public init(node: FlatResolvedNode, props: StackProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let childContext = context.entering(node)
        HStack(alignment: verticalAlignment(props.alignment), spacing: props.spacing ?? DesignTokens.Spacing.sm) {
            ForEach(context.children(of: node), id: \.renderId) { child in
                ArenaNodeView(node: child, context: childContext)
            }
        }
    }

    private func verticalAlignment(_ align: StackAlignment) -> VerticalAlignment {
        switch align {
        case .leading, .top: return .top
        case .center: return .center
        case .trailing, .bottom: return .bottom
        }
    }
}
