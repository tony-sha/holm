import SwiftUI
#if os(iOS) && canImport(UIKit)
import UIKit
#endif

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
    /// Optional single-record AI focus callback (`record_focus` entry mode, Design v2 §2.2.3).
    public let onFocusRecord: (@MainActor (_ irNodeId: String, _ recordId: String, _ displayLabel: String?) -> Void)?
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
        onFocusRecord: (@MainActor (_ irNodeId: String, _ recordId: String, _ displayLabel: String?) -> Void)? = nil,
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
        self.onFocusRecord = onFocusRecord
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
            onFocusRecord: onFocusRecord,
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
            onFocusRecord: onFocusRecord,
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
///
/// Item 94: on macOS the hover capsule and its `content` share ONE hover-tracking container. The
/// `.onHover` modifier is applied *after* `.overlay`, so its tracking region wraps both the content
/// and the capsule. Attaching `.onHover` before the overlay let the pointer cross into the overlay
/// button (a separate host layer) and trigger `onHover(false)` → capsule removal → `onHover(true)` →
/// re-insertion, i.e. the visible flicker loop.
struct AiModifyContextModifier: ViewModifier {
    let irNodeId: String
    let enabled: Bool
    let context: RenderContext
    /// When `false`, only the right-click context menu is attached (plus the VoiceOver action added
    /// by `holmAiModifiableHeaderOnly`). Used when the caller already renders a persistent inline
    /// "AI 修改" button, so a second hover capsule cannot overlap it (Item 94 duplicate/ghost entry).
    var showsHoverCapsule: Bool = true
    /// Internal observation seam for hosted hover stability tests; nil in production.
    var onHoverChange: ((Bool) -> Void)? = nil
    /// Extra trailing clearance (pt) reserved between the capsule and the native trailing
    /// accessory cluster. The reusable geometry markers already reserve the *measured* cluster
    /// frame; this is an explicit escape hatch for unusual chrome. Default `0` preserves the
    /// historical top-trailing position whenever no trailing marker is present (Item 100).
    var capsuleTrailingClearance: CGFloat = 0

    @State private var hover: AiHoverTracker
    @State private var scopeID: UUID = UUID()
    @State private var clusterFrames: HolmAiHeaderClusterFrames = .init()
    @State private var contentSize: CGSize = .zero
    @State private var capsuleSize: CGSize = .zero
    @Environment(\.holmAiCapsuleForceHover) private var forceHover

    init(
        irNodeId: String,
        enabled: Bool,
        context: RenderContext,
        showsHoverCapsule: Bool = true,
        onHoverChange: ((Bool) -> Void)? = nil,
        initialHovered: Bool = false,
        capsuleTrailingClearance: CGFloat = 0
    ) {
        self.irNodeId = irNodeId
        self.enabled = enabled
        self.context = context
        self.showsHoverCapsule = showsHoverCapsule
        self.onHoverChange = onHoverChange
        self.capsuleTrailingClearance = capsuleTrailingClearance
        _hover = State(initialValue: AiHoverTracker(isHovered: initialHovered))
    }

    private var coordinateSpaceName: String { "holm.aiHeader.\(scopeID.uuidString)" }

