import SwiftUI

/// Per-container Point-to-Edit host. One instance is mounted inside **every** `ArenaRootView`
/// (main page, pushed page, `.sheet`), so `PreferenceKey` propagation never has to cross a sheet boundary.
///
/// Structure-constant: the modifier chain below is identical in normal and selection mode. Selection mode
/// only flips (a) the tap gesture mask `.all` / `.subviews`, (b) whether nodes populate the anchor
/// dictionary and (c) whether the highlight / breadcrumb layers draw. The host never overlays a blocking
/// full-screen view, so the surrounding `ScrollView` keeps scrolling natively.
public struct PointToEditHost<Content: View>: View {
    public static var hostSpaceName: String { "holm.p2e.host" }

    public let viewId: String
    public let controller: PointToEditController?
    public let accentColor: Color
    public let isShortcutSuppressed: Bool
    public let onRequestAiModify: (@MainActor (_ irNodeId: String, _ suggestedPrompt: String?) -> Void)?
    private let content: Content

    @State private var resolvedBounds: [ResolvedNodeBounds] = []
    @State private var hoveredRenderId: String?

    public init(
        viewId: String,
        controller: PointToEditController?,
        accentColor: Color = .accentColor,
        isShortcutSuppressed: Bool = false,
        onRequestAiModify: (@MainActor (_ irNodeId: String, _ suggestedPrompt: String?) -> Void)? = nil,
        @ViewBuilder content: () -> Content
    ) {
        self.viewId = viewId
        self.controller = controller
        self.accentColor = accentColor
        self.isShortcutSuppressed = isShortcutSuppressed
        self.onRequestAiModify = onRequestAiModify
        self.content = content()
    }

    private var isActive: Bool {
        controller?.isActiveHost(viewId: viewId) ?? false
    }

    private var selection: PointToEditSelection? {
        controller?.activeSelection(for: viewId)
    }

    public var body: some View {
        let space = Self.hostSpaceName
        let active = isActive
        content
            .contentShape(Rectangle())
            .simultaneousGesture(
                SpatialTapGesture(coordinateSpace: .named(space))
                    .onEnded { value in
                        handleTap(at: value.location)
                    },
                including: active ? .all : .subviews
            )
            #if os(macOS)
            .onContinuousHover(coordinateSpace: .named(space)) { phase in
                handleHover(phase)
            }
            #endif
            .coordinateSpace(name: space)
            .overlayPreferenceValue(AnchorBoundsPreferenceKey.self) { anchors in
                PointToEditHighlightLayer(
                    anchors: anchors,
                    isActive: active,
                    selectedRenderId: selection?.renderId,
                    hoveredRenderId: hoveredRenderId,
                    accentColor: accentColor
                )
                .allowsHitTesting(false)
            }
            .onPreferenceChange(ResolvedBoundsPreferenceKey.self) { newValue in
                if resolvedBounds != newValue {
                    resolvedBounds = newValue
                }
            }
            .overlay(alignment: .bottom) {
                Group {
                    if active, let controller {
                    SelectionBreadcrumbBar(
                        selection: selection,
                        accentColor: accentColor,
                        isShortcutSuppressed: isShortcutSuppressed,
                        onSelectLevel: { renderId in
                            controller.ascend(viewId: viewId, to: renderId)
                        },
                        onAiModify: {
                            requestAiModify(using: controller)
                        },
                        onExit: {
                            hoveredRenderId = nil
                            controller.exitSelectionMode(clearSelection: true)
                        }
                    )
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                    }
                }
                .animation(.snappy(duration: 0.2), value: active)
            }
    }

    private func handleTap(at point: CGPoint) {
        guard let controller, controller.isActiveHost(viewId: viewId) else { return }
        controller.handleTap(at: point, candidates: resolvedBounds, viewId: viewId)
    }

