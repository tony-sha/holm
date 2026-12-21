#if os(macOS)
import AppKit
import HolmKit
import SwiftUI
import Testing
@testable import HolmMacApp

@Suite("Native macOS Sidebar", .serialized)
@MainActor
struct HolmNativeSidebarTests {
    @Test("Native list has exactly one selection and equally sized action rows", arguments: [220.0, 320.0])
    func testNativeSelectionAndLayout(width: Double) async throws {
        let model = HolmAppModel(engineClient: PreviewMockEngineClient())
        await model.store.loadIslands()
        let previousIslandId = try #require(model.store.currentIslandId)
        let window = NSWindow(
            contentRect: NSRect(x: -2000, y: -2000, width: width, height: 620),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        defer {
            window.orderOut(nil)
            window.contentView = nil
            window.close()
        }
        let host = NSHostingView(rootView: HolmHubListView(appModel: model).listStyle(.sidebar))
        window.contentView = host
        window.contentView?.frame = NSRect(x: 0, y: 0, width: width, height: 620)

        for appearance in [NSAppearance.Name.aqua, .darkAqua] {
            window.appearance = NSAppearance(named: appearance)
            await model.selectIsland(previousIslandId)
            model.isShaperPresented = false
            settle(host)
            let table = try #require(findOutline(in: host))
            let createActionRow = model.store.islands.count + 2
            #expect(table.selectedRowIndexes.count == 1)
            #expect(table.selectedRow == 1)
            #expect(table.rect(ofRow: createActionRow).height == table.rect(ofRow: createActionRow + 1).height)
            #expect(table.rect(ofRow: createActionRow).width == table.rect(ofRow: createActionRow + 1).width)

            await model.openShaperForNewIsland()
            let draftId = try #require(model.activeNewIslandDraftId)
            settle(host)
            #expect(model.sidebarSelection == .newIslandDraft(draftId))
            #expect(table.selectedRowIndexes.count == 1)

            if let directory = ProcessInfo.processInfo.environment["HOLM_SIDEBAR_SNAPSHOT_DIR"] {
                try capture(host, directory: directory, name: "\(appearance.rawValue)-\(Int(width))")
            }

            model.isSettingsPresented = true
            settle(host)
            #expect(table.selectedRowIndexes.count == 1)
            model.isSettingsPresented = false
            table.selectRowIndexes(IndexSet(integer: 1), byExtendingSelection: false)
            await Task.yield()
            settle(host)
            #expect(model.sidebarSelection == .island(previousIslandId))
            #expect(table.selectedRowIndexes == IndexSet(integer: 1))

            await model.selectNewIslandDraft(draftId)
            settle(host)
            model.isShaperPresented = false
            settle(host)
            #expect(table.selectedRowIndexes == IndexSet(integer: 1))

            await model.discardNewIslandDraft(draftId)
            settle(host)
        }
    }

    private func settle(_ view: NSView) {
        view.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))
        view.layoutSubtreeIfNeeded()
    }

    private func findOutline(in view: NSView) -> NSOutlineView? {
        if let outline = view as? NSOutlineView { return outline }
        for child in view.subviews {
            if let outline = findOutline(in: child) { return outline }
        }
        return nil
    }

    private func capture(_ view: NSView, directory: String, name: String) throws {
        let bitmap = try #require(view.bitmapImageRepForCachingDisplay(in: view.bounds))
        view.cacheDisplay(in: view.bounds, to: bitmap)
        let data = try #require(bitmap.representation(using: .png, properties: [:]))
        let folder = URL(fileURLWithPath: directory, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try data.write(to: folder.appendingPathComponent("\(name).png"))
    }
}
#endif