    /// Collision-free capsule placement derived from measured marker frames. `nil` means the
    /// capsule cannot fit without covering a native trailing control or the leading title, so the
    /// hover capsule must stay hidden (context menu / VoiceOver action remain available).
    var placement: AiCapsuleAvoidance.Plan? {
        let hasContent = contentSize.width > 0 && contentSize.height > 0
        let hasCapsule = capsuleSize.width > 0 && capsuleSize.height > 0
        // GeometryReader/preference measurements land one layout pass after the first render.
        // When the capsule is already required on the first commit (`initialHovered` /
        // force-hover hosted seams, or a card the pointer is already over), emit the historical
        // top-trailing 6pt plan immediately so the button belongs to the initial view tree. A
        // button inserted *late* into a non-key borderless hosted window renders its layers but
        // never receives an AppKit `KeyViewProxy` (the Item 94 proxy/tap harness depends on it).
        // The measured plan below refines (or hides) the capsule on the next pass; in production
        // hover starts only after mount, by which point every measurement is already settled.
        guard hasContent, hasCapsule else {
            return AiCapsuleAvoidance.Plan(
                trailingPadding: AiCapsuleAvoidance.edgeInset,
                frame: CGRect(
                    x: 0,
                    y: AiCapsuleAvoidance.edgeInset,
                    width: AiCapsuleAvoidance.fallbackCapsuleSize.width,
                    height: AiCapsuleAvoidance.fallbackCapsuleSize.height
                )
            )
        }
        return AiCapsuleAvoidance.plan(
            contentBounds: CGRect(origin: .zero, size: contentSize),
            leadingFrame: clusterFrames.leading,
            trailingFrame: clusterFrames.trailing,
            capsuleSize: capsuleSize,
            extraTrailingClearance: capsuleTrailingClearance
        )
    }

    func body(content: Content) -> some View {
        let isAvailable = HolmGestureIsolationPolicy.aiModifyAvailable(
            enabled: enabled,
            isPreviewMode: context.isPreviewMode,
            allowPointToEditInPreview: context.allowPointToEditInPreview,
            isSelectionMode: context.isSelectionMode,
            hasHandler: context.onRequestAiModify != nil
        )
        content
            .coordinateSpace(name: coordinateSpaceName)
            .environment(\.holmAiHeaderScopeID, scopeID)
            .background(
                GeometryReader { proxy in
                    Color.clear
                        .onAppear { contentSize = proxy.size }
                        .onChange(of: proxy.size) { _, newSize in contentSize = newSize }
                }
            )
            .onPreferenceChange(HolmAiHeaderClusterPreferenceKey.self) { dictionary in
                if let frames = dictionary[scopeID] {
                    clusterFrames = frames
                }
            }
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
            .overlay(alignment: .topTrailing) {
                if AiCapsuleVisibility.shouldShow(
                    showsHoverCapsule: showsHoverCapsule,
                    available: isAvailable,
                    hovered: hover.isHovered || forceHover
                ),
                    let handler = context.onRequestAiModify,
                    let plan = placement {
                    HolmAiModifyCapsuleButton(irNodeId: irNodeId, handler: handler)
                        .padding(.top, AiCapsuleAvoidance.edgeInset)
                        .padding(.trailing, plan.trailingPadding)
                        .transition(.opacity)
                }
            }
            // Always-laid-out, non-interactive capsule size probe. It is a plain `Label` (not a
            // `Button`) so it creates no key-view proxy and cannot intercept input; its measured
            // intrinsic size lets the planner reserve the correct CN/EN width before hover.
            .background(alignment: .topTrailing) {
                HolmAiModifyCapsuleLabel()
                    .opacity(0)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
                    .overlay(
                        GeometryReader { proxy in
                            Color.clear
                                .onAppear { capsuleSize = proxy.size }
                                .onChange(of: proxy.size) { _, newSize in capsuleSize = newSize }
                        }
                    )
            }
            // Outermost hover region: covers content + overlay capsule as a single tracking area,
            // so entering the capsule never flips hover off (Item 94 flicker).
            .onHover { hovering in
                if let emitted = hover.update(hovering) {
                    onHoverChange?(emitted)
                }
            }
            .onChange(of: isAvailable) { _, available in
                if !available, let emitted = hover.didBecomeUnavailable() {
                    onHoverChange?(emitted)
                }
            }
            #endif
    }
}

