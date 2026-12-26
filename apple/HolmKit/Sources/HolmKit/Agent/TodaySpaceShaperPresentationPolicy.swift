import Foundation

/// Item103 P1: pure presentation decisions for the iOS Today Space / Shaper
/// sheet nesting.
///
/// `HolmIOSRootView` is entirely `#if os(iOS)` and is not compiled by the
/// macOS SwiftPM test target, so the two state decisions that drive the sheet
/// hierarchy live here as cross-platform, unit-testable functions. The view
/// wiring (derived root binding, nested inner sheet, auto-dismiss `onChange`)
/// is locked by source-contract tests in
/// `Item103IOSShaperPresentationPolicyTests`.
public enum TodaySpaceShaperPresentationPolicy {
    /// The root Shaper sheet may respond to `isShaperPresented` only while the
    /// Today Space root sheet is not on screen. When Today Space is presented
    /// the Shaper sheet is attached *inside* the Today sheet's
    /// `NavigationStack` instead, because iOS cannot present a second root-level
    /// sheet over an already-presented sheet.
    public static func rootShaperSheetShouldPresent(
        isShaperPresented: Bool,
        isTodaySpacePresented: Bool
    ) -> Bool {
        isShaperPresented && !isTodaySpacePresented
    }

    /// Decide whether closing the Shaper sheet should also dismiss Today
    /// Space.
    ///
    /// Only the `true -> false` transition after a successful Apply counts.
    /// `applyShaperPreview()` selects the committed island (awaiting
    /// `agentController.switchIsland`) before the flag settles to false, so
    /// `currentIslandId` already identifies the landed island when this runs.
    /// Today Space auto-dismisses only when that island differs from the
    /// island captured by `enterTodaySpaceContext()`
    /// (`todaySpaceReturnIslandId`): an Apply that keeps the same island, a
    /// plain close/cancel, or any `false -> true` transition leaves Today
    /// Space open.
    public static func shouldDismissTodayAfterShaperClose(
        oldValue: Bool,
        newValue: Bool,
        currentIslandId: String?,
        todaySpaceReturnIslandId: String?
    ) -> Bool {
        guard oldValue, !newValue else { return false }
        guard let currentIslandId, !currentIslandId.isEmpty else { return false }
        return currentIslandId != todaySpaceReturnIslandId
    }
}
