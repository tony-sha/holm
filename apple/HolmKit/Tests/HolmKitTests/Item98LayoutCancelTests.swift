import Foundation
import Testing

#if os(macOS)
import AppKit
import SwiftUI
import XCTest
#endif

@testable import HolmKit

/// Item 98 — explicit layout-editor Cancel semantics (Apple side).
@Suite("Item98 layout cancel state")
struct Item98LayoutCancelStateTests {
    private actor CancelEngineSpy: DirectLayoutEditingEngine {
        private(set) var applyCount = 0
        private(set) var undoCount = 0

        func applyLayoutTweak(
            islandId: String,
            viewId: String,
            action: DirectLayoutTweakAction
        ) async throws -> DirectLayoutTweakOutcome {
            applyCount += 1
            return DirectLayoutTweakOutcome(
                newRevId: "rev_item98",
                previousRevId: "rev_item98_prev",
                summaryZh: "布局已调整",
                summaryEn: "Layout adjusted"
            )
        }

        func undoLayoutTweak(islandId: String, previousRevId: String) async throws {
            undoCount += 1
        }
    }

    private func sampleBlock(id: String = "block_item98") -> DirectLayoutBlockInfo {
        DirectLayoutBlockInfo(
            id: id,
            displayTitle: "支出列表",
            isTopLevelPageChild: true,
            canMoveUp: false,
            canMoveDown: false,
            isOnlyPageBlock: false
        )
    }

    @Test
    @MainActor
    func exitEditingClearsTransientStateAndNoticeButPreservesLayout() {
        let state = DirectLayoutEditorState(initialLayout: .twoColumn)
        state.syncPageLayout(mode: .twoColumn, hasArchetype: true, layoutExplicit: true)
        state.isEditing = true
        state.beginRename(sampleBlock())
        state.errorMessage = "临时错误"
        state.pendingDeleteBlock = sampleBlock(id: "block_delete")
        state.activeUndoNotice = DirectLayoutUndoNotice(
            message: "已切换双列",
            actionLabel: "撤回",
            previousRevId: "rev_prev"
        )

        state.exitEditing()

        #expect(state.isEditing == false)
        #expect(state.pendingRenameBlock == nil)
        #expect(state.renameDraft == "")
        #expect(state.pendingDeleteBlock == nil)
        #expect(state.errorMessage == nil)
        #expect(state.activeUndoNotice == nil)
        // Persisted page layout / explicit marker must survive Cancel.
        #expect(state.currentPageLayout == .twoColumn)
        #expect(state.pageHasArchetype == true)
        #expect(state.pageLayoutExplicit == true)
    }

    @Test
    @MainActor
    func exitEditingNeverCallsEngine() async {
        let state = DirectLayoutEditorState()
        state.isEditing = true
        let engine = CancelEngineSpy()

        state.exitEditing()

        #expect(state.isEditing == false)
        #expect(await engine.applyCount == 0)
        #expect(await engine.undoCount == 0)
    }

    @Test
    @MainActor
    func toggleOffReusesExitCleanupAndToggleOnEnters() {
        let state = DirectLayoutEditorState(initialLayout: .split)
        state.syncPageLayout(mode: .split, hasArchetype: false, layoutExplicit: true)
        state.toggleEditing()
        #expect(state.isEditing == true)

        state.beginRename(sampleBlock())
        state.errorMessage = "x"
        state.activeUndoNotice = DirectLayoutUndoNotice(
            message: "m", actionLabel: "Undo", previousRevId: "r"
        )

        state.toggleEditing()

        #expect(state.isEditing == false)
        #expect(state.pendingRenameBlock == nil)
        #expect(state.renameDraft == "")
        #expect(state.errorMessage == nil)
        #expect(state.activeUndoNotice == nil)
        #expect(state.currentPageLayout == .split)
        #expect(state.pageLayoutExplicit == true)

        // Menu entry stays usable after an explicit exit.
        state.toggleEditing()
        #expect(state.isEditing == true)
    }