/// Pure hover-state reduction for `AiModifyContextModifier`.
///
/// SwiftUI's `.onHover` can deliver repeated/duplicate enter events (and, before the Item 94
/// ordering fix, a spurious exit→enter pair when the pointer crossed onto the overlay capsule).
/// Coalescing through this reducer guarantees `onHoverChange` only fires on a real state change,
/// which is also what makes the enter/leave stability contract unit-testable without synthesising
/// AppKit tracking-area events (unreliable in headless hosted windows).
struct AiHoverTracker: Equatable {
    var isHovered: Bool = false

    /// Feed a raw `.onHover` value. Returns the new hover value to publish only when the logical
    /// state changed; repeated identical events return `nil` and cannot oscillate the capsule.
    mutating func update(_ hovering: Bool) -> Bool? {
        guard isHovered != hovering else { return nil }
        isHovered = hovering
        return hovering
    }

    /// Availability was revoked (preview locked / selection mode entered). Clears a stuck hover
    /// and emits `false` exactly once so the capsule cannot remain visible without an entry.
    mutating func didBecomeUnavailable() -> Bool? {
        guard isHovered else { return nil }
        isHovered = false
        return false
    }
}

/// Pure visibility predicate for the hover capsule, extracted so the mutual-exclusion rule
/// (`showsHoverCapsule == false` ⇒ never render) is deterministically testable.
enum AiCapsuleVisibility {
    static func shouldShow(showsHoverCapsule: Bool, available: Bool, hovered: Bool) -> Bool {
        showsHoverCapsule && available && hovered
    }
}

/// Item 100: pure, deterministic collision-free placement for the macOS hover "AI 修改" capsule.
///
/// The capsule is pinned to the top-trailing corner of the AI-modifiable target, but native
/// trailing controls (PebbleJar 摇一摇 + overflow badge, TactileDial value editor + steppers,
/// CompareSlider export, Section chevron, …) occupy that same corner. Geometry markers report the
/// actual leading/trailing cluster frames **in the modifier's coordinate space** (so internal card
/// padding is already accounted for, and CN/EN dynamic widths need no magic numbers). This planner
/// returns the capsule's trailing padding and frame when a disjoint slot exists, or `nil` when
/// the target is too narrow: the caller then hides the capsule while keeping the right-click
/// context menu and the VoiceOver action.
enum AiCapsuleAvoidance {
    /// Historical capsule inset from the target's top/trailing edge (the old `.padding(6)`).
    static let edgeInset: CGFloat = 6
    /// Minimum clear gap between the capsule and a native leading/trailing cluster.
    static let clusterGap: CGFloat = 8
    /// Conservative intrinsic capsule size used only for the pre-measurement first commit. The
    /// always-mounted size probe replaces it with the exact CN/EN measurement within one pass.
    static let fallbackCapsuleSize = CGSize(width: 88, height: 26)

    struct Plan: Equatable {
        /// Value for the capsule's `.padding(.trailing, …)` inside the top-trailing overlay.
        let trailingPadding: CGFloat
        /// Capsule frame in target coordinates (origin top-leading, y-down).
        let frame: CGRect
    }

    static func plan(
        contentBounds: CGRect,
        leadingFrame: CGRect?,
        trailingFrame: CGRect?,
        capsuleSize: CGSize,
        extraTrailingClearance: CGFloat = 0
    ) -> Plan? {
        let width = contentBounds.width
        let capsuleWidth = capsuleSize.width
        let capsuleHeight = capsuleSize.height
        guard width.isFinite, capsuleWidth.isFinite, capsuleHeight.isFinite,
              width > 0, capsuleWidth > 0, capsuleHeight > 0 else {
            return nil
        }
        let extra = max(0, extraTrailingClearance)

        // The capsule's right edge may not cross the measured trailing cluster's left edge. When
        // no trailing cluster is marked, preserve the historical 6pt edge inset.
        let rightLimit: CGFloat
        if let trailing = trailingFrame, trailing.width > 0 {
            rightLimit = trailing.minX - clusterGap - extra
        } else {
            rightLimit = contentBounds.maxX - edgeInset - extra
        }

        let frame = CGRect(
            x: rightLimit - capsuleWidth,
            y: contentBounds.minY + edgeInset,
            width: capsuleWidth,
            height: capsuleHeight
        )

        // Never escape past the leading edge of the target.
        guard frame.minX >= contentBounds.minX + edgeInset else { return nil }
        // Never overlap the measured leading title cluster.
        if let leading = leadingFrame, leading.width > 0,
           frame.minX < leading.maxX + clusterGap {
            return nil
        }
        // Never overlap the trailing cluster (horizontal separation by construction; assert the
        // invariant against the measured frame to guard future refactors).
        if let trailing = trailingFrame, trailing.width > 0,
           frame.maxX > trailing.minX - extra + 0.5 {
            return nil
        }
        return Plan(trailingPadding: contentBounds.maxX - frame.maxX, frame: frame)
    }
}

