#if os(macOS)
import AppKit
import SwiftUI
import XCTest

@testable import HolmKit

/// Item 95 deterministic bitmap evidence.
///
/// Drives the **real bundled `caffeine_tracker` seed** through the real Rust core
/// (`LiveHolmEngineClient.inMemory`, fixed clock → no database, no network, and the
/// user's real `holm.sqlite` is never touched) and renders the production
/// `HolmPageView` + `DirectLayoutBlockOverlay` through a real hosted
/// `NSHostingView`/borderless `NSWindow` + `cacheDisplay` (the full
/// `ScrollView`/`LazyVStack` tree rasterizes blank under `ImageRenderer`).
///
/// Writes PNGs to `evidence/item95-layout-editor/shots/` only when
/// `HOLM_WRITE_ITEM95_SHOTS=1` is set, so a normal `swift test` stays fast and
/// artifact-free. The hosted window is borderless, positioned offscreen, never made
/// key/front-active and ordered out immediately, so the owner's focus is never
/// disturbed and no input is injected.
@MainActor
final class Item95LayoutEditorScreenshotTests: XCTestCase {

    private actor ShotEngine: DirectLayoutEditingEngine {
        func applyLayoutTweak(
            islandId: String, viewId: String, action: DirectLayoutTweakAction
        ) async throws -> DirectLayoutTweakOutcome {
            DirectLayoutTweakOutcome(
                newRevId: "rev_shot", previousRevId: "rev_shot_prev",
                summaryZh: "布局已调整", summaryEn: "Layout adjusted"
            )
        }
        func undoLayoutTweak(islandId: String, previousRevId: String) async throws {}
    }

