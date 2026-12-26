import Foundation
import Testing
@testable import HolmKit

/// Item 103: deterministic coverage for the duplicate talk-bar visibility gates.
///
/// The bug: the canvas `AgentTalkBarView` and the Shaper panel's
/// `AgentTalkBarView` share one `AgentTalkController`; on macOS the inspector is
/// non-modal, so two input sets mirrored one session while the panel was open.
/// These tests lock the pure predicate used by `IslandDetailContainer`
/// (macOS topBar + iOS floatingCapsule) and `TodaySpaceView`, covering panel
/// open/close, the legacy full-canvas preview, and the agent running phase.
@Suite("Item103 duplicate talk-bar visibility policy")
struct Item103TalkBarVisibilityPolicyTests {
    /// Canvas bar matrix. `isAgentRunning` is an orthogonal dimension: the gate
    /// must never depend on it because the shared controller keeps streaming
    /// inside the panel bar while the canvas bar is hidden.
    @Test("Island canvas bar visibility across preview, panel and running states")
    func islandCanvasBarMatrix() {
        // (legacy full-canvas Shaper preview, Shaper panel presented, expected visible)
        let scenarios: [(previewVisible: Bool, presented: Bool, expected: Bool)] = [
            (false, false, true),   // ordinary island canvas
            (true, false, false),   // legacy Shaper preview owns the canvas
            (false, true, false),   // right panel open: duplicate bar must hide
            (true, true, false),    // both legacy preview and panel open
        ]

        for isAgentRunning in [false, true] {
            for scenario in scenarios {
                let visible = CanvasTalkBarVisibilityPolicy.shouldShowIslandCanvasBar(
                    isShaperPreviewVisible: scenario.previewVisible,
                    isShaperPresented: scenario.presented
                )
                #expect(
                    visible == scenario.expected,
                    Comment(
                        "preview=\(scenario.previewVisible) presented=\(scenario.presented) agentRunning=\(isAgentRunning)"
                    )
                )
            }
        }
    }

    @Test("Island canvas bar returns after the Shaper panel closes")
    func islandCanvasBarRestoresOnPanelClose() {
        // Open then close: the exact lifecycle the view re-evaluates on state change.
        let whileOpen = CanvasTalkBarVisibilityPolicy.shouldShowIslandCanvasBar(
            isShaperPreviewVisible: false,
            isShaperPresented: true
        )
        let afterClose = CanvasTalkBarVisibilityPolicy.shouldShowIslandCanvasBar(
            isShaperPreviewVisible: false,
            isShaperPresented: false
        )
        #expect(whileOpen == false)
        #expect(afterClose == true)
    }

    @Test("Today Space bar hides only while the Shaper panel is presented")
    func todaySpaceBarMatrix() {
        for isAgentRunning in [false, true] {
            #expect(
                CanvasTalkBarVisibilityPolicy.shouldShowTodaySpaceBar(isShaperPresented: false) == true,
                Comment("closed panel, agentRunning=\(isAgentRunning)")
            )
            #expect(
                CanvasTalkBarVisibilityPolicy.shouldShowTodaySpaceBar(isShaperPresented: true) == false,
                Comment("open panel, agentRunning=\(isAgentRunning)")
            )
        }
    }

    @Test("Today Space bar restores after the Shaper panel closes")
    func todaySpaceBarRestoresOnClose() {
        #expect(
            CanvasTalkBarVisibilityPolicy.shouldShowTodaySpaceBar(isShaperPresented: true) == false
        )
        #expect(
            CanvasTalkBarVisibilityPolicy.shouldShowTodaySpaceBar(isShaperPresented: false) == true
        )
    }
}