/// Leading/trailing accessory frames (in the owning modifier's named coordinate space).
struct HolmAiHeaderClusterFrames: Equatable {
    var leading: CGRect?
    var trailing: CGRect?
}

/// Preference key carrying per-modifier-scope cluster frames. The dictionary is keyed by the
/// modifier's stable `scopeID` so nested AI targets (e.g. a headerless `Section` containing a
/// `MetricCard`) only consume their own markers.
struct HolmAiHeaderClusterPreferenceKey: PreferenceKey {
    static let defaultValue: [UUID: HolmAiHeaderClusterFrames] = [:]
    static func reduce(
        value: inout [UUID: HolmAiHeaderClusterFrames],
        nextValue: () -> [UUID: HolmAiHeaderClusterFrames]
    ) {
        for (scope, frames) in nextValue() {
            var merged = value[scope] ?? HolmAiHeaderClusterFrames()
            if let leading = frames.leading { merged.leading = leading }
            if let trailing = frames.trailing { merged.trailing = trailing }
            value[scope] = merged
        }
    }
}

private struct HolmAiHeaderScopeKey: EnvironmentKey {
    static let defaultValue: UUID? = nil
}

extension EnvironmentValues {
    var holmAiHeaderScopeID: UUID? {
        get { self[HolmAiHeaderScopeKey.self] }
        set { self[HolmAiHeaderScopeKey.self] = newValue }
    }
}

private struct HolmAiCapsuleForceHoverKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    /// Test/preview seam: treat the macOS hover capsule as hovered without synthesising AppKit
    /// tracking events (unreliable in headless hosted windows).
    var holmAiCapsuleForceHover: Bool {
        get { self[HolmAiCapsuleForceHoverKey.self] }
        set { self[HolmAiCapsuleForceHoverKey.self] = newValue }
    }
}

/// Marks a leading title cluster or trailing accessory cluster of an AI-modifiable header so the
/// owning `AiModifyContextModifier` can place the capsule in a collision-free slot. Reusable for
/// CN/EN dynamic widths and any internal padding because frames are measured in the modifier's
/// coordinate space rather than hard-coded widths.
struct HolmAiHeaderClusterMarker: ViewModifier {
    enum Edge { case leading, trailing }
    let edge: Edge

    @Environment(\.holmAiHeaderScopeID) private var scopeID

    func body(content: Content) -> some View {
        content.background(
            GeometryReader { proxy in
                if let scopeID {
                    let frame = proxy.frame(in: .named("holm.aiHeader.\(scopeID.uuidString)"))
                    let frames = switch edge {
                    case .leading: HolmAiHeaderClusterFrames(leading: frame, trailing: nil)
                    case .trailing: HolmAiHeaderClusterFrames(leading: nil, trailing: frame)
                    }
                    Color.clear.preference(
                        key: HolmAiHeaderClusterPreferenceKey.self,
                        value: [scopeID: frames]
                    )
                } else {
                    Color.clear
                }
            }
        )
    }
}

