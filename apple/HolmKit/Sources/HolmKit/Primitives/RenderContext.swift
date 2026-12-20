import SwiftUI

/// Rendering environment passed down the flat `ResolvedArena` renderer.
/// Strictly separates `irNodeId` (targeted by Shaper / Ghost Diff) from `renderId` (SwiftUI `.id()`).
public struct RenderContext {
    public let arena: ResolvedArena
    public let store: IslandStore
    public let viewId: String
    public let accentColor: Color
    public let isPreviewMode: Bool
    /// Allows Point-to-Edit selection and right-click/hover AI Modify on New Island (L3) Ghost Previews
    /// while keeping all business mutations strictly disabled.
    public let allowPointToEditInPreview: Bool
    public let isShortcutSuppressed: Bool
    public let onRequestAiModify: (@MainActor (_ irNodeId: String, _ suggestedPrompt: String?) -> Void)?
    /// Optional empty-state entry opening the Batch Record Import sheet (Journey 2).
    public let onOpenBatchImport: (@MainActor () -> Void)?
    /// Point-to-Edit selection mode. Leaf controls ignore hit-testing and business callbacks while `true`.
    public let isSelectionMode: Bool
    /// Depth of the node currently being rendered (`Page` root is `0`).
    public let depth: Int
    /// Ancestors of the node currently being rendered, `[rootPage, ..., parent]`.
    public let ancestorPath: [AncestorBreadcrumbItem]

    public init(
        arena: ResolvedArena,
        store: IslandStore,
        viewId: String,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        allowPointToEditInPreview: Bool = false,
        isShortcutSuppressed: Bool = false,
        onRequestAiModify: (@MainActor (_ irNodeId: String, _ suggestedPrompt: String?) -> Void)? = nil,
        onOpenBatchImport: (@MainActor () -> Void)? = nil,
        isSelectionMode: Bool = false,
        depth: Int = 0,
        ancestorPath: [AncestorBreadcrumbItem] = []
    ) {
        self.arena = arena
        self.store = store
        self.viewId = viewId
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.allowPointToEditInPreview = allowPointToEditInPreview
        self.isShortcutSuppressed = isShortcutSuppressed
        self.onRequestAiModify = onRequestAiModify
        self.onOpenBatchImport = onOpenBatchImport
        self.isSelectionMode = isSelectionMode
        self.depth = depth
        self.ancestorPath = ancestorPath
    }

    /// `true` when a business callback must be swallowed (Ghost preview or Point-to-Edit selection).
    public var blocksBusinessInteraction: Bool {
        isPreviewMode || isSelectionMode
    }

    /// Context handed to the *direct children* of `node`: depth + 1 with `node` appended to the path.
    public func entering(_ node: FlatResolvedNode) -> RenderContext {
        let item = AncestorBreadcrumbItem(
            renderId: node.renderId,
            irNodeId: node.irNodeId,
            nodeType: node.kind.primitiveTypeName,
            displayLabel: node.kind.selectionDisplayLabel,
            depth: depth
        )
        return RenderContext(
            arena: arena,
            store: store,
            viewId: viewId,
            accentColor: accentColor,
            isPreviewMode: isPreviewMode,
            allowPointToEditInPreview: allowPointToEditInPreview,
            isShortcutSuppressed: isShortcutSuppressed,
            onRequestAiModify: onRequestAiModify,
            onOpenBatchImport: onOpenBatchImport,
            isSelectionMode: isSelectionMode,
            depth: depth + 1,
            ancestorPath: ancestorPath + [item]
        )
    }

    /// Same context with the selection flag overridden (used to isolate the navigation toolbar).
    public func with(isSelectionMode: Bool) -> RenderContext {
        RenderContext(
            arena: arena,
            store: store,
            viewId: viewId,
            accentColor: accentColor,
            isPreviewMode: isPreviewMode,
            allowPointToEditInPreview: allowPointToEditInPreview,
            isShortcutSuppressed: isShortcutSuppressed,
            onRequestAiModify: onRequestAiModify,
            onOpenBatchImport: onOpenBatchImport,
            isSelectionMode: isSelectionMode,
            depth: depth,
            ancestorPath: ancestorPath
        )
    }