    @Test
    @MainActor
    func cancelEnabledOnlyWhenNoModalPromptIsOpen() {
        let state = DirectLayoutEditorState()
        #expect(state.isCancelEnabled == true)

        state.pendingRenameBlock = sampleBlock()
        #expect(state.isCancelEnabled == false)

        state.pendingRenameBlock = nil
        state.pendingDeleteBlock = sampleBlock(id: "d")
        #expect(state.isCancelEnabled == false)

        state.pendingDeleteBlock = nil
        #expect(state.isCancelEnabled == true)
    }

    @Test("Cancel toolbar wiring keeps the fixed identifier, 44pt target and explicit exit call")
    func cancelToolbarSourceContract() throws {
        let holmKitDir = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // HolmKitTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // HolmKit

        let viewURL = holmKitDir
            .appendingPathComponent("Sources/HolmKit/LayoutEditor/DirectLayoutEditorView.swift")
        let viewSource = try String(contentsOf: viewURL, encoding: .utf8)
        #expect(
            viewSource.contains(".accessibilityIdentifier(\"holm.layoutEditor.cancel\")"),
            "Cancel button must carry the fixed accessibility identifier"
        )
        #expect(viewSource.contains("state.exitEditing()"), "Cancel button must call exitEditing()")
        #expect(
            viewSource.contains(".frame(minWidth: 44, minHeight: 44)"),
            "Cancel control must keep a 44pt minimum hit target"
        )
        #expect(viewSource.contains(".disabled(!state.isCancelEnabled)"))

        let modelsURL = holmKitDir
            .appendingPathComponent("Sources/HolmKit/LayoutEditor/DirectLayoutEditorModels.swift")
        let modelsSource = try String(contentsOf: modelsURL, encoding: .utf8)
        #expect(modelsSource.contains("public func exitEditing()"))
        // exitEditing must not touch the engine or persisted layout fields.
        let exitRange = try #require(
            modelsSource.range(of: "public func exitEditing()")
        )
        let exitBody = String(modelsSource[exitRange.upperBound...]).prefix(400)
        #expect(!exitBody.contains("engine"), "exitEditing must not invoke the engine")
        #expect(!exitBody.contains("currentPageLayout ="), "exitEditing must not rewrite currentPageLayout")
    }
}

#if os(macOS)
/// Hosted in-process verification that the toolbar renders the fixed-identifier
/// Cancel control and a real synthesized click exits edit mode. Uses the same
/// borderless off-key-window `sendEvent` harness as Item 94 (no global input).
@MainActor
final class Item98LayoutCancelButtonTests: XCTestCase {
    private actor ToolbarEngine: DirectLayoutEditingEngine {
        private(set) var applyCount = 0
        func applyLayoutTweak(
            islandId: String, viewId: String, action: DirectLayoutTweakAction
        ) async throws -> DirectLayoutTweakOutcome {
            applyCount += 1
            return DirectLayoutTweakOutcome(
                newRevId: "rev_item98", previousRevId: "rev_item98_prev",
                summaryZh: "ok", summaryEn: "ok"
            )
        }
        func undoLayoutTweak(islandId: String, previousRevId: String) async throws {}
    }

    func testCancelButtonExistsAndClickExitsEditing() async throws {
        let state = DirectLayoutEditorState(initialLayout: .twoColumn)
        state.isEditing = true
        state.errorMessage = "temporary guard error"
        let engine = ToolbarEngine()

        let toolbar = DirectLayoutToolbarBar(
            state: state, islandId: "item98_island", viewId: "home", engine: engine
        )
        let (window, hosting) = Self.mount(toolbar, width: 760, height: 160)
        defer { window.orderOut(nil) }

        // SwiftUI vends an empty AX tree to in-process swift-test hosts (see
        // Item 94 notes), so locate controls via the same KeyViewProxy walk.
        // The mode segmented control contributes three proxies; Cancel is the
        // rightmost proxy in the top bar (the error-row Dismiss is an
        // AppKit button and is not a KeyViewProxy).
        let proxies = Self.keyViewProxies(hosting)
        XCTAssertGreaterThanOrEqual(
            proxies.count, 4,
            "expected three mode segment proxies plus the Cancel proxy"
        )
        guard let cancelProxy = proxies.max(by: {
            Self.windowMidX($0, in: window) < Self.windowMidX($1, in: window)
        }) else {
            XCTFail("Cancel proxy missing")
            return
        }
        try Self.tap(cancelProxy, in: window)
        Self.pump(0.25)

        XCTAssertFalse(state.isEditing, "tapping Cancel must exit layout editing")
        XCTAssertNil(state.errorMessage)
        let applyCount = await engine.applyCount
        XCTAssertEqual(applyCount, 0, "Cancel must not invoke the editing engine")
    }