extension View {
    /// Marks the leading title cluster of an AI-modifiable header (Item 100 avoidance).
    func holmAiHeaderLeadingCluster() -> some View {
        modifier(HolmAiHeaderClusterMarker(edge: .leading))
    }

    /// Marks the trailing accessory cluster (buttons, badges, values, labels) of an AI-modifiable
    /// header. The capsule is placed to the left of this cluster with a clear gap.
    func holmAiHeaderTrailingCluster() -> some View {
        modifier(HolmAiHeaderClusterMarker(edge: .trailing))
    }

    /// Hosted-test seam to force the macOS hover capsule visible.
    func holmAiCapsuleForceHover(_ enabled: Bool = true) -> some View {
        environment(\.holmAiCapsuleForceHover, enabled)
    }
}

/// Item 94 structural geometry invariant.
///
/// With `.overlay` applied *before* `.onHover`, the hover tracker is attached to the outermost
/// composition whose region is the union of the content rect and the overlay capsule rect; that
/// union always contains the capsule, so crossing onto the capsule stays inside the same tracking
/// region. This pure helper encodes that invariant and is unit-tested; it is the deterministic
/// substitute for driving tracking-area enter/exit in a headless hosted window.
enum AiHoverRegionGeometry {
    /// The single hover region for the post-fix topology: content union capsule.
    static func hoverRegion(content: CGRect, capsule: CGRect?) -> CGRect {
        guard let capsule else { return content }
        return content.union(capsule)
    }

    /// Whether the capsule lies within the outermost hover region.
    static func capsuleIsCovered(content: CGRect, capsule: CGRect?) -> Bool {
        guard let capsule else { return true }
        return hoverRegion(content: content, capsule: capsule).contains(capsule)
    }
}

/// The stable hover-revealed "AI 修改" capsule label (icon + text + material) shared by every
/// `holmAiModifiable` caller. Keeping the label/icon/styling in one place guarantees all entries
/// look identical. The same view is used as the invisible size probe so the planner measures the
/// exact intrinsic CN/EN width (Item 100).
struct HolmAiModifyCapsuleLabel: View {
    var body: some View {
        Label("AI 修改", systemImage: "sparkles")
            .font(.caption2.weight(.medium))
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            .background(.ultraThinMaterial, in: Capsule())
    }
}

/// The stable hover-revealed "AI 修改" capsule button. The callback always forwards the raw
/// `irNodeId` with a nil prompt.
struct HolmAiModifyCapsuleButton: View {
    let irNodeId: String
    let handler: @MainActor (_ irNodeId: String, _ suggestedPrompt: String?) -> Void

    var body: some View {
        Button {
            handler(irNodeId, nil)
        } label: {
            HolmAiModifyCapsuleLabel()
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("holm.aiModify.capsule")
    }
}

extension View {
    func holmAiModifiable(
        irNodeId: String,
        enabled: Bool = true,
        context: RenderContext,
        showsHoverCapsule: Bool = true,
        onHoverChange: ((Bool) -> Void)? = nil,
        capsuleTrailingClearance: CGFloat = 0
    ) -> some View {
        modifier(
            AiModifyContextModifier(
                irNodeId: irNodeId,
                enabled: enabled,
                context: context,
                showsHoverCapsule: showsHoverCapsule,
                onHoverChange: onHoverChange,
                capsuleTrailingClearance: capsuleTrailingClearance
            )
        )
    }