    #if os(macOS)
    private func handleHover(_ phase: HoverPhase) {
        guard let controller, controller.isActiveHost(viewId: viewId) else {
            if hoveredRenderId != nil { hoveredRenderId = nil }
            return
        }
        switch phase {
        case let .active(point):
            let hit = PointToEditHitTester.hitTest(point: point, candidates: resolvedBounds)
            let next = hit?.renderId
            if hoveredRenderId != next { hoveredRenderId = next }
        case .ended:
            if hoveredRenderId != nil { hoveredRenderId = nil }
        }
    }
    #endif

    private func requestAiModify(using controller: PointToEditController) {
        guard let committed = controller.commitForShaper(viewId: viewId) else { return }
        hoveredRenderId = nil
        // Only the real `irNodeId` is ever forwarded to the Shaper, never the row-qualified `renderId`.
        onRequestAiModify?(committed.irNodeId, nil)
    }
}

/// Pure drawing layer: resolves anchors in the host's coordinate space, publishes the resolved rects for
/// hit testing and draws hover / selection highlights. Never receives hits.
struct PointToEditHighlightLayer: View {
    let anchors: [String: NodeAnchorMeta]
    let isActive: Bool
    let selectedRenderId: String?
    let hoveredRenderId: String?
    let accentColor: Color

    var body: some View {
        GeometryReader { proxy in
            let resolved = isActive ? Self.resolve(anchors: anchors, proxy: proxy) : []
            ZStack(alignment: .topLeading) {
                if isActive {
                    if let hoveredRenderId, hoveredRenderId != selectedRenderId,
                       let hovered = resolved.first(where: { $0.renderId == hoveredRenderId }) {
                        RoundedRectangle(cornerRadius: 10)
                            .strokeBorder(
                                Color.indigo.opacity(0.55),
                                style: StrokeStyle(lineWidth: 1.5, dash: [5, 4])
                            )
                            .frame(width: hovered.rect.width, height: hovered.rect.height)
                            .offset(x: hovered.rect.minX, y: hovered.rect.minY)
                    }

                    // A selected node whose anchor is not currently realized (scrolled out of a lazy
                    // container) simply has no resolved rect: the highlight hides, the selection persists.
                    if let selectedRenderId,
                       let selected = resolved.first(where: { $0.renderId == selectedRenderId }) {
                        selectedHighlight(selected)
                    }
                }
            }
            .frame(width: proxy.size.width, height: proxy.size.height, alignment: .topLeading)
            .preference(key: ResolvedBoundsPreferenceKey.self, value: resolved)
        }
    }

    private func selectedHighlight(_ bounds: ResolvedNodeBounds) -> some View {
        let rect = bounds.rect
        // Label capsule floats above the box; when the box touches the top edge it tucks inside instead.
        let labelInside = rect.minY < 26
        return ZStack(alignment: .topLeading) {
            RoundedRectangle(cornerRadius: 10)
                .fill(Color.indigo.opacity(0.06))
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(Color.indigo, lineWidth: 2)
            Text(bounds.displayLabel)
                .font(.caption2.weight(.semibold))
                .lineLimit(1)
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(Color.indigo, in: Capsule())
                .foregroundStyle(Color.white)
                .offset(x: labelInside ? 6 : 0, y: labelInside ? 6 : -22)
        }
        .frame(width: rect.width, height: rect.height)
        .offset(x: rect.minX, y: rect.minY)
    }

    static func resolve(anchors: [String: NodeAnchorMeta], proxy: GeometryProxy) -> [ResolvedNodeBounds] {
        anchors.values.map { meta in
            ResolvedNodeBounds(
                renderId: meta.renderId,
                irNodeId: meta.irNodeId,
                nodeType: meta.nodeType,
                displayLabel: meta.displayLabel,
                depth: meta.depth,
                rect: proxy[meta.boundsAnchor],
                ancestorPath: meta.ancestorPath
            )
        }
        .sorted { $0.renderId < $1.renderId }
    }
}