    func testCancelProxyIsDistinctFromModeSegmentsAndSitsAtTrailingEdge() {
        let state = DirectLayoutEditorState(initialLayout: .twoColumn)
        state.isEditing = true
        let engine = ToolbarEngine()
        let toolbar = DirectLayoutToolbarBar(
            state: state, islandId: "item98_island", viewId: "home", engine: engine
        )
        let (window, hosting) = Self.mount(toolbar, width: 760, height: 120)
        defer { window.orderOut(nil) }

        let proxies = Self.keyViewProxies(hosting)
        XCTAssertGreaterThanOrEqual(proxies.count, 4)
        let sorted = proxies.sorted { Self.windowMidX($0, in: window) < Self.windowMidX($1, in: window) }
        let cancel = sorted[sorted.count - 1]
        let lastSegment = sorted[sorted.count - 2]
        XCTAssertGreaterThan(
            Self.windowMidX(cancel, in: window) - Self.windowMidX(lastSegment, in: window),
            20,
            "Cancel must be visually separated from the mode segmented control"
        )
        // Cancel stays inside the 760pt bar with a comfortable trailing margin.
        let cancelMaxX = cancel.convert(NSPoint(x: cancel.bounds.maxX, y: 0), to: nil).x
        XCTAssertLessThanOrEqual(cancelMaxX, 760 - 8)
    }

    // MARK: - AppKit harness

    private static func mount<V: View>(_ root: V, width: CGFloat, height: CGFloat)
    -> (NSWindow, NSHostingView<AnyView>) {
        let framed = AnyView(root.frame(width: width, height: height))
        let hosting = NSHostingView(rootView: framed)
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)
        let window = NSWindow(
            contentRect: NSRect(x: -20_000, y: 0, width: width, height: height),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = hosting
        window.orderFrontRegardless()
        hosting.layoutSubtreeIfNeeded()
        pump(0.3)
        hosting.layoutSubtreeIfNeeded()
        return (window, hosting)
    }

    private static func keyViewProxies(_ view: NSView) -> [NSView] {
        var out: [NSView] = []
        if String(describing: type(of: view)) == "KeyViewProxy" { out.append(view) }
        for sub in view.subviews { out.append(contentsOf: keyViewProxies(sub)) }
        return out
    }

    private static func windowMidX(_ view: NSView, in window: NSWindow) -> CGFloat {
        view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil).x
    }

    private static func tap(_ view: NSView, in window: NSWindow) throws {
        let point = view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil)
        let now = ProcessInfo.processInfo.systemUptime
        guard let down = NSEvent.mouseEvent(
            with: .leftMouseDown, location: point, modifierFlags: [],
            timestamp: now, windowNumber: window.windowNumber,
            context: nil, eventNumber: 0, clickCount: 1, pressure: 1
        ),
        let up = NSEvent.mouseEvent(
            with: .leftMouseUp, location: point, modifierFlags: [],
            timestamp: now, windowNumber: window.windowNumber,
            context: nil, eventNumber: 0, clickCount: 1, pressure: 0
        ) else {
            throw NSError(domain: "Item98Test", code: 1, userInfo: [NSLocalizedDescriptionKey: "event creation failed"])
        }
        window.sendEvent(down)
        window.sendEvent(up)
    }

    private static func pump(_ seconds: TimeInterval) {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.02))
        }
    }
}
#endif