    /// Header-only AI Modify target for interactive/tactile primitives and sections containing them
    /// (A7, Design v2 §2.7.3): attaches long-press/right-click AI Modify + dedicated VoiceOver action
    /// strictly to a non-interactive header bar without ever wrapping interactive gesture surfaces.
    ///
    /// `showsHoverCapsule` defaults to `true` for primitive headers that have no inline AI button.
    /// Section headers that already render a persistent inline "AI 修改" button pass `false` so the
    /// hover capsule is not stacked on top of it (Item 94).
    @ViewBuilder
    func holmAiModifiableHeaderOnly(
        irNodeId: String?,
        enabled: Bool = true,
        context: RenderContext?,
        showsHoverCapsule: Bool = true,
        onHoverChange: ((Bool) -> Void)? = nil,
        capsuleTrailingClearance: CGFloat = 0
    ) -> some View {
        if let irNodeId, let context {
            let isAvailable = HolmGestureIsolationPolicy.aiModifyAvailable(
                enabled: enabled,
                isPreviewMode: context.isPreviewMode,
                allowPointToEditInPreview: context.allowPointToEditInPreview,
                isSelectionMode: context.isSelectionMode,
                hasHandler: context.onRequestAiModify != nil
            )
            self
                .holmAiModifiable(
                    irNodeId: irNodeId,
                    enabled: enabled,
                    context: context,
                    showsHoverCapsule: showsHoverCapsule,
                    onHoverChange: onHoverChange,
                    capsuleTrailingClearance: capsuleTrailingClearance
                )
                .accessibilityAction(
                    named: Text(HolmKitL10n.isEnglish() ? "Edit this block with AI" : "用 AI 修改此区块")
                ) {
                    if isAvailable, let handler = context.onRequestAiModify {
                        handler(irNodeId, nil)
                    }
                }
        } else {
            self
        }
    }
}

// MARK: - A7 Gesture Isolation Policy (Deterministic, Unit-Testable)

/// Determines where `.holmAiModifiable` is allowed to attach for a container (`Section`).
public enum HolmAiModifyTarget: Sendable, Equatable {
    case fullContainer
    case headerOnly
    case none
}

/// Deterministic gesture isolation rules eliminating iOS long-press `.contextMenu` collisions
/// with all 7 tactile/drag/press-and-hold interactive primitive families (Design v2 §2.7.2–§2.7.3).
public enum HolmGestureIsolationPolicy {
    /// Tightened drag-cancellation threshold for `StampGrid` (was 26pt) so vertical `ScrollView`
    /// drags cancel the 0.45s stamp charge immediately without stalling list scrolling.
    public static let stampGridDragCancelThresholdPt: CGFloat = 14.0

    /// Returns `true` for all 7 interactive/tactile primitive families whose interactive canvas
    /// MUST NEVER be wrapped by an ancestor `.contextMenu` on iOS.
    public static func isolatesAncestorContextMenu(for kind: FlatNodeKind) -> Bool {
        switch kind {
        case .stampGrid,
             .pebbleJar,
             .creativeCanvas, // covers both NativeSketch & Moodboard
             .tactileDial,
             .compareSlider,
             .imagePinboard,
             .visualPlot:
            return true
        default:
            return false
        }
    }

    /// Recursively checks whether `node` or any descendant inside `arena` contains an interactive
    /// primitive that requires ancestor `.contextMenu` isolation.
    public static func subtreeContainsInteractivePrimitive(
        node: FlatResolvedNode,
        in arena: ResolvedArena
    ) -> Bool {
        if isolatesAncestorContextMenu(for: node.kind) {
            return true
        }
        var stack = arena.children(of: node)
        var visited = Set<String>([node.renderId])
        while let current = stack.popLast() {
            guard visited.insert(current.renderId).inserted else { continue }
            if isolatesAncestorContextMenu(for: current.kind) {
                return true
            }
            stack.append(contentsOf: arena.children(of: current))
        }
        return false
    }

    /// Resolves where `HolmSectionView` may attach `.holmAiModifiable` (Design v2 §2.7.3 & P1-6):
    /// - Sections containing any of the 7 interactive primitives NEVER wrap `children`
    ///   (`.headerOnly` when header is present, `.none` when headerless/bare).
    /// - Pure-display sections prefer `.headerOnly` when a header exists and keep `.fullContainer`
    ///   when headerless so non-interactive cards never lose long-press access.
    public static func sectionAiModifyTarget(
        hasHeader: Bool,
        containsInteractiveChild: Bool
    ) -> HolmAiModifyTarget {
        if containsInteractiveChild {
            return hasHeader ? .headerOnly : .none
        }
        return hasHeader ? .headerOnly : .fullContainer
    }

