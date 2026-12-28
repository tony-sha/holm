#if os(macOS)
import AppKit
import Foundation
import HolmKit
import Testing
@testable import HolmMacApp

@MainActor
private final class SpyDecisionPanel: NSPanel {
    var orderFrontRegardlessCount = 0
    var makeKeyAndOrderFrontCount = 0
    var orderFrontCount = 0

    override func orderFrontRegardless() {
        orderFrontRegardlessCount += 1
    }

    override func makeKeyAndOrderFront(_ sender: Any?) {
        makeKeyAndOrderFrontCount += 1
    }

    override func orderFront(_ sender: Any?) {
        orderFrontCount += 1
    }
}

@Suite("MCP Decision Panel Non-Focus-Stealing", .serialized)
@MainActor
struct McpDecisionPanelFocusTests {
    @Test("Floating decision panel uses nonactivating style and floating guarantees")
    func testPanelConfiguration() {
        let panel = McpDecisionPanelController.makePanel()
        defer { panel.close() }

        #expect(panel.styleMask.contains(.nonactivatingPanel))
        #expect(panel.styleMask.contains(.titled))
        #expect(panel.styleMask.contains(.closable))
        #expect(panel.styleMask.contains(.resizable))
        #expect(panel.styleMask.contains(.fullSizeContentView))

        #expect(panel.becomesKeyOnlyIfNeeded == true)
        #expect(panel.isFloatingPanel == true)
        #expect(panel.level == .floating)
        #expect(panel.hidesOnDeactivate == false)
        #expect(panel.isReleasedWhenClosed == false)
        #expect(panel.collectionBehavior.contains(.moveToActiveSpace))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.minSize == NSSize(width: 480, height: 420))
        #expect(panel.maxSize == NSSize(width: 1120, height: 1000))
    }

    @Test("Passive presentation calls orderFrontRegardless without stealing key focus or activating app")
    func testPassivePresentationDoesNotStealFocus() {
        let spy = SpyDecisionPanel(
            contentRect: NSRect(x: 0, y: 0, width: 540, height: 620),
            styleMask: McpDecisionPanelController.passivePanelStyleMask,
            backing: .buffered,
            defer: false
        )
        spy.isFloatingPanel = true
        spy.becomesKeyOnlyIfNeeded = true
        spy.level = .floating
        spy.hidesOnDeactivate = false
        spy.isReleasedWhenClosed = false
        defer { spy.close() }

        let wasActive = NSApplication.shared.isActive
        McpDecisionPanelController.presentPanelPassively(spy)

        #expect(spy.orderFrontRegardlessCount == 1)
        #expect(spy.makeKeyAndOrderFrontCount == 0)
        #expect(spy.orderFrontCount == 0)
        #expect(spy.isKeyWindow == false)
        if !wasActive {
            #expect(NSApplication.shared.isActive == false)
        }
    }

    @Test("Controller preserves test suppression, Open Island callback, and adaptive sizing")
    func testControllerSuppressionAndSizing() {
        var openedIslandId: String?
        let controller = McpDecisionPanelController(
            engineService: HolmEngineService(client: PreviewMockEngineClient()),
            languageProvider: { .en },
            onOpenIsland: { islandId in
                openedIslandId = islandId
            }
        )

        let env = ProcessInfo.processInfo.environment
        let expectedSuppressed = env["XCTestConfigurationFilePath"] != nil
            || env["HOLM_DISABLE_MCP_PANEL_POPUP"] == "1"
        #expect(McpDecisionPanelController.isPopupSuppressedByEnvironment == expectedSuppressed)

        controller.coordinator.onOpenIsland?("agent_approvals")
        #expect(openedIslandId == "agent_approvals")

        let compactSize = controller.desiredPanelSize(for: nil)
        #expect(compactSize == NSSize(width: 540, height: 620))

        let widePayload = McpPanelPayload(
            panelKind: "review",
            title: "Diff review",
            summary: "Inspect patch",
            sections: [
                McpPanelSection(id: "diff", title: "Patch", kind: "code_diff")
            ]
        )
        let wideSize = controller.desiredPanelSize(for: widePayload)
        #expect(wideSize == NSSize(width: 880, height: 760))
    }

    @Test("HolmAppModel onOpenIsland selects island and invokes mainWindowActivator")
    func testOnOpenIslandSelectsIslandAndActivatesMainWindow() async throws {
        let model = HolmAppModel(engineClient: PreviewMockEngineClient())
        var activatedCount = 0
        model.mainWindowActivator = {
            activatedCount += 1
        }
        let controller = model.ensureMcpPanelController()
        controller.coordinator.onOpenIsland?("eval_cockpit")
        try await Task.sleep(for: .milliseconds(150))
        #expect(activatedCount == 1)
        #expect(model.store.currentIslandId == "eval_cockpit")
    }
}
#endif
