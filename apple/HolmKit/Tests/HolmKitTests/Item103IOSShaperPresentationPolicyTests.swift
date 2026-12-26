import Foundation
import Testing
@testable import HolmKit

/// Item103 P1: the iOS Today Space sheet is itself a root `.sheet`. After
/// submitting from its talk bar, `onOpenShaperDrawer` sets
/// `isShaperPresented = true`, but the root Shaper sheet cannot present over
/// the still-presented Today sheet — and the Item103 gate had already hidden
/// the only visible input bar, leaving a dead end.
///
/// The fix has two pure decisions (unit-tested below) plus view wiring that
/// `swift test` on macOS cannot compile because `HolmIOSRootView.swift` is
/// entirely `#if os(iOS)`. The source-contract tests read that file and lock
/// the derived root binding, the nested inner sheet, and the auto-dismiss
/// `onChange` so the architecture cannot silently regress.
@Suite("Item103 iOS Today-Shaper presentation policy")
struct Item103IOSShaperPresentationPolicyTests {
    @Test("Root Shaper binding responds only when Today Space is closed")
    func rootBindingGateMatrix() {
        let scenarios: [(shaper: Bool, today: Bool, expected: Bool)] = [
            (false, false, false),
            (true, false, true),   // ordinary island canvas / onCreateIsland path
            (true, true, false),   // Today up: Shaper must present nested instead
            (false, true, false),
        ]
        for scenario in scenarios {
            let result = TodaySpaceShaperPresentationPolicy.rootShaperSheetShouldPresent(
                isShaperPresented: scenario.shaper,
                isTodaySpacePresented: scenario.today
            )
            #expect(
                result == scenario.expected,
                Comment("shaper=\(scenario.shaper) today=\(scenario.today)")
            )
        }
    }

    @Test("Today auto-dismisses only on true-to-false close with a different landed island")
    func autoDismissMatrix() {
        // (old, new, currentIsland, returnIsland, expected)
        let scenarios: [(old: Bool, new: Bool, current: String?, returnId: String?, expected: Bool)] = [
            // Successful create-island Apply: flag closes after selection moved A -> B.
            (true, false, "island-B", "island-A", true),
            // Apply that landed on the same island captured at Today entry: keep Today open.
            (true, false, "island-A", "island-A", false),
            // Plain close/cancel with no island change: keep Today open.
            (true, false, "island-A", "island-A", false),
            // Create flow where Today had no captured return island but an island now exists.
            (true, false, "island-B", nil, true),
            // Close before any island is selected: nothing to land on.
            (true, false, nil, "island-A", false),
            // Empty island id is treated like no selection.
            (true, false, "", "island-A", false),
            // Opening (false -> true) or no transition never dismisses.
            (false, true, "island-B", "island-A", false),
            (true, true, "island-B", "island-A", false),
            (false, false, "island-B", "island-A", false),
            // Same id but the return marker was already cleared: no dismissal needed.
            (true, false, "island-A", nil, true),
        ]
        for scenario in scenarios {
            let result = TodaySpaceShaperPresentationPolicy.shouldDismissTodayAfterShaperClose(
                oldValue: scenario.old,
                newValue: scenario.new,
                currentIslandId: scenario.current,
                todaySpaceReturnIslandId: scenario.returnId
            )
            #expect(
                result == scenario.expected,
                Comment(
                    "old=\(scenario.old) new=\(scenario.new) current=\(String(describing: scenario.current)) return=\(String(describing: scenario.returnId))"
                )
            )
        }
    }

    @Test("Source wiring: derived root binding, nested Today sheet, auto-dismiss onChange")
    func iOSRootViewSheetWiringContract() throws {
        let holmKitDir = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // HolmKitTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // HolmKit

        let rootViewURL = holmKitDir
            .appendingPathComponent("../HolmApp/iOS/HolmIOSRootView.swift")
            .standardized
        let raw = try String(contentsOf: rootViewURL, encoding: .utf8)
        // Collapse whitespace so formatting/line-wrap changes do not break tokens.
        let source = raw.replacingOccurrences(
            of: #"\s+"#,
            with: " ",
            options: .regularExpression
        )

        // 1. The shared sheet body is extracted into one reusable @ViewBuilder.
        #expect(
            source.contains("@ViewBuilder private var shaperSheetContent: some View"),
            "Shaper sheet content must be a reusable @ViewBuilder"
        )
        #expect(source.contains("ShaperOverlayView("), "shared builder must keep ShaperOverlayView")
        #expect(
            source.contains(".presentationDetents([.medium, .large])"),
            "shared builder must preserve detents"
        )

        // 2. The root sheet binds the derived binding, not the raw flag.
        #expect(
            source.contains("private var rootShaperPresentationBinding: Binding<Bool>"),
            "root sheet needs a derived Binding<Bool>"
        )
        #expect(
            source.contains("TodaySpaceShaperPresentationPolicy.rootShaperSheetShouldPresent("),
            "derived getter must use the pure root-gate policy"
        )
        #expect(
            source.contains("set: { appModel.isShaperPresented = $0 }"),
            "derived setter must still write the shared flag"
        )
        #expect(
            source.contains(".sheet( isPresented: rootShaperPresentationBinding, onDismiss: { handleShaperSheetDismiss() } )"),
            "root .sheet must use the derived binding"
        )

        // 3. Exactly one sheet directly binds the raw flag: the nested one
        //    inside the Today sheet's NavigationStack.
        let directBindingCount = source.components(separatedBy: "isPresented: $appModel.isShaperPresented").count - 1
        #expect(
            directBindingCount == 1,
            "expected exactly one direct $isShaperPresented sheet (nested in Today), got \(directBindingCount)"
        )
        #expect(
            source.contains(".sheet( isPresented: $appModel.isShaperPresented, onDismiss: { handleShaperSheetDismiss() } ) { shaperSheetContent }"),
            "nested Today sheet must present the shared Shaper content"
        )

        // 4. The nested sheet is textually inside the Today sheet block and
        //    before the Routine Inbox sheet that follows it.
        guard
            let todayRange = source.range(of: "isPresented: $isTodaySpacePresented"),
            let nestedRange = source.range(of: "isPresented: $appModel.isShaperPresented"),
            let inboxRange = source.range(of: "isPresented: $appModel.isRoutineInboxPresented")
        else {
            Issue.record("missing Today / nested Shaper / Routine Inbox sheet markers")
            return
        }
        #expect(
            todayRange.lowerBound < nestedRange.lowerBound && nestedRange.lowerBound < inboxRange.lowerBound,
            "nested Shaper sheet must be attached within the Today sheet block"
        )

        // 5. The true -> false + island-change auto-dismiss is wired through
        //    the pure policy using the captured Today return island.
        #expect(
            source.contains("TodaySpaceShaperPresentationPolicy.shouldDismissTodayAfterShaperClose("),
            "onChange must call the auto-dismiss policy"
        )
        #expect(
            source.contains("currentIslandId: appModel.store.currentIslandId"),
            "policy must receive the landed current island id"
        )
        #expect(
            source.contains("todaySpaceReturnIslandId: appModel.agentController.todaySpaceReturnIslandId"),
            "policy must receive the island captured at Today entry"
        )
        #expect(
            source.contains(".onChange(of: appModel.isShaperPresented) { oldValue, newValue in"),
            "auto-dismiss must observe the old/new transition"
        )

        // 6. Existing context-restoration and create paths are preserved.
        #expect(
            source.contains("await appModel.agentController.leaveTodaySpaceContext()"),
            "Today sheet onDismiss must keep leaveTodaySpaceContext()"
        )
        #expect(
            source.contains("Task { await appModel.openShaperForNewIsland() }"),
            "onCreateIsland must still dismiss Today first and open the new-island Shaper"
        )
    }

    @Test("Policy source is part of HolmKit (compiled and visible to the app)")
    func policyFileExistsInHolmKitSources() throws {
        let holmKitDir = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // HolmKitTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // HolmKit
        let policyURL = holmKitDir
            .appendingPathComponent("Sources/HolmKit/Agent/TodaySpaceShaperPresentationPolicy.swift")
        let source = try String(contentsOf: policyURL, encoding: .utf8)
        #expect(source.contains("public enum TodaySpaceShaperPresentationPolicy"))
        #expect(source.contains("public static func rootShaperSheetShouldPresent"))
        #expect(source.contains("public static func shouldDismissTodayAfterShaperClose"))
    }
}