    /// Item 94: the single visible AI-modify entry strategy for a section header.
    ///
    /// A titled section header always renders its own persistent inline "AI 修改" button in normal
    /// edit mode. The hover capsule must therefore be suppressed on that header to avoid two
    /// overlapping entries (duplicate text/ghosting + hover flicker). In preview mode the inline
    /// button is hidden; the hover capsule is the sole entry when point-to-edit is allowed.
    public enum SectionHeaderAiEntry: Sendable, Equatable {
        /// Persistent inline header button is the unique entry; do not add a hover capsule.
        case inlineButton
        /// No inline button; the header-only modifier may reveal the hover capsule.
        case hoverCapsule
        /// AI modify is unavailable for this header.
        case none
    }

    public static func sectionHeaderAiEntry(
        aiEditable: Bool,
        isPreviewMode: Bool,
        allowPointToEditInPreview: Bool,
        hasHandler: Bool
    ) -> SectionHeaderAiEntry {
        guard aiEditable, hasHandler else { return .none }
        if !isPreviewMode {
            return .inlineButton
        }
        return allowPointToEditInPreview ? .hoverCapsule : .none
    }

    /// Full visibility/interaction gate shared by the context menu, hover capsule, inline header
    /// button and VoiceOver action. Selection mode and locked preview mode disable every entry.
    public static func aiModifyAvailable(
        enabled: Bool,
        isPreviewMode: Bool,
        allowPointToEditInPreview: Bool,
        isSelectionMode: Bool,
        hasHandler: Bool
    ) -> Bool {
        guard enabled, hasHandler else { return false }
        if isSelectionMode { return false }
        if isPreviewMode, !allowPointToEditInPreview { return false }
        return true
    }

    /// Returns `true` when finger movement exceeds `14pt`, cancelling `StampGrid` hold charge.
    public static func shouldCancelStampCharge(translation: CGSize) -> Bool {
        hypot(translation.width, translation.height) > stampGridDragCancelThresholdPt
    }
}

// MARK: - A9 Mobile Keyboard Dismissal Policy & Non-Blocking Recognizer (Design v2 §2.9)

/// Pure threshold policy guaranteeing outside-tap keyboard dismissal has ZERO conflict with
/// buttons, `StampGrid` (0.45s hold), and drag/scrub primitives (Design v2 §2.9.2).
public enum HolmKeyboardDismissPolicy {
    public static let maxTapMovementPt: CGFloat = 10.0
    public static let maxTapDurationSeconds: TimeInterval = 0.25

    public static func shouldDismissKeyboard(
        distancePt: CGFloat,
        durationSeconds: TimeInterval,
        touchedInsideTextInput: Bool
    ) -> Bool {
        guard !touchedInsideTextInput else { return false }
        guard distancePt.isFinite, durationSeconds.isFinite else { return false }
        return distancePt >= 0
            && distancePt < maxTapMovementPt
            && durationSeconds >= 0
            && durationSeconds < maxTapDurationSeconds
    }
}

#if os(iOS) && canImport(UIKit)
private struct HolmOutsideTapKeyboardDismissHost: UIViewRepresentable {
    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    func makeUIView(context: Context) -> UIView {
        let view = PassthroughAnchorView()
        view.backgroundColor = .clear
        view.isUserInteractionEnabled = false
        context.coordinator.anchorView = view
        return view
    }

    func updateUIView(_ uiView: UIView, context: Context) {
        context.coordinator.attachIfNeeded(from: uiView)
    }

    static func dismantleUIView(_ uiView: UIView, coordinator: Coordinator) {
        coordinator.detach()
    }

