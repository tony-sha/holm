#if os(macOS)
import AppKit
import SwiftUI
import XCTest

@testable import HolmKit

/// Item 103 deterministic bitmap evidence for the duplicate talk-bar fix.
///
/// Composes the **real** production `AgentTalkBarView` surfaces against a
/// scripted in-memory controller (no database, no network): the canvas
/// `.topBar` and the Shaper inspector's `.compact` bar share one controller,
/// exactly as in `IslandDetailContainer` / `ShaperOverlayView`.
///
/// Three captures:
/// 1. `item103-01-before-duplicate.png` — old behavior: canvas bar and panel
///    bar both visible while the inspector is open (the reported defect).
/// 2. `item103-02-after-single.png` — the Item103 gate hides the canvas bar;
///    only the panel's own input remains.
/// 3. `item103-03-restored.png` — inspector closed; the canvas bar returns.
///
/// PNGs are written to `evidence/item103-hide-duplicate-talk/shots/` only when
/// `HOLM_WRITE_ITEM103_SHOTS=1` is set; a normal `swift test` is a no-op.
/// Capture uses the same borderless offscreen hosted-window `cacheDisplay` path
/// as Item 98 (the full bar's AppKit-backed field does not rasterize via
/// `ImageRenderer`, but hosted caching captures it).
@MainActor
final class Item103TalkBarDuplicateScreenshotTests: XCTestCase {

    private let shotWidth: CGFloat = 1180
    private let shotHeight: CGFloat = 700

    func testGenerateItem103DuplicateBarShots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_ITEM103_SHOTS"] == "1" else {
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
        UserDefaults.standard.set("zh-Hans", forKey: AppLanguage.userDefaultsKey)

        let controller = makeController()

        // 1. Before the fix: the canvas bar stays mounted even with the panel open.
        try await writePNG(
            "item103-01-before-duplicate.png",
            captureHosted(
                composition(controller: controller, presented: true, useGate: false, caption: "修复前 · 右侧 Shaper 打开：两条输入栏并存"),
                width: shotWidth, height: shotHeight
            ),
            directory: directory
        )

        // 2. After the fix: the pure gate hides the canvas bar; panel bar remains.
        try await writePNG(
            "item103-02-after-single.png",
            captureHosted(
                composition(controller: controller, presented: true, useGate: true, caption: "修复后 · 同一状态：仅保留 Shaper 面板内一条输入栏"),
                width: shotWidth, height: shotHeight
            ),
            directory: directory
        )

        // 3. Panel closed: the canvas bar is restored.
        try await writePNG(
            "item103-03-restored.png",
            captureHosted(
                composition(controller: controller, presented: false, useGate: true, caption: "面板关闭 · 画布输入栏恢复"),
                width: shotWidth, height: shotHeight
            ),
            directory: directory
        )

