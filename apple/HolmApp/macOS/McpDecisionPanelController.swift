#if os(macOS)
import AppKit
import HolmKit
import SwiftUI

/// Native macOS floating `NSPanel` host for bidirectional MCP human-in-the-loop decisions.
///
/// Key guarantees (Design v2.1 §3.5.3, v1.3.1 non-focus-stealing patch):
/// - Uses `.nonactivatingPanel` + `becomesKeyOnlyIfNeeded = true` and `orderFrontRegardless()`
///   so passive arrivals float above active apps/full-screen spaces without stealing keyboard focus.
/// - Brings panel to front ONLY when a brand-new `requestId` arrives (never steals focus on 1s ticks).
/// - Completely skips window creation under `XCTestConfigurationFilePath` or `HOLM_DISABLE_MCP_PANEL_POPUP=1`.
/// - Closing the panel via window `×` cancels the active request atomically.
@MainActor
public final class McpDecisionPanelController: NSObject, NSWindowDelegate {
    public let coordinator: McpDecisionPanelCoordinator

    private let languageProvider: @MainActor () -> AppLanguage
    private var panel: NSPanel?
    private var isClosingProgrammatically = false

    public static var isPopupSuppressedByEnvironment: Bool {
        let env = ProcessInfo.processInfo.environment
        if env["XCTestConfigurationFilePath"] != nil {
            return true
        }
        if env["HOLM_DISABLE_MCP_PANEL_POPUP"] == "1" {
            return true
        }
        return false
    }

    public init(
        engineService: HolmEngineService,
        pollInterval: TimeInterval = 1.0,
        languageProvider: @escaping @MainActor () -> AppLanguage,
        onDidMutateLocalPanelTable: (@MainActor () -> Void)? = nil,
        onOpenIsland: (@MainActor (String) -> Void)? = nil
    ) {
        self.coordinator = McpDecisionPanelCoordinator(
            engineService: engineService,
            pollInterval: pollInterval
        )
        self.languageProvider = languageProvider
        super.init()

        self.coordinator.onDidMutateLocalPanelTable = onDidMutateLocalPanelTable
        self.coordinator.onOpenIsland = onOpenIsland
        self.coordinator.onNewRequestArrived = { [weak self] _ in
            self?.presentPanelForNewRequest()
        }
        self.coordinator.onAllRequestsDismissed = { [weak self] in
            self?.hidePanel()
        }
    }

    deinit {
        coordinator.stopCountdownLoop()
    }

    public func refreshPendingRequests() async {
        await coordinator.refreshPendingRequests()
    }

    /// Presents an in-process demonstration panel via the same non-activating `NSPanel` host
    /// without touching SQLite or starting background DB polling.
    public func presentLocalDemo(_ record: McpPanelRequestRecord) {
        coordinator.presentLocalDemo(record)
    }

    public func hidePanel() {
        coordinator.stopCountdownLoop()
        guard let panel else { return }
        isClosingProgrammatically = true
        panel.orderOut(nil)
        isClosingProgrammatically = false
    }

    static let passivePanelStyleMask: NSWindow.StyleMask = [
        .titled,
        .closable,
        .resizable,
        .fullSizeContentView,
        .nonactivatingPanel,
    ]

    static func makePanel(
        contentRect: NSRect = NSRect(x: 0, y: 0, width: 540, height: 620)
    ) -> NSPanel {
        let newPanel = NSPanel(
            contentRect: contentRect,
            styleMask: passivePanelStyleMask,
            backing: .buffered,
            defer: false
        )
        newPanel.title = "Holm"
        newPanel.titleVisibility = .hidden
        newPanel.titlebarAppearsTransparent = true
        newPanel.isFloatingPanel = true
        newPanel.becomesKeyOnlyIfNeeded = true
        newPanel.level = .floating
        newPanel.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
        newPanel.hidesOnDeactivate = false
        newPanel.isReleasedWhenClosed = false
        newPanel.minSize = NSSize(width: 480, height: 420)
        newPanel.maxSize = NSSize(width: 1120, height: 1000)
        return newPanel
    }

    static func presentPanelPassively(_ targetPanel: NSPanel) {
        targetPanel.orderFrontRegardless()
    }

    private func presentPanelForNewRequest() {
        guard !Self.isPopupSuppressedByEnvironment else { return }
        let targetPanel = ensurePanel()
        let desired = desiredPanelSize(for: coordinator.activePayload)
        if let screen = NSScreen.main?.visibleFrame {
            let w = min(desired.width, screen.width - 40)
            let h = min(desired.height, screen.height - 60)
            targetPanel.setContentSize(NSSize(width: w, height: h))
            targetPanel.center()
        } else {
            targetPanel.setContentSize(desired)
        }
        Self.presentPanelPassively(targetPanel)
    }

    func desiredPanelSize(for payload: McpPanelPayload?) -> NSSize {
        let wideKinds: Set<String> = ["artifact_canvas", "node_graph", "interval_track", "choice_cards", "code_diff"]
        let isWide = payload?.sections.contains { sec in
            guard let k = sec.kind?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() else { return false }
            return wideKinds.contains(k)
        } ?? false
        return isWide ? NSSize(width: 880, height: 760) : NSSize(width: 540, height: 620)
    }

    private func ensurePanel() -> NSPanel {
        if let existing = panel {
            return existing
        }

        let contentRect = NSRect(x: 0, y: 0, width: 540, height: 620)
        let newPanel = Self.makePanel(contentRect: contentRect)
        newPanel.delegate = self

        let rootView = McpDecisionPanelHostView(
            coordinator: coordinator,
            languageProvider: languageProvider
        )
        let hostingView = NSHostingView(rootView: rootView)
        hostingView.frame = contentRect
        newPanel.contentView = hostingView
        newPanel.center()

        panel = newPanel
        return newPanel
    }

    public func windowWillClose(_ notification: Notification) {
        guard !isClosingProgrammatically else { return }
        if coordinator.activeRequest != nil {
            Task { @MainActor [weak self] in
                _ = await self?.coordinator.cancelActiveRequest()
            }
        }
    }
}

private struct McpDecisionPanelHostView: View {
    @Bindable var coordinator: McpDecisionPanelCoordinator
    let languageProvider: @MainActor () -> AppLanguage

    var body: some View {
        let lang = languageProvider()
        McpDecisionPanelView(coordinator: coordinator, isEnglish: lang.isEnglish())
            .environment(\.locale, lang.effectiveLocale)
            .frame(minWidth: 500, idealWidth: 880, maxWidth: 1120, minHeight: 420, idealHeight: 620)
    }
}
#endif