    final class PassthroughAnchorView: UIView {
        override func didMoveToWindow() {
            super.didMoveToWindow()
            onWindowAttached?()
        }
        var onWindowAttached: (() -> Void)?
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        weak var anchorView: PassthroughAnchorView?
        private weak var attachedHostView: UIView?
        private var tapRecognizer: UITapGestureRecognizer?
        private var touchStartPoint: CGPoint?
        private var touchStartTime: TimeInterval?

        func attachIfNeeded(from view: UIView) {
            if let passthrough = view as? PassthroughAnchorView {
                passthrough.onWindowAttached = { [weak self, weak passthrough] in
                    guard let self, let passthrough else { return }
                    self.installRecognizer(from: passthrough)
                }
            }
            installRecognizer(from: view)
        }

        private func installRecognizer(from view: UIView) {
            // `.background` hosts this anchor in a sibling view behind the content, so a
            // recognizer attached to its superview never sees touches on the screen content.
            // Attach to the window instead so every touch in the app hierarchy passes through.
            guard let host = view.window else {
                detach()
                return
            }
            if attachedHostView === host, tapRecognizer != nil { return }
            detach()

            let recognizer = UITapGestureRecognizer(target: self, action: #selector(handleOutsideTap(_:)))
            recognizer.cancelsTouchesInView = false
            recognizer.delaysTouchesBegan = false
            recognizer.delaysTouchesEnded = false
            recognizer.delegate = self
            host.addGestureRecognizer(recognizer)
            attachedHostView = host
            tapRecognizer = recognizer
        }

        func detach() {
            if let recognizer = tapRecognizer, let host = attachedHostView {
                host.removeGestureRecognizer(recognizer)
            }
            tapRecognizer = nil
            attachedHostView = nil
        }

        @objc private func handleOutsideTap(_ recognizer: UITapGestureRecognizer) {
            guard recognizer.state == .ended else { return }
            let endPoint = recognizer.location(in: attachedHostView)
            let now = ProcessInfo.processInfo.systemUptime
            let distance: CGFloat = {
                guard let start = touchStartPoint else { return 0 }
                return hypot(endPoint.x - start.x, endPoint.y - start.y)
            }()
            let duration: TimeInterval = {
                guard let startTime = touchStartTime else { return 0 }
                return max(0, now - startTime)
            }()
            touchStartPoint = nil
            touchStartTime = nil

            guard HolmKeyboardDismissPolicy.shouldDismissKeyboard(
                distancePt: distance,
                durationSeconds: duration,
                touchedInsideTextInput: false
            ) else {
                return
            }
            UIApplication.shared.sendAction(
                #selector(UIResponder.resignFirstResponder),
                to: nil,
                from: nil,
                for: nil
            )
        }

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer,
            shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
        ) -> Bool {
            true
        }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            var current: UIView? = touch.view
            while let view = current {
                if view is UITextField || view is UITextView || view is UIControl || view is UISearchBar {
                    touchStartPoint = nil
                    touchStartTime = nil
                    return false
                }
                current = view.superview
            }
            touchStartPoint = touch.location(in: attachedHostView)
            touchStartTime = ProcessInfo.processInfo.systemUptime
            return true
        }
    }
}
#endif

public extension View {
    /// Non-blocking outside-tap keyboard dismissal for iOS (Design v2 §2.9.2).
    /// Installs a `UITapGestureRecognizer` with `cancelsTouchesInView = false`, `delaysTouchesBegan = false`,
    /// and `delaysTouchesEnded = false` so buttons and A7 tactile gestures (e.g. `StampGrid` 0.45s hold)
    /// are NEVER blocked or delayed. No-op on macOS.
    @ViewBuilder
    func holmDismissKeyboardOnOutsideTap() -> some View {
        #if os(iOS) && canImport(UIKit)
        self.background(HolmOutsideTapKeyboardDismissHost().allowsHitTesting(false))
        #else
        self
        #endif
    }
}