        print("ITEM103_SHOTS_DONE \(directory.path)")
    }

    // MARK: - Synthetic composition

    private func composition(
        controller: AgentTalkController,
        presented: Bool,
        useGate: Bool,
        caption: String
    ) -> some View {
        HStack(spacing: 0) {
            canvasColumn(controller: controller, presented: presented, useGate: useGate)
            if presented {
                panelColumn(controller: controller)
            }
        }
        .frame(width: shotWidth, height: shotHeight)
        .overlay(alignment: .topLeading) {
            Text(caption)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.white)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(Capsule().fill(Color.black.opacity(0.55)))
                .padding(12)
        }
        .environment(\.colorScheme, .light)
    }

    private func canvasColumn(
        controller: AgentTalkController,
        presented: Bool,
        useGate: Bool
    ) -> some View {
        ZStack(alignment: .bottom) {
            Color(red: 0.949, green: 0.949, blue: 0.965)

            VStack(alignment: .leading, spacing: 14) {
                RoundedRectangle(cornerRadius: 10)
                    .fill(Color.white)
                    .frame(height: 54)
                    .overlay(alignment: .leading) {
                        VStack(alignment: .leading, spacing: 5) {
                            RoundedRectangle(cornerRadius: 4).fill(Color.gray.opacity(0.35)).frame(width: 168, height: 12)
                            RoundedRectangle(cornerRadius: 4).fill(Color.gray.opacity(0.2)).frame(width: 240, height: 9)
                        }
                        .padding(.leading, 16)
                    }
                ForEach(0..<4, id: \.self) { _ in
                    RoundedRectangle(cornerRadius: 10)
                        .fill(Color.white)
                        .frame(height: 86)
                        .overlay(alignment: .leading) {
                            VStack(alignment: .leading, spacing: 8) {
                                RoundedRectangle(cornerRadius: 4).fill(Color.gray.opacity(0.3)).frame(width: 120, height: 11)
                                RoundedRectangle(cornerRadius: 4).fill(Color.gray.opacity(0.18)).frame(width: 420, height: 9)
                                RoundedRectangle(cornerRadius: 4).fill(Color.gray.opacity(0.18)).frame(width: 300, height: 9)
                            }
                            .padding(16)
                        }
                }
                Spacer(minLength: 96)
            }
            .padding(18)

            if canvasBarVisible(presented: presented, useGate: useGate) {
                HStack {
                    Spacer(minLength: 0)
                    AgentTalkBarView(
                        controller: controller,
                        islandId: "synthetic_island",
                        islandName: "夜炉煮雪",
                        style: .topBar
                    )
                    .frame(maxWidth: 660)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 18)
                .padding(.bottom, 14)
            }
        }
        .frame(maxWidth: .infinity)
    }

    private func panelColumn(controller: AgentTalkController) -> some View {
        VStack(spacing: 0) {
            HStack {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Shaper · 构筑师")
                        .font(.system(size: 15, weight: .bold))
                    Text("右侧对话面板 · 独立输入绑定同一 agent 会话")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Image(systemName: "xmark.circle.fill")
                    .font(.system(size: 18))
                    .foregroundStyle(.gray.opacity(0.5))
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 14)

            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    bubble("帮我把本周的咖啡记录汇总一下。", mine: true)
                    bubble("好的，本周共记录 5 杯，较上周减少 2 杯。", mine: false)
                    bubble("需要我把趋势写进小岛首页吗？", mine: false)
                }
                .padding(16)
            }

            Divider()

            AgentTalkBarView(
                controller: controller,
                islandId: "synthetic_island",
                islandName: "夜炉煮雪",
                style: .compact
            )
            .padding(12)
            .background(Color.white)
        }
        .frame(width: 420)
        .background(Color.white)
        .overlay(alignment: .leading) {
            Rectangle().fill(Color.black.opacity(0.08)).frame(width: 1)
        }
    }

    private func bubble(_ text: String, mine: Bool) -> some View {
        Text(text)
            .font(.system(size: 13))
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(
                RoundedRectangle(cornerRadius: 14)
                    .fill(mine ? Color.accentColor : Color.gray.opacity(0.12))
            )
            .foregroundStyle(mine ? Color.white : Color.primary)
            .frame(maxWidth: .infinity, alignment: mine ? .trailing : .leading)
    }

    /// Mirrors `IslandDetailContainer`'s Item103 condition. In the "before"
    /// capture the gate is bypassed to reproduce the legacy two-bar layout.
    private func canvasBarVisible(presented: Bool, useGate: Bool) -> Bool {
        guard useGate else { return true }
        return CanvasTalkBarVisibilityPolicy.shouldShowIslandCanvasBar(
            isShaperPreviewVisible: false,
            isShaperPresented: presented
        )
    }

    // MARK: - Controller / capture helpers

    private func makeController() -> AgentTalkController {
        let transport = MockAgentTransport(responses: [])
        let engine = ScriptedToolEngine(toolHandler: { _, name, _, _ in
            AgentToolOutputModel(
                ok: true, toolName: name, sideEffect: .read, payloadJson: #"{"ok":true}"#
            )
        })
        let session = HolmAgentSession(engine: engine, transport: transport)
        return AgentTalkController(session: session, engine: engine)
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
        pumpRunLoop(0.5)
        hosting.layoutSubtreeIfNeeded()
        pumpRunLoop(0.25)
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
                return repoRoot.appendingPathComponent("evidence/item103-hide-duplicate-talk/shots",
                                                       isDirectory: true)
            }
            dir = dir.deletingLastPathComponent()
        }
        return URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("evidence/item103-hide-duplicate-talk/shots", isDirectory: true)
    }
}
#endif
