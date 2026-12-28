import Foundation

/// Item 103: pure visibility gate for the duplicate canvas / Today-Space talk bars.
///
/// The canvas `AgentTalkBarView` and the `AgentTalkBarView` embedded in
/// `ShaperOverlayView` share the same `AgentTalkController`. On macOS the Shaper
/// inspector is non-modal, so while it is open both bars were composed and
/// mirrored one session/one progress stream. The gate centralizes the exact
/// predicate used by every host so table-driven tests can cover open/closed,
/// running and legacy-preview states without hosting the SwiftUI tree.
public enum CanvasTalkBarVisibilityPolicy {
    /// Bars hosted by `IslandDetailContainer` (macOS `.topBar` and iOS
    /// `.floatingCapsule`).
    ///
    /// Hidden while the legacy full-canvas Shaper preview owns the canvas
    /// (`isShaperPreviewVisible`) OR the Shaper panel/inspector is presented
    /// (`isShaperPresented`). The agent's running phase is intentionally not an
    /// input: the shared controller keeps streaming progress inside the panel's
    /// own bar, so hiding the duplicate never loses session state.
    public static func shouldShowIslandCanvasBar(
        isShaperPreviewVisible: Bool,
        isShaperPresented: Bool,
        isBuiltInAIEnabled: Bool = true
    ) -> Bool {
        isBuiltInAIEnabled && !isShaperPreviewVisible && !isShaperPresented
    }

    /// Today Space's own talk bar (macOS inline `.topBar` / iOS bottom
    /// `.floatingCapsule`). Today Space has no legacy full-canvas Shaper
    /// preview, so it is hidden solely while the Shaper panel is presented
    /// or when built-in AI front-stage chrome is disabled.
    public static func shouldShowTodaySpaceBar(
        isShaperPresented: Bool,
        isBuiltInAIEnabled: Bool = true
    ) -> Bool {
        isBuiltInAIEnabled && !isShaperPresented
    }
}
