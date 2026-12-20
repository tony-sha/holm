import CoreGraphics
import Foundation

/// One rendered node's resolved rectangle in the host coordinate space.
public struct ResolvedNodeBounds: Sendable, Equatable {
    public let renderId: String
    public let irNodeId: String
    public let nodeType: String
    public let displayLabel: String
    public let depth: Int
    public let rect: CGRect
    public let ancestorPath: [AncestorBreadcrumbItem]

    public init(
        renderId: String,
        irNodeId: String,
        nodeType: String,
        displayLabel: String,
        depth: Int,
        rect: CGRect,
        ancestorPath: [AncestorBreadcrumbItem] = []
    ) {
        self.renderId = renderId
        self.irNodeId = irNodeId
        self.nodeType = nodeType
        self.displayLabel = displayLabel
        self.depth = depth
        self.rect = rect
        self.ancestorPath = ancestorPath
    }

    /// Non-negative geometric area. Reads the signed `size` dimensions (Swift's `CGRect.width`
    /// accessor already normalizes a negative `size.width` to its positive extent), so a rect built
    /// with a negative dimension is clamped to zero rather than counted as a large valid box.
    public var area: CGFloat {
        max(0, rect.size.width) * max(0, rect.size.height)
    }

    /// Area quantized to half-pixel² precision as an integer. Comparators may only compare integers,
    /// never floating-point values with a tolerance (a tolerance is not a transitive equivalence).
    public var quantizedArea: Int {
        let doubled = (area * 2).rounded()
        guard doubled.isFinite else { return Int.max }
        return Int(min(doubled, CGFloat(Int.max / 2)))
    }
}

/// SwiftUI-free hit tester so the selection algorithm is fully covered by `swift test`.
public enum PointToEditHitTester {
    /// Strict `max(depth)` first, then `min(quantizedArea)`, then `renderId` lexicographic as a stable
    /// final tiebreak. The three-level lexicographic order is a strict weak ordering and therefore
    /// independent of candidate order.
    public static func hitTest(
        point: CGPoint,
        candidates: [ResolvedNodeBounds],
        excludingRootPage: Bool = false
    ) -> ResolvedNodeBounds? {
        guard point.x.isFinite, point.y.isFinite else { return nil }
        let matched = candidates.filter { item in
            // Read signed `size` dimensions: `CGRect.width` normalizes a negative size to a positive
            // extent, which would otherwise slip past the `> 0` degeneracy check.
            guard item.rect.size.width > 0, item.rect.size.height > 0,
                  item.rect.size.width.isFinite, item.rect.size.height.isFinite,
                  item.rect.origin.x.isFinite, item.rect.origin.y.isFinite
            else { return false }
            if excludingRootPage, item.depth == 0 { return false }
            return item.rect.contains(point)
        }
        return matched.max { lhs, rhs in
            if lhs.depth != rhs.depth {
                return lhs.depth < rhs.depth
            }
            if lhs.quantizedArea != rhs.quantizedArea {
                return lhs.quantizedArea > rhs.quantizedArea // smaller area wins
            }
            return lhs.renderId > rhs.renderId
        }
    }
}
