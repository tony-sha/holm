import CoreGraphics
import Foundation

/// Output segment produced by `DesktopLayoutPlanner` preserving top-level order and `.full` spans.
public enum DesktopLayoutSegment: Equatable, Sendable {
    case fullWidth(FlatResolvedNode)
    case twoColumn(left: [FlatResolvedNode], right: [FlatResolvedNode])
}

/// Deterministic, stateless planner that arranges top-level `Page` children into either
/// single-column `.fullWidth` segments or balanced 50/50 `.twoColumn` segments on wide macOS viewports.
public enum DesktopLayoutPlanner: Sendable {
    public static let wideLayoutThreshold: CGFloat = 820

    #if os(macOS)
    public static let defaultIsMacOS: Bool = true
    #else
    public static let defaultIsMacOS: Bool = false
    #endif

    public static func supportsDualColumn(desktopLayout: String?) -> Bool {
        guard let normalized = desktopLayout?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased() else {
            return false
        }
        return normalized == "two_column" || normalized == "split" || normalized == "split_2col"
    }

    public static func plan(
        pageNode: FlatResolvedNode,
        props: PageProps,
        arena: ResolvedArena,
        availableWidth: CGFloat,
        isMacOS: Bool = defaultIsMacOS
    ) -> [DesktopLayoutSegment] {
        plan(
            topLevelNodes: arena.children(of: pageNode),
            desktopLayout: props.desktopLayout,
            arena: arena,
            isWide: availableWidth >= wideLayoutThreshold,
            isMacOS: isMacOS
        )
    }

    public static func plan(
        topLevelNodes: [FlatResolvedNode],
        desktopLayout: String?,
        arena: ResolvedArena,
        isWide: Bool,
        isMacOS: Bool = defaultIsMacOS
    ) -> [DesktopLayoutSegment] {
        guard !topLevelNodes.isEmpty else { return [] }
        guard isMacOS, isWide, supportsDualColumn(desktopLayout: desktopLayout) else {
            return topLevelNodes.map { .fullWidth($0) }
        }

        var segments: [DesktopLayoutSegment] = []
        var orderedBuffer: [FlatResolvedNode] = []
        var leftBuffer: [FlatResolvedNode] = []
        var rightBuffer: [FlatResolvedNode] = []

        func flushPendingSegment() {
            guard !orderedBuffer.isEmpty else { return }

            // Balance Pass: if right column holds >= 2 list sections while left is minimal (<= 1 and no chart),
            // promote the first summary list section (without SearchBar) into the left column.
            let rightListSectionsCount = rightBuffer.filter { node in
                isSectionContainingList(node, arena: arena)
            }.count
            let leftHasChart = leftBuffer.contains { node in
                subtreeContains(node, arena: arena) { kind in
                    if case .chart = kind { return true }
                    return false
                }
            }

            if rightListSectionsCount >= 2, leftBuffer.count <= 1, !leftHasChart,
               let promoteIdx = rightBuffer.firstIndex(where: { node in
                   isSectionContainingList(node, arena: arena)
                       && !subtreeContains(node, arena: arena) { kind in
                           if case .searchBar = kind { return true }
                           return false
                       }
               }) {
                let promoted = rightBuffer.remove(at: promoteIdx)
                leftBuffer.append(promoted)
            }

            if leftBuffer.isEmpty || rightBuffer.isEmpty {
                for node in orderedBuffer {
                    segments.append(.fullWidth(node))
                }
            } else {
                segments.append(.twoColumn(left: leftBuffer, right: rightBuffer))
            }

            orderedBuffer.removeAll(keepingCapacity: true)
            leftBuffer.removeAll(keepingCapacity: true)
            rightBuffer.removeAll(keepingCapacity: true)
        }

        for node in topLevelNodes {
            if node.desktopColumn == .full {
                flushPendingSegment()
                segments.append(.fullWidth(node))
                continue
            }

            orderedBuffer.append(node)
            switch classifyNodeColumn(
                node,
                arena: arena,
                leftCount: leftBuffer.count,
                rightCount: rightBuffer.count
            ) {
            case .left:
                leftBuffer.append(node)
            case .right:
                rightBuffer.append(node)
            }
        }

        flushPendingSegment()
        return segments
    }

    private enum ColumnSide {
        case left
        case right
    }

    private static func classifyNodeColumn(
        _ node: FlatResolvedNode,
        arena: ResolvedArena,
        leftCount: Int,
        rightCount: Int
    ) -> ColumnSide {
        if let explicit = node.desktopColumn {
            switch explicit {
            case .left: return .left
            case .right: return .right
            case .full: break
            }
        }

        switch node.kind {
        case .metricGrid, .metricCard, .chart, .progressBar, .heatmapGrid, .liveTimer, .quadrantBoard, .stampGrid, .compareSlider, .tactileDial, .visualPlot, .pebbleJar, .livingScene:
            return .left
        case .searchBar, .segmentedControl, .actionChips, .chipItem, .button, .iconButton, .form, .fieldInput, .list, .recordRow, .emptyState, .timeline, .coverShelf, .kanbanBoard, .randomPicker, .mediaGallery, .imagePinboard, .filmstrip, .creativeCanvas, .layoutFrame, .codeDiff, .logStream, .jsonTree, .artifactCanvas, .nodeGraph, .intervalTrack:
            return .right
        case .section, .vStack, .hStack:
            let hasInteractiveOrList = subtreeContains(node, arena: arena) { kind in
                switch kind {
                case .list, .form, .searchBar, .segmentedControl, .actionChips:
                    return true
                default:
                    return false
                }
            }
            let hasInsight = subtreeContains(node, arena: arena) { kind in
                switch kind {
                case .chart, .metricGrid, .metricCard, .progressBar:
                    return true
                default:
                    return false
                }
            }
            if hasInsight && !hasInteractiveOrList {
                return .left
            }
            if hasInteractiveOrList {
                return .right
            }
            return leftCount <= rightCount ? .left : .right
        case .page, .text, .errorPlaceholder:
            return leftCount <= rightCount ? .left : .right
        }
    }

    private static func isSectionContainingList(_ node: FlatResolvedNode, arena: ResolvedArena) -> Bool {
        guard case .section = node.kind else { return false }
        return subtreeContains(node, arena: arena) { kind in
            if case .list = kind { return true }
            return false
        }
    }

    private static func subtreeContains(
        _ root: FlatResolvedNode,
        arena: ResolvedArena,
        predicate: (FlatNodeKind) -> Bool
    ) -> Bool {
        var visited: Set<UInt32> = []
        var stack: [UInt32] = root.childrenIndices
        while let idx = stack.popLast() {
            guard visited.insert(idx).inserted, let child = arena.node(at: idx) else {
                continue
            }
            if predicate(child.kind) {
                return true
            }
            stack.append(contentsOf: child.childrenIndices)
        }
        return false
    }
}
