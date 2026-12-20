import Foundation
import Observation

/// Owns Point-to-Edit state shared by every `PointToEditHost` (Page / Push / Sheet).
///
/// - `isSelectionMode` is a single global switch; each host decides whether it is the *topmost* container
///   (`topmostViewId`) and therefore the one that reacts.
/// - `activeSelection` is **persisted per `viewId` and never derived from the current frame's anchors**:
///   a `LazyVStack` row scrolling out of the viewport merely hides its highlight, it never clears the selection.
@Observable
@MainActor
public final class PointToEditController {
    public private(set) var isSelectionMode: Bool = false
    public private(set) var activeSelections: [String: PointToEditSelection] = [:]
    /// The container that currently receives selection gestures (sheet > pushed page > main page).
    /// `nil` means "no routing information": every host is eligible (previews, unit tests).
    public private(set) var topmostViewId: String?
    /// Ghost preview (`isPreviewMode`) forces selection off and refuses re-entry.
    public private(set) var isPreviewBlocked: Bool = false
    /// Modal overlays (sync settings, file importers, etc.) suspend selection gestures while preserving selections.
    public private(set) var isModalBlocked: Bool = false

    /// Number of consecutive IR refreshes a selected `renderId` must be absent before it is dropped.
    public let missThreshold: Int
    private var missCounts: [String: Int] = [:]
    private var committedViewIds: Set<String> = []

    public init(missThreshold: Int = 2) {
        self.missThreshold = max(1, missThreshold)
    }

    // MARK: Queries

    public func activeSelection(for viewId: String) -> PointToEditSelection? {
        activeSelections[viewId]
    }

    /// Selection belonging to the topmost container (falls back to the most recently committed one).
    public var currentSelection: PointToEditSelection? {
        if let topmostViewId, let selection = activeSelections[topmostViewId] {
            return selection
        }
        if topmostViewId == nil, activeSelections.count == 1 {
            return activeSelections.values.first
        }
        return nil
    }

    /// Whether the host for `viewId` should currently run selection gestures / draw overlays.
    public func isActiveHost(viewId: String) -> Bool {
        guard isSelectionMode, !isPreviewBlocked, !isModalBlocked else { return false }
        guard let topmostViewId else { return true }
        return topmostViewId == viewId
    }

    // MARK: Mode

    @discardableResult
    public func enterSelectionMode() -> Bool {
        guard !isPreviewBlocked, !isModalBlocked else { return false }
        isSelectionMode = true
        return true
    }

    /// Leaves selection mode. `clearSelection: true` is the explicit "cancel / exit" path.
    public func exitSelectionMode(clearSelection: Bool = false) {
        isSelectionMode = false
        if clearSelection {
            if let topmostViewId {
                self.clearSelection(viewId: topmostViewId)
            } else {
                clearAll()
            }
        }
    }

    public func toggleSelectionMode() {
        if isSelectionMode {
            exitSelectionMode(clearSelection: true)
        } else {
            enterSelectionMode()
        }
    }

    public func setPreviewBlocked(_ blocked: Bool) {
        isPreviewBlocked = blocked
        if blocked {
            isSelectionMode = false
        }
    }

    public func setModalBlocked(_ blocked: Bool) {
        isModalBlocked = blocked
        if blocked {
            isSelectionMode = false
        }
    }

    public func setTopmostViewId(_ viewId: String?) {
        topmostViewId = viewId
    }

    // MARK: Selection

    @discardableResult
    public func select(_ selection: PointToEditSelection) -> PointToEditSelection {
        activeSelections[selection.viewId] = selection
        missCounts[selection.viewId] = 0
        committedViewIds.remove(selection.viewId)
        return selection
    }

    /// Runs the pure hit tester and stores the hit. A miss (zero-area / out-of-bounds tap) keeps the
    /// previous selection untouched and returns `nil`.
    @discardableResult
    public func handleTap(
        at point: CGPoint,
        candidates: [ResolvedNodeBounds],
        viewId: String
    ) -> PointToEditSelection? {
        guard isActiveHost(viewId: viewId) else { return nil }
        guard let hit = PointToEditHitTester.hitTest(point: point, candidates: candidates) else {
            return nil
        }
        return select(PointToEditSelection(viewId: viewId, bounds: hit))
    }

    /// One-tap ancestor ascension used by the breadcrumb bar.
    @discardableResult
    public func ascend(viewId: String, to renderId: String) -> PointToEditSelection? {
        guard let current = activeSelections[viewId],
              let ascended = current.focusing(on: renderId)
        else { return nil }
        if ascended == current { return current }
        // `breadcrumbPath` is preserved, so the tapped leaf stays reachable from the breadcrumb.
        activeSelections[viewId] = ascended
        return ascended
    }

    public func clearSelection(viewId: String) {
        activeSelections[viewId] = nil
        missCounts[viewId] = nil
        committedViewIds.remove(viewId)
    }

    public func clearAll() {
        activeSelections.removeAll()
        missCounts.removeAll()
        committedViewIds.removeAll()
    }

    /// Container for `viewId` is gone (pushed page popped, sheet dismissed).
    public func viewClosed(_ viewId: String) {
        guard !committedViewIds.contains(viewId) else { return }
        clearSelection(viewId: viewId)
    }

    /// Drops selections for containers that are no longer open, except those committed for a Shaper launch.
    public func prune(keeping openViewIds: Set<String>) {
        for viewId in activeSelections.keys where !openViewIds.contains(viewId) && !committedViewIds.contains(viewId) {
            clearSelection(viewId: viewId)
        }
    }

    /// Called when the Shaper panel closes; committed selections become ordinary (prunable) ones again.
    public func releaseCommitted() {
        committedViewIds.removeAll()
    }

    /// Persists the selection for a Shaper launch and leaves selection mode. The selection survives the
    /// subsequent `dismissSheet()` / container teardown (iOS modal exclusion).
    @discardableResult
    public func commitForShaper(viewId: String) -> PointToEditSelection? {
        guard let selection = activeSelections[viewId] else { return nil }
        committedViewIds.insert(viewId)
        isSelectionMode = false
        return selection
    }

    /// Debounced IR-refresh reconciliation. `liveRenderIds` must come from the *arena* (all nodes the IR
    /// resolves to), never from the anchors of the current frame. A selection is removed only after its
    /// `renderId` is missing from `missThreshold` consecutive refreshes.
    public func reconcile(viewId: String, liveRenderIds: Set<String>) {
        guard let selection = activeSelections[viewId] else { return }
        if liveRenderIds.contains(selection.renderId) {
            missCounts[viewId] = 0
            return
        }
        let misses = (missCounts[viewId] ?? 0) + 1
        if misses >= missThreshold {
            clearSelection(viewId: viewId)
        } else {
            missCounts[viewId] = misses
        }
    }
}