    public func children(of node: FlatResolvedNode) -> [FlatResolvedNode] {
        arena.children(of: node)
    }

    public func node(at index: UInt32) -> FlatResolvedNode? {
        arena.node(at: index)
    }

    @MainActor
    public func triggerAction(_ invocation: ActionInvocation) async {
        let overrideView: String? = viewId == store.currentViewId ? nil : viewId
        let overrideParams: [String: HolmValue]? = if let sheet = store.presentedSheet, sheet.viewId == viewId {
            sheet.params
        } else if let pushed = store.navigationPath.last, pushed.viewId == viewId {
            pushed.params
        } else {
            nil
        }
        await store.triggerAction(
            invocation,
            overrideViewId: overrideView,
            overrideParams: overrideParams
        )
    }
}

/// Reports a node's bounds to the enclosing `PointToEditHost`.
///
/// The anchor reporter is placed in a background layer rather than attached directly to `content`.
/// Every node uses the same preference key, and a direct same-key preference on an ancestor can prevent
/// descendant reporters from being reduced into the host dictionary. The background reporter is a sibling
/// of the node content, so container and nested leaf anchors both propagate.
///
/// The modifier topology is identical in normal and selection mode; selection mode only decides whether
/// the preference dictionary is populated. Outside selection mode the transform returns `[:]` without
/// allocating any ancestor-path arrays (zero-intrusion normal state).
struct HolmSelectionAnchorModifier: ViewModifier {
    let node: FlatResolvedNode
    let context: RenderContext

    func body(content: Content) -> some View {
        let isSelectionMode = context.isSelectionMode
        let depth = context.depth
        let ancestorPath = context.ancestorPath
        let node = node
        return content.background(
            Color.clear
                .anchorPreference(key: AnchorBoundsPreferenceKey.self, value: .bounds) { anchor in
                    guard isSelectionMode else { return [:] }
                    let item = AncestorBreadcrumbItem(
                        renderId: node.renderId,
                        irNodeId: node.irNodeId,
                        nodeType: node.kind.primitiveTypeName,
                        displayLabel: node.kind.selectionDisplayLabel,
                        depth: depth
                    )
                    let meta = NodeAnchorMeta(
                        renderId: node.renderId,
                        irNodeId: node.irNodeId,
                        nodeType: item.nodeType,
                        displayLabel: item.displayLabel,
                        depth: depth,
                        ancestorPath: ancestorPath + [item],
                        boundsAnchor: anchor
                    )
                    return [node.renderId: meta]
                }
        )
    }
}

extension View {
    func holmSelectionAnchor(node: FlatResolvedNode, context: RenderContext) -> some View {
        modifier(HolmSelectionAnchorModifier(node: node, context: context))
    }
}

/// Attaches the lightweight Phase 1 "AI 修改" entry (context menu on iOS/macOS + hover icon on macOS)
/// forwarding `node.irNodeId` directly to the Shaper without full-tree selection gestures.
struct AiModifyContextModifier: ViewModifier {
    let irNodeId: String
    let enabled: Bool
    let context: RenderContext

    @State private var isHovered = false

    func body(content: Content) -> some View {
        let isAvailable = enabled && (!context.isPreviewMode || context.allowPointToEditInPreview) && !context.isSelectionMode
        content
            .contextMenu {
                if isAvailable, let handler = context.onRequestAiModify {
                    Button {
                        handler(irNodeId, nil)
                    } label: {
                        Label("AI 修改此模块", systemImage: "sparkles")
                    }
                }
            }
            #if os(macOS)
            .onHover { hovering in
                isHovered = hovering
            }
            .overlay(alignment: .topTrailing) {
                if isAvailable, isHovered, let handler = context.onRequestAiModify {
                    Button {
                        handler(irNodeId, nil)
                    } label: {
                        Label("AI 修改", systemImage: "sparkles")
                            .font(.caption2.weight(.medium))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .background(.ultraThinMaterial, in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .padding(6)
                    .transition(.opacity)
                }
            }
            #endif
    }
}

extension View {
    func holmAiModifiable(
        irNodeId: String,
        enabled: Bool = true,
        context: RenderContext
    ) -> some View {
        modifier(AiModifyContextModifier(irNodeId: irNodeId, enabled: enabled, context: context))
    }
}
