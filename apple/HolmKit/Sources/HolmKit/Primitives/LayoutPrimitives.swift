import SwiftUI

public struct HolmPageView: View {
    public let node: FlatResolvedNode
    public let props: PageProps
    public let context: RenderContext

    @State private var isWideLayout: Bool = false
    @State private var washiSealIndex: Int = 0
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.holmCrossFilterStore) private var crossFilterStore
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private static let washiSealGlyphs: [String] = ["己", "静", "慢", "醒"]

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
        // Month pager actions belong beside the month subtitle rather than the navigation bar.
        // On compact phones a dense toolbar (e.g. the ledger's prev/next/add plus the root
        // controls) otherwise overflows and iOS drops the principal island-switch capsule.
        let toolbarNodes = props.toolbarIndices.compactMap { context.node(at: $0) }
        let monthPagerNodes = toolbarNodes.filter(Self.isMonthPagerToolbarNode)
        let navigationToolbarNodes = toolbarNodes.filter { !Self.isMonthPagerToolbarNode($0) }
        let showsSubtitleHeader = (props.subtitle?.isEmpty == false)
            || (usesCustomTheme && theme.usesDoubleIndigoFrame)
            || !monthPagerNodes.isEmpty
        let segments = DesktopLayoutPlanner.plan(
            pageNode: node,
            props: props,
            arena: context.arena,
            availableWidth: isWideLayout ? DesktopLayoutPlanner.wideLayoutThreshold : 0
        )
        // Item 95 / P2-3 revision: the authoritative page state drives the
        // render branch. A legacy archetype page without the explicit marker
        // keeps its authored composition (the selector's "Default"). Every
        // explicit choice is mode-driven: single is a plain stack, dual/split
        // use the planner segments and never fall back to the archetype view.
        let pageMode = LayoutPageMode.from(desktopLayout: props.desktopLayout)
        let pageChildren = context.children(of: node)
        let renderBranch = DirectLayoutPageBranch.resolve(
            mode: pageMode,
            hasArchetype: props.archetype != nil,
            layoutExplicit: props.layoutExplicit
        )
        let pageIndexByRenderID = Dictionary(
            pageChildren.enumerated().map { ($0.element.renderId, $0.offset) },
            uniquingKeysWith: { first, _ in first }
        )

        ScrollView {
            LazyVStack(alignment: .leading, spacing: usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg) {
                if usesCustomTheme && theme.usesEditorialCrimsonRule {
                    Rectangle()
                        .fill(theme.craftRuleColor)
                        .frame(height: 3)
                        .accessibilityHidden(true)
                } else if usesCustomTheme && theme.usesLuxuryGoldRule {
                    Rectangle()
                        .fill(theme.craftRuleColor)
                        .frame(height: 1.5)
                        .accessibilityHidden(true)
                } else if usesCustomTheme && theme.usesDraftingHatch {
                    Canvas { ctx, size in
                        var path = Path()
                        var x: CGFloat = -size.height
                        while x < size.width + size.height {
                            path.move(to: CGPoint(x: x, y: size.height))
                            path.addLine(to: CGPoint(x: x + size.height, y: 0))
                            x += 8
                        }
                        ctx.stroke(path, with: .color(theme.borderColor.opacity(0.65)), lineWidth: 0.9)
                    }
                    .frame(height: 10)
                    .overlay(Rectangle().strokeBorder(theme.borderColor.opacity(0.5), lineWidth: 0.5))
                    .accessibilityHidden(true)
                }
                if usesCustomTheme && theme.spec.banner != .none {
                    HolmAmbientBannerView(theme: theme)
                }
                if showsSubtitleHeader {
                    HStack(alignment: .center, spacing: DesignTokens.Spacing.sm) {
                        if let subtitle = props.subtitle, !subtitle.isEmpty {
                            Text(subtitle)
                                .font(.system(.subheadline, design: theme.bodyFontDesign))
                                .foregroundStyle(usesCustomTheme ? theme.textSecondaryColor : .secondary)
                                .padding(.horizontal, DesignTokens.Spacing.xs)
                        }
                        ForEach(monthPagerNodes, id: \.renderId) { tbNode in
                            ArenaNodeView(node: tbNode, context: toolbarContext)
                        }
                        Spacer(minLength: 4)
                        if usesCustomTheme && theme.usesDoubleIndigoFrame {
                            washiCinnabarSealButton(theme: theme)
                        }
                    }
                }
                if let crossFilterStore {
                    HolmCrossFilterBannerView(store: crossFilterStore)
                }
                if renderBranch == .singleStack {
                    // Item 95: explicit single-column wins over every archetype's
                    // wide composition. Each top-level child is uniformly wrapped
                    // so layout-edit chrome attaches exactly once per block.
                    ForEach(Array(pageChildren.enumerated()), id: \.element.renderId) { index, child in
                        pageBlock(child, index: index, totalCount: pageChildren.count, childContext: childContext)
                    }
                } else if renderBranch == .archetypeComposition, let archetype = props.archetype {
                    HolmArchetypeLayoutView(
                        archetype: archetype,
                        children: pageChildren,
                        childContext: childContext,
                        isWide: isWideLayout,
                        spacing: usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg
                    )
                } else {
                    ForEach(Array(segments.enumerated()), id: \.offset) { _, segment in
                        switch segment {
                        case let .fullWidth(child):
                            pageBlock(
                                child,
                                index: pageIndexByRenderID[child.renderId] ?? 0,
                                totalCount: pageChildren.count,
                                childContext: childContext
                            )
                        case let .twoColumn(left, right):
                            HStack(alignment: .top, spacing: usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg) {
                                LazyVStack(alignment: .leading, spacing: usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg) {
                                    ForEach(left, id: \.renderId) { child in
                                        pageBlock(
                                            child,
                                            index: pageIndexByRenderID[child.renderId] ?? 0,
                                            totalCount: pageChildren.count,
                                            childContext: childContext
                                        )
                                    }
                                }
                                .frame(maxWidth: .infinity, alignment: .topLeading)

                                LazyVStack(alignment: .leading, spacing: usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg) {
                                    ForEach(right, id: \.renderId) { child in
                                        pageBlock(
                                            child,
                                            index: pageIndexByRenderID[child.renderId] ?? 0,
                                            totalCount: pageChildren.count,
                                            childContext: childContext
                                        )
                                    }
                                }
                                .frame(maxWidth: .infinity, alignment: .topLeading)
                            }
                        }
                    }
                }
            }
            .padding(
                .horizontal,
                (theme.usesNordicLedgerRules && themeSpec.typography == .mono)
                    ? max(20, theme.sectionSpacing + 6)
                    : (usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg)
            )
            .padding(.vertical, usesCustomTheme ? theme.sectionSpacing : DesignTokens.Spacing.lg)
        }
        #if os(iOS)
        .scrollDismissesKeyboard(.immediately)
        #endif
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
                ForEach(navigationToolbarNodes, id: \.renderId) { tbNode in
                    ArenaNodeView(node: tbNode, context: toolbarContext)
                }
            }
        }
    }

    @ViewBuilder
    private func pageBlock(
        _ child: FlatResolvedNode,
        index: Int,
        totalCount: Int,
        childContext: RenderContext
    ) -> some View {
        DirectLayoutPageBlock(node: child, index: index, totalCount: totalCount) {
            ArenaNodeView(node: child, context: childContext)
        }
    }

    private static func isMonthPagerToolbarNode(_ node: FlatResolvedNode) -> Bool {
        guard case let .iconButton(props) = node.kind else { return false }
        return props.action.actionId == "prev_month" || props.action.actionId == "next_month"
    }

    private func washiCinnabarSealButton(theme: HolmResolvedTheme) -> some View {
        let glyph = Self.washiSealGlyphs[washiSealIndex % Self.washiSealGlyphs.count]
        let isEnglish = HolmKitL10n.isEnglish()
        let sealColor = HolmRGB(hex: theme.isDark ? "#E57A6B" : "#B83B2A").color
        return Button {
            HolmReducedMotion.perform(.snappy(duration: 0.16), reduceMotion: reduceMotion) {
                washiSealIndex = (washiSealIndex + 1) % Self.washiSealGlyphs.count
            }
            HolmSensoryEngine.shared.play(.tick)
        } label: {
            ZStack {
                Canvas { ctx, size in
                    let outer = CGRect(x: 1, y: 1, width: size.width - 2, height: size.height - 2)
                    let inner = outer.insetBy(dx: 2.5, dy: 2.5)
                    ctx.stroke(Path(roundedRect: outer, cornerRadius: 3), with: .color(sealColor), lineWidth: 1.5)
                    ctx.stroke(Path(roundedRect: inner, cornerRadius: 1.5), with: .color(sealColor.opacity(0.65)), lineWidth: 0.7)
                }
                Text(glyph)
                    .font(.system(size: 14, weight: .bold, design: .serif))
                    .foregroundStyle(sealColor)
            }
            .frame(width: 30, height: 30)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(isEnglish ? "Cinnabar seal stamp" : "朱砂方印")
        .accessibilityValue(isEnglish ? "Current mark: \(glyph)" : "当前印字：\(glyph)")
        .accessibilityHint(isEnglish ? "Double tap to cycle seal mark" : "轻点切换印字：己、静、慢、醒")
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
        let hasHeader = props.title != nil || props.subtitle != nil || (props.aiEditable && !context.isPreviewMode)
        let containsInteractive = HolmGestureIsolationPolicy.subtreeContainsInteractivePrimitive(
            node: node,
            in: context.arena
        )
        let aiModifyTarget = HolmGestureIsolationPolicy.sectionAiModifyTarget(
            hasHeader: hasHeader,
            containsInteractiveChild: containsInteractive
        )
        // Item 94: decide the single header AI entry from one deterministic policy so the inline
        // button and the hover capsule can never both be present (duplicate text/ghosting/flicker).
        let headerAiEntry = HolmGestureIsolationPolicy.sectionHeaderAiEntry(
            aiEditable: props.aiEditable,
            isPreviewMode: context.isPreviewMode,
            allowPointToEditInPreview: context.allowPointToEditInPreview,
            hasHandler: context.onRequestAiModify != nil
        )
        // Normal edit mode keeps the persistent inline header button as the unique entry; the header
        // modifier therefore suppresses its hover capsule. Preview point-to-edit hides the inline
        // button and lets the hover capsule be the sole entry.
        let headerShowsInlineAiButton = headerAiEntry == .inlineButton
        let headerCapsuleAllowed = headerAiEntry == .hoverCapsule

        let baseSection = VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            if hasHeader {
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
                    .holmAiHeaderLeadingCluster()

                    Spacer()

                    if headerShowsInlineAiButton, let handler = context.onRequestAiModify {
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
                        .accessibilityIdentifier("holm.aiModify.headerInline")
                        .help(HolmKitL10n.isEnglish() ? "Refine this section with AI" : "用 AI 微调这一块")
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
                        .accessibilityIdentifier("holm.section.collapse")
                        .holmAiHeaderTrailingCluster()
                    }
                }
                .contentShape(Rectangle())
                .holmAiModifiableHeaderOnly(
                    irNodeId: aiModifyTarget == .headerOnly ? node.irNodeId : nil,
                    enabled: props.aiEditable,
                    context: aiModifyTarget == .headerOnly ? context : nil,
                    showsHoverCapsule: headerCapsuleAllowed
                )
            }

            if isExpanded {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                    ForEach(context.children(of: node), id: \.renderId) { child in
                        ArenaNodeView(node: child, context: childContext)
                    }
                }
            }
        }
        .padding(props.variant == .bare ? 0 : (usesCustomTheme ? theme.cardPadding : DesignTokens.Spacing.md))
        .modifier(ThemedSectionCardModifier(theme: theme, usesCustomTheme: usesCustomTheme, variant: props.variant ?? .card))

        // A7 (Design v2 §2.7.3 & P1-6): NEVER attach container-level `.holmAiModifiable` around
        // sections containing any of the 7 interactive primitives (even if headerless/bare).
        if aiModifyTarget == .fullContainer {
            baseSection
                .holmAiModifiable(irNodeId: node.irNodeId, enabled: props.aiEditable, context: context)
        } else {
            baseSection
        }
    }
}