    func testGenerateItem95LayoutShots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_ITEM95_SHOTS"] == "1" else {
            return
        }

        let directory = evidenceDirectory()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)

        let savedLanguage = UserDefaults.standard.string(forKey: AppLanguage.userDefaultsKey)
        UserDefaults.standard.set("zh-Hans", forKey: AppLanguage.userDefaultsKey)
        defer {
            if let savedLanguage {
                UserDefaults.standard.set(savedLanguage, forKey: AppLanguage.userDefaultsKey)
            } else {
                UserDefaults.standard.removeObject(forKey: AppLanguage.userDefaultsKey)
            }
        }

        let nowMs: Int64 = 1_800_000_000_000
        let tz: Int32 = 8 * 3600
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { nowMs },
            tzOffsetProvider: { tz }
        )
        _ = try await client.installBundledSeedsIfEmpty()

        let store = IslandStore(engine: HolmEngineService(client: SpyEngineClient()))
        let state = DirectLayoutEditorState(initialLayout: .twoColumn)
        let shotEngine = ShotEngine()
        let scope = DirectLayoutEditingScope(
            state: state, islandId: "caffeine_tracker", viewId: "home", engine: shotEngine
        )

        func snapshot() async throws -> ResolvedArena {
            try await client.loadIslandSnapshot(
                islandId: "caffeine_tracker", viewId: "home", params: [:], viewState: [:],
                nowMs: nowMs, tzOffsetSecs: tz
            )
        }

        func pageView(_ arena: ResolvedArena, editing: Bool) -> some View {
            let root = arena.rootNode!
            guard case let .page(props) = root.kind else {
                return AnyView(Text("missing page root"))
            }
            let mode = DirectLayoutPageSync.pageMode(from: arena)
            state.isEditing = editing
            state.syncPageLayout(
                mode: mode,
                hasArchetype: DirectLayoutPageSync.hasArchetype(from: arena),
                layoutExplicit: DirectLayoutPageSync.layoutExplicit(from: arena)
            )
            let ctx = RenderContext(arena: arena, store: store, viewId: "home")
            return AnyView(
                HolmPageView(node: root, props: props, context: ctx)
                    .environment(\.directLayoutEditingScope, scope)
                    .environment(\.colorScheme, .light)
                    .frame(width: 1440, height: 1560, alignment: .top)
            )
        }

        func editCanvas(_ arena: ResolvedArena) -> some View {
            let toolbar = DirectLayoutToolbarBar(
                state: state, islandId: "caffeine_tracker", viewId: "home", engine: shotEngine
            )
            return VStack(alignment: .leading, spacing: 10) {
                toolbar
                pageView(arena, editing: true)
            }
            .frame(width: 1440, alignment: .topLeading)
            .padding(12)
            .background(Color(red: 0.949, green: 0.949, blue: 0.965))
            .environment(\.colorScheme, .light)
        }

        // MARK: 1. Browse — wide dual archetype seed, zero chrome.
        let dual = try await snapshot()
        try await writePNG("item95-01-browse-dual-clean.png",
                           captureHosted(pageView(dual, editing: false), width: 1440, height: 1560),
                           directory: directory)

        // MARK: 2. Edit mode over the same dual page — toolbar + ellipsis badges.
        try await writePNG("item95-02-edit-dual.png",
                           captureHosted(editCanvas(dual), width: 1464, height: 1660),
                           directory: directory)

        // MARK: 3. Open block menu (isolated composition of the production items).
        let root = dual.rootNode!
        let ctx = RenderContext(arena: dual, store: store, viewId: "home")
        let children = ctx.children(of: root)
        let entries = children.enumerated().map { idx, node in
            (node: node,
             index: idx,
             info: DirectLayoutBlockInfoFactory.make(
                 node: node, index: idx, totalCount: children.count, isEnglish: false
             ))
        }
        // Prefer a middle, titled section so the shot shows 上移 + 下移 + 重命名 +
        // 分栏位置 + 移除 in one authentic menu.
        let rich = entries.first {
            $0.info.supportsRename && $0.info.canMoveUp && $0.info.canMoveDown
        } ?? entries.first { $0.info.supportsRename } ?? entries.first
        if let rich {
            // Explicit Dual over an archetype page routes to the planner
            // branch, which is the state that exposes Column placement.
            state.syncPageLayout(mode: .twoColumn, hasArchetype: true, layoutExplicit: true)
            let menu = VStack(alignment: .leading, spacing: 3) {
                DirectLayoutBlockMenuItems(
                    state: state, block: rich.info, islandId: "caffeine_tracker",
                    engine: shotEngine
                )
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(width: 300, alignment: .leading)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.black.opacity(0.12), lineWidth: 1))
            .shadow(color: .black.opacity(0.18), radius: 14, x: 0, y: 6)
            .padding(28)
            .background(Color(red: 0.86, green: 0.87, blue: 0.91))
            .environment(\.colorScheme, .light)
            try await writePNG("item95-03-menu-open.png",
                               capture(menu, width: 360, height: 560),
                               directory: directory)
        }

        // MARK: 3b. Grid-capable block menu — 列数 submenu + 分栏位置.
        if let grid = entries.first(where: { $0.info.supportsGridColumns }) {
            state.syncPageLayout(mode: .twoColumn, hasArchetype: true, layoutExplicit: true)
            let gridMenu = VStack(alignment: .leading, spacing: 3) {
                DirectLayoutBlockMenuItems(
                    state: state, block: grid.info, islandId: "caffeine_tracker",
                    engine: shotEngine
                )
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .frame(width: 300, alignment: .leading)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.black.opacity(0.12), lineWidth: 1))
            .shadow(color: .black.opacity(0.18), radius: 14, x: 0, y: 6)
            .padding(28)
            .background(Color(red: 0.86, green: 0.87, blue: 0.91))
            .environment(\.colorScheme, .light)
            try await writePNG("item95-03b-menu-grid-columns.png",
                               capture(gridMenu, width: 360, height: 420),
                               directory: directory)
        }

        // MARK: 4. Switch to single through the REAL engine + reload → plain stack.
        _ = try await client.applyLayoutTweak(
            islandId: "caffeine_tracker", viewId: "home",
            action: .setPageLayout(.singleColumn),
            nowMs: nowMs, tzOffsetSecs: tz
        )
        let single = try await snapshot()
        try await writePNG("item95-04-edit-single-stack.png",
                           captureHosted(editCanvas(single), width: 1464, height: 1660),
                           directory: directory)

        // MARK: 5. Switch back to dual through the REAL engine + reload → restored wide design.
        _ = try await client.applyLayoutTweak(
            islandId: "caffeine_tracker", viewId: "home",
            action: .setPageLayout(.twoColumn),
            nowMs: nowMs, tzOffsetSecs: tz
        )
        let restoredDual = try await snapshot()
        try await writePNG("item95-05-edit-dual-restored.png",
                           captureHosted(editCanvas(restoredDual), width: 1464, height: 1660),
                           directory: directory)

        print("ITEM95_SHOTS_DONE \(directory.path)")
    }

    // MARK: - Rendering / IO

    private func capture<V: View>(_ view: V, width: CGFloat, height: CGFloat, scale: CGFloat = 2) async -> Data? {
        let renderer = ImageRenderer(content: view)
        renderer.scale = scale
        renderer.proposedSize = ProposedViewSize(width: width, height: height)
        // First pass performs layout and fires `onGeometryChange`; let the resulting
        // `isWideLayout` state commit, then re-render so the dual archetype composition
        // is captured in its wide form.
        _ = renderer.nsImage
        await pumpRunLoop(0.15)
        guard let nsImage = renderer.nsImage else { return nil }
        guard let tiff = nsImage.tiffRepresentation,
              let bitmap = NSBitmapImageRep(data: tiff),
              let png = bitmap.representation(using: .png, properties: [:]) else {
            return nil
        }
        return png
    }

    /// Full-tree capture through a real hosted window. `HolmPageView` uses a
    /// `ScrollView` + `LazyVStack` and an `onGeometryChange`-driven `isWideLayout`
    /// flag; neither rasterizes reliably under `ImageRenderer`. A borderless,
    /// offscreen `NSWindow` + `NSHostingView` lays the tree out for real and
    /// `cacheDisplay` produces the bitmap. The window is never made key/active and is
    /// ordered out immediately, so the owner's focus is untouched.
    private func captureHosted<V: View>(_ view: V, width: CGFloat, height: CGFloat) async -> Data? {
        let hosting = NSHostingView(rootView: view)
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)
        hosting.autoresizingMask = []

        let window = NSWindow(
            contentRect: NSRect(x: -20_000, y: 0, width: width, height: height),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.backgroundColor = NSColor(red: 0.949, green: 0.949, blue: 0.965, alpha: 1)
        window.contentView = hosting
        window.ignoresMouseEvents = true
        window.orderFrontRegardless()

        hosting.layoutSubtreeIfNeeded()
        // Let the first geometry pass flip `isWideLayout` (threshold 820pt) and the
        // archetype branch commit, then lay out once more before caching.
        await pumpRunLoop(0.35)
        hosting.layoutSubtreeIfNeeded()
        await pumpRunLoop(0.2)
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

    private func evidenceDirectory() -> URL {
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<8 {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("Package.swift").path) {
                let repoRoot = dir.deletingLastPathComponent()
                return repoRoot.appendingPathComponent("evidence/item95-layout-editor/shots",
                                                       isDirectory: true)
            }
            dir = dir.deletingLastPathComponent()
        }
        return URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("evidence/item95-layout-editor/shots", isDirectory: true)
    }
}
#endif
