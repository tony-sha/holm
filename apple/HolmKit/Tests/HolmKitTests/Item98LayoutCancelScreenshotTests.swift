#if os(macOS)
import AppKit
import SwiftUI
import XCTest

@testable import HolmKit

/// Item 98 deterministic bitmap evidence for the layout-editor Cancel button.
///
/// Renders the real production `DirectLayoutToolbarBar` against **synthetic**
/// in-memory state and a no-op engine spy: no seed database, no network and no
/// real user data. PNGs are written to `evidence/item98-layout-cancel/shots/`
/// only when `HOLM_WRITE_ITEM98_SHOTS=1` is set, so a normal `swift test`
/// stays fast and artifact-free. Capture uses the same borderless offscreen
/// hosted-window `cacheDisplay` path as Item 95 (no global input, owner focus
/// untouched).
@MainActor
final class Item98LayoutCancelScreenshotTests: XCTestCase {

    private actor ShotEngine: DirectLayoutEditingEngine {
        func applyLayoutTweak(
            islandId: String, viewId: String, action: DirectLayoutTweakAction
        ) async throws -> DirectLayoutTweakOutcome {
            DirectLayoutTweakOutcome(
                newRevId: "rev_item98_shot", previousRevId: "rev_item98_shot_prev",
                summaryZh: "布局已调整", summaryEn: "Layout adjusted"
            )
        }
        func undoLayoutTweak(islandId: String, previousRevId: String) async throws {}
    }

    func testGenerateItem98CancelShots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_ITEM98_SHOTS"] == "1" else {
            return
        }

        let directory = evidenceDirectory()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)

        let savedLanguage = UserDefaults.standard.string(forKey: AppLanguage.userDefaultsKey)
        defer {
            if let savedLanguage {
                UserDefaults.standard.set(savedLanguage, forKey: AppLanguage.userDefaultsKey)
            } else {
                UserDefaults.standard.removeObject(forKey: AppLanguage.userDefaultsKey)
            }
        }

        // MARK: 1. Chinese toolbar, wide — 取消 at the trailing edge.
        UserDefaults.standard.set("zh-Hans", forKey: AppLanguage.userDefaultsKey)
        let zhState = makeState(error: nil)
        let zhBar = DirectLayoutToolbarBar(
            state: zhState, islandId: "synthetic_island", viewId: "home", engine: ShotEngine()
        )
        try await writePNG(
            "item98-01-toolbar-zh.png",
            captureHosted(canvas(zhBar, width: 880), width: 880, height: 118),
            directory: directory
        )

        // MARK: 2. English toolbar, wide — Cancel at the trailing edge.
        UserDefaults.standard.set("en", forKey: AppLanguage.userDefaultsKey)
        let enState = makeState(error: nil)
        let enBar = DirectLayoutToolbarBar(
            state: enState, islandId: "synthetic_island", viewId: "home", engine: ShotEngine()
        )
        try await writePNG(
            "item98-02-toolbar-en.png",
            captureHosted(canvas(enBar, width: 880), width: 880, height: 118),
            directory: directory
        )

        // MARK: 3. Chinese toolbar on a phone-width canvas — mode control and
        // Cancel stay fully visible; only the explanatory copy truncates.
        UserDefaults.standard.set("zh-Hans", forKey: AppLanguage.userDefaultsKey)
        let narrowState = makeState(error: nil)
        let narrowBar = DirectLayoutToolbarBar(
            state: narrowState, islandId: "synthetic_island", viewId: "home", engine: ShotEngine()
        )
        try await writePNG(
            "item98-03-toolbar-narrow-zh.png",
            captureHosted(canvas(narrowBar, width: 390), width: 390, height: 118),
            directory: directory
        )

        // MARK: 4. Chinese toolbar with a transient error banner — Cancel is
        // still present above the error row and remains the exit action.
        let errorState = makeState(error: "区块标题不能为空")
        let errorBar = DirectLayoutToolbarBar(
            state: errorState, islandId: "synthetic_island", viewId: "home", engine: ShotEngine()
        )
        try await writePNG(
            "item98-04-toolbar-error-zh.png",
            captureHosted(canvas(errorBar, width: 880), width: 880, height: 168),
            directory: directory
        )

        print("ITEM98_SHOTS_DONE \(directory.path)")
    }

    // MARK: - Helpers

    private func makeState(error: String?) -> DirectLayoutEditorState {
        let state = DirectLayoutEditorState(initialLayout: .twoColumn)
        state.isEditing = true
        state.syncPageLayout(mode: .twoColumn, hasArchetype: true, layoutExplicit: true)
        state.errorMessage = error
        return state
    }

    private func canvas<Content: View>(_ content: Content, width: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            content
            Spacer(minLength: 0)
        }
        .frame(width: width, alignment: .topLeading)
        .padding(14)
        .background(Color(red: 0.949, green: 0.949, blue: 0.965))
        .environment(\.colorScheme, .light)
    }

    private func captureHosted<V: View>(_ view: V, width: CGFloat, height: CGFloat) async -> Data? {
        let hosting = NSHostingView(rootView: view)
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)
        let window = NSWindow(
            contentRect: NSRect(x: -20_000, y: 0, width: width, height: height),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.backgroundColor = NSColor(red: 0.949, green: 0.949, blue: 0.965, alpha: 1)
        window.contentView = hosting
        window.ignoresMouseEvents = true
        window.orderFrontRegardless()

        hosting.layoutSubtreeIfNeeded()
        pumpRunLoop(0.3)
        hosting.layoutSubtreeIfNeeded()
        pumpRunLoop(0.15)
        hosting.layoutSubtreeIfNeeded()

        defer { window.orderOut(nil) }

        guard let rep = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds) else {
            return nil
        }
        hosting.cacheDisplay(in: hosting.bounds, to: rep)
        return rep.representation(using: .png, properties: [:])
    }

    private func writePNG(_ name: String, _ data: Data?, directory: URL) async throws {
        guard let data else {
            XCTFail("failed to render \(name)")
            return
        }
        let url = directory.appendingPathComponent(name)
        try data.write(to: url, options: .atomic)
        print("SHOT_WRITTEN \(name) (\(data.count) bytes)")
    }

    private func pumpRunLoop(_ seconds: TimeInterval) {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.02))
        }
    }

    private func evidenceDirectory() -> URL {
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<8 {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("Package.swift").path) {
                let repoRoot = dir.deletingLastPathComponent()
                return repoRoot.appendingPathComponent("evidence/item98-layout-cancel/shots",
                                                       isDirectory: true)
            }
            dir = dir.deletingLastPathComponent()
        }
        return URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("evidence/item98-layout-cancel/shots", isDirectory: true)
    }
}
#endif