private struct ThemedSectionCardModifier: ViewModifier {
    let theme: HolmResolvedTheme
    let usesCustomTheme: Bool
    let variant: SectionVariant

    func body(content: Content) -> some View {
        switch variant {
        case .bare:
            content
        case .notebook:
            content
                .background {
                    ZStack(alignment: .leading) {
                        RoundedRectangle(cornerRadius: theme.radiusSM)
                            .fill(theme.cardColor)
                        HolmPatternBackgroundView(pattern: .grid, tint: theme.accentColor, isDark: theme.isDark)
                            .clipShape(RoundedRectangle(cornerRadius: theme.radiusSM))
                        Rectangle()
                            .fill(theme.accentColor.opacity(0.65))
                            .frame(width: 3)
                            .padding(.vertical, 8)
                            .padding(.leading, 2)
                    }
                }
                .overlay(
                    RoundedRectangle(cornerRadius: theme.radiusSM)
                        .strokeBorder(theme.borderColor.opacity(0.75), lineWidth: 1)
                )
        case .terminal:
            let bg = theme.isDark ? HolmRGB(hex: "#0C1116").color : HolmRGB(hex: "#161B22").color
            let border = HolmRGB(hex: "#30363D").color
            content
                .environment(\.colorScheme, .dark)
                .background(bg, in: RoundedRectangle(cornerRadius: max(4, theme.radiusSM)))
                .overlay(RoundedRectangle(cornerRadius: max(4, theme.radiusSM)).strokeBorder(border, lineWidth: 1))
        case .card:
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

// MARK: - IR v1.0 LayoutFrame (`bento_grid` / `tabs` / `carousel` / `view_lens`)

/// Unified orthogonal layout frame implementing `BentoGrid`, `Tabs`, `Carousel`, and `ViewLens`.
public struct HolmLayoutFrameView: View {
    public let node: FlatResolvedNode
    public let props: LayoutFrameProps
    public let context: RenderContext

    @State private var localTabIndex: Int = 0
    @State private var isWide: Bool = false
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(node: FlatResolvedNode, props: LayoutFrameProps, context: RenderContext) {
        self.node = node
        self.props = props
        self.context = context
    }

    public var body: some View {
        let childContext = context.entering(node)
        let children = context.children(of: node)
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            // Item 101: one top header row outside the tab bar / carousel / lens, so the
            // entry is reachable for every frame kind and never wraps interactive chrome.
            if HolmAiModuleHeaderGate.showsInlineButton(context)
                || HolmAiModuleHeaderGate.showsHoverCapsule(context) {
                HolmAiModuleHeaderBar(title: nil, irNodeId: node.irNodeId, context: context)
            }

            Group {
                switch props.resolvedKind {
                case .bentoGrid:
                    bentoGridBody(children: children, childContext: childContext, theme: theme)
                case .tabs:
                    tabsBody(children: children, childContext: childContext, theme: theme)
                case .carousel:
                    carouselBody(children: children, childContext: childContext)
                case .viewLens:
                    HolmViewLensView(
                        lenses: props.lenses,
                        items: props.lensItems,
                        cardLayout: props.cardLayout,
                        context: childContext
                    )
                }
            }
            .onGeometryChange(for: Bool.self) { proxy in
                proxy.size.width >= 600
            } action: { _, wide in
                isWide = wide
            }
        }
    }

    private func bentoGridBody(
        children: [FlatResolvedNode],
        childContext: RenderContext,
        theme: HolmResolvedTheme
    ) -> some View {
        let cols = isWide ? Int(min(max(props.columns ?? 3, 2), 4)) : 1
        let spacing = theme.spec.density == .compact ? DesignTokens.Spacing.sm : DesignTokens.Spacing.md

        return Group {
            if !isWide {
                VStack(alignment: .leading, spacing: spacing) {
                    ForEach(children, id: \.renderId) { child in
                        ArenaNodeView(node: child, context: childContext)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            } else {
                // Pack rows respecting `nodeStyle.span` (`1 | 2 | full`) and `rowSpan` (`1..=2`).
                let rows = Self.packBentoRows(children: children, columns: cols)
                VStack(alignment: .leading, spacing: spacing) {
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                        HStack(alignment: .top, spacing: spacing) {
                            ForEach(row, id: \.node.renderId) { slot in
                                ArenaNodeView(node: slot.node, context: childContext)
                                    .frame(
                                        maxWidth: .infinity,
                                        minHeight: slot.rowSpan > 1 ? 190 : nil,
                                        alignment: .topLeading
                                    )
                                    .layoutPriority(Double(slot.colSpan))
                            }
                        }
                    }
                }
            }
        }
    }

    private struct BentoSlot {
        let node: FlatResolvedNode
        let colSpan: Int
        let rowSpan: Int
    }

    private static func packBentoRows(children: [FlatResolvedNode], columns: Int) -> [[BentoSlot]] {
        var rows: [[BentoSlot]] = []
        var current: [BentoSlot] = []
        var used = 0
        for child in children {
            let span: Int = switch child.nodeStyle?.span ?? .one {
            case .one: 1
            case .two: min(2, columns)
            case .full: columns
            }
            let rSpan = Int(min(max(child.nodeStyle?.rowSpan ?? 1, 1), 2))
            if span == columns {
                if !current.isEmpty { rows.append(current); current = []; used = 0 }
                rows.append([BentoSlot(node: child, colSpan: span, rowSpan: rSpan)])
                continue
            }
            if used + span > columns, !current.isEmpty {
                rows.append(current)
                current = []
                used = 0
            }
            current.append(BentoSlot(node: child, colSpan: span, rowSpan: rSpan))
            used += span
        }
        if !current.isEmpty { rows.append(current) }
        return rows
    }

    private func tabsBody(
        children: [FlatResolvedNode],
        childContext: RenderContext,
        theme: HolmResolvedTheme
    ) -> some View {
        let activeTabIndex: Int = {
            if let stateKey = props.stateKey,
               case let .text(activeId)? = context.store.viewState[stateKey],
               let match = props.tabs.firstIndex(where: { $0.id == activeId }) {
                return match
            }
            return min(max(localTabIndex, 0), max(0, children.count - 1))
        }()

        let tabLabels: [FrameTabSpec] = props.tabs.isEmpty
            ? children.enumerated().map { idx, child in
                FrameTabSpec(id: child.irNodeId, label: child.kind.selectionDisplayLabel)
            }
            : props.tabs

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(Array(tabLabels.enumerated()), id: \.element.id) { idx, tab in
                        let isSelected = idx == activeTabIndex
                        Button {
                            HolmReducedMotion.perform(.snappy(duration: 0.18), reduceMotion: reduceMotion) {
                                localTabIndex = idx
                            }
                            if let stateKey = props.stateKey {
                                Task {
                                    await context.store.updateState(key: stateKey, value: .text(tab.id), viewId: context.viewId)
                                }
                            }
                        } label: {
                            HStack(spacing: 4) {
                                if let icon = tab.icon {
                                    Image(systemName: IconRegistry.symbolName(for: icon))
                                        .font(.caption2)
                                }
                                Text(tab.label)
                                    .font(.system(.caption, design: theme.bodyFontDesign, weight: isSelected ? .semibold : .medium))
                            }
                            .foregroundStyle(isSelected ? theme.accentForegroundColor : theme.textSecondaryColor)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(isSelected ? theme.accentColor : theme.subtleColor, in: Capsule())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }

            if children.indices.contains(activeTabIndex) {
                ArenaNodeView(node: children[activeTabIndex], context: childContext)
            }
        }
    }

    private func carouselBody(
        children: [FlatResolvedNode],
        childContext: RenderContext
    ) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: DesignTokens.Spacing.md) {
                ForEach(children, id: \.renderId) { child in
                    ArenaNodeView(node: child, context: childContext)
                        .frame(width: 268, alignment: .topLeading)
                }
            }
            .scrollTargetLayout()
            .padding(.vertical, 2)
        }
        .scrollTargetBehavior(.viewAligned(limitBehavior: (props.snap ?? true) ? .always : .automatic))
    }
}
