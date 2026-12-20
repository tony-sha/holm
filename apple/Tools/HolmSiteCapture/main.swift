import AppKit
import Foundation
import HolmKit
import SwiftUI

/// Offscreen snapshots of the production renderer, using only in-memory synthetic data.
/// No app preferences, Keychain, user databases, screenshots or network services are read.
@main
struct HolmSiteCapture {
    @MainActor
    static func main() async throws {
        let output = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? "build/site-captures")
        try FileManager.default.createDirectory(at: output, withIntermediateDirectories: true)
        NSApplication.shared.setActivationPolicy(.prohibited)
        let now: Int64 = 1_797_681_600_000 // 2026-12-19 12:00 UTC; fixed synthetic timeline.
        let client = try LiveHolmEngineClient.inMemory(nowMsProvider: { now }, tzOffsetProvider: { 0 })
        _ = try await client.installBundledSeedsIfEmpty()
        let engine = HolmEngineService(client: client)
        for (day, mg) in [90.0, 140, 65, 180, 120, 80, 185].enumerated() {
            let outcome = try await engine.executeAction(
                islandId: "caffeine_tracker", actionId: "create_entry",
                formDraft: ["drink": .text("演示咖啡"), "mg": .float(mg),
                            "size_ml": .float(250), "note": .text("合成数据"),
                            "taken_at": .timestampMs(now - Int64(6 - day) * 86_400_000)],
                viewId: "home", nowMs: now, tzOffsetSecs: 0
            )
            guard outcome.succeeded else { fatalError("Synthetic fixture rejected") }
        }
        let store = IslandStore(engine: engine)
        let original = try await engine.loadIslandSnapshot(
            islandId: "caffeine_tracker", viewId: "home", nowMs: now, tzOffsetSecs: 0
        )
        try snapshot(ArenaRootView(arena: original, store: store), name: "local-island", output: output)
        let coordinator = ShaperCoordinator(engine: engine, llmClient: DemoScriptedLlmClient(simulatedDelay: .zero))
        await coordinator.startDemoShaping(islandId: "caffeine_tracker", simulatedDelay: .zero).value
        guard case let .preview(_, summary, changes, arena) = coordinator.phase else {
            fatalError("Real Rust demo pipeline did not produce a preview")
        }
        try snapshot(VStack(spacing: 0) {
            ArenaRootView(arena: arena, store: store, isPreviewMode: true)
            GhostPreviewBanner(summary: summary, changeItems: changes, onApply: {}, onDiscard: {})
        }, name: "ghost-preview", output: output)
        print("Captured two real HolmKit views through SQLite + Rust; synthetic fixtures, scripted LLM, no network.")
    }

    @MainActor
    static func snapshot<Content: View>(_ content: Content, name: String, output: URL) throws {
        let view = content
            .frame(width: 1120, height: 520)
            .background(Color(nsColor: .windowBackgroundColor))
            .environment(\.locale, Locale(identifier: "zh_CN"))
            .environment(\.timeZone, TimeZone(secondsFromGMT: 0)!)
            .preferredColorScheme(.light)
        // A hosting window is necessary: ImageRenderer omits AppKit-backed ScrollViews.
        let hosting = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: NSRect(x: -4000, y: 0, width: 1120, height: 520),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: .aqua)
        window.contentView = hosting
        window.orderBack(nil)
        hosting.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.3))
        hosting.displayIfNeeded()
        guard let bitmap = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds) else {
            fatalError("Native snapshot rendering failed")
        }
        hosting.cacheDisplay(in: hosting.bounds, to: bitmap)
        window.orderOut(nil)
        guard let png = bitmap.representation(using: .png, properties: [:]) else { fatalError("PNG encoding failed") }
        try png.write(to: output.appendingPathComponent(name + ".png"))
        // Text SVG wrapper makes the generated native bitmap reviewable through apply_patch.
        let svg = """
        <svg xmlns="http://www.w3.org/2000/svg" width="1120" height="520" viewBox="0 0 1120 520">
          <title>HolmKit native renderer · synthetic data · \(name)</title>
          <image width="1120" height="740" href="data:image/png;base64,\(png.base64EncodedString())"/>
        </svg>
        """
        try svg.write(to: output.appendingPathComponent(name + ".svg"), atomically: true, encoding: .utf8)
    }
}
