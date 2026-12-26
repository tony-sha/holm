import AppKit
import SwiftUI
import XCTest

@testable import HolmKit

// Item 85 (Apple part) — A8 real-AI custom-theme chain.
//
// Layer / boundary statement
// ---------------------------
// The ONLY doubled component is the language-model transport: `MockAgentTransport`
// plays back a scripted `set_theme` tool call (a realistic 暮光珊瑚 custom-design
// payload) followed by the final assistant text. No network, API key, or real model
// gateway is required, so this test is deterministic and runs in CI/offline.
//
// Everything downstream of the model boundary is the REAL production stack:
//   AgentTalkController -> HolmAgentSession loop -> LiveHolmEngineClient
//   -> real Rust holm-agent-bridge `set_theme` handler (tolerant-arg normalization,
//      `normalize_custom_theme_design`, WCAG contrast healing, dry-run + sandbox preview)
//   -> real `AgentTalkController.decodeThemeSpec` (theme_patch -> HolmThemeSpec)
//   -> real `ThemeStudioStore` (the @Observable UI store backing ThemeStudioView)
//   -> real `HolmEngineService.setIslandTheme` -> Rust revision persistence
//   -> a BRAND-NEW `LiveHolmEngineClient` opened on the same temp SQLite file (true
//      reopen/re-read) -> preset switch through the same store -> reopen again.
//
// This is deliberately NOT a fixed-mock validation of the model: the model output is
// scripted at the transport edge, but the entire theme understanding/normalization/
// persistence/reopen behavior is the real Rust + Swift implementation. A genuine
// end-to-end model run remains gated on a configured gateway/credentials (the existing
// XCUITest `testA8CustomThemeSaveReopenAndPreset`), which clean-seed/offline cannot reach.
@MainActor
final class RealThemeCustomDesignChainTests: XCTestCase {

    private let islandId = "caffeine_tracker"
    private let fixedNowMs: Int64 = 1_800_000_000_000
    private let tzOffsetSecs: Int32 = 8 * 3600

    // MARK: - Full chain: real preview -> real UI store apply -> reopen -> preset -> reopen

    func testCustomThemePreviewStoreApplyReopenAndPresetSwitch() async throws {
        let dbURL = try makeTempDatabaseURL()
        defer { try? FileManager.default.removeItem(at: dbURL.deletingLastPathComponent()) }
        let dbPath = dbURL.path

        // 1) Generate the custom-theme preview through the REAL agent loop + Rust engine.
        let committedDraft = try await generateCustomThemePreviewAndApplyViaStore(dbPath: dbPath)

        let committedDesign = try XCTUnwrap(committedDraft.customDesign,
                                            "committed store draft must carry customDesign")
        XCTAssertEqual(committedDesign.customThemeName, "暮光珊瑚")
        XCTAssertEqual(committedDesign.appearance, .dark)
        XCTAssertEqual(committedDesign.cardRadius, 18)
        XCTAssertEqual(committedDesign.borderWidth, 1)
        XCTAssertEqual(committedDesign.shadowStyle, "soft")
        XCTAssertEqual(committedDesign.surfacePattern, "none")
        XCTAssertTrue(committedDesign.accent?.hasPrefix("#") == true)
        XCTAssertTrue(committedDesign.canvasBg?.hasPrefix("#") == true)

        // 2) Reopen the persisted DB with a fresh engine and re-read the theme.
        let reopenedClient = try LiveHolmEngineClient(
            dbPath: dbPath, nowMsProvider: { [fixedNowMs] in fixedNowMs },
            tzOffsetProvider: { [tzOffsetSecs] in tzOffsetSecs }
        )
        let reopenedTheme = try await reopenedClient.getIslandTheme(islandId: islandId)
        let reopenedDesign = try XCTUnwrap(
            reopenedTheme.customDesign,
            "custom_design must survive a fresh process-like reopen of the SQLite file"
        )
        XCTAssertEqual(reopenedDesign.customThemeName, "暮光珊瑚")
        XCTAssertEqual(reopenedDesign.appearance, .dark)
        XCTAssertEqual(reopenedDesign.cardRadius, 18)
        XCTAssertEqual(reopenedDesign.borderWidth, 1)
        XCTAssertEqual(reopenedDesign.shadowStyle, "soft")
        XCTAssertEqual(reopenedDesign.surfacePattern, "none")
        // The normalized hex tokens must round-trip through Rust persistence + FFI mapping.
        XCTAssertEqual(reopenedDesign.accent, committedDesign.accent)
        XCTAssertEqual(reopenedDesign.canvasBg, committedDesign.canvasBg)
        XCTAssertEqual(reopenedDesign.cardBg, committedDesign.cardBg)
        XCTAssertEqual(reopenedDesign.inkPrimary, committedDesign.inkPrimary)
        XCTAssertEqual(reopenedDesign.borderColor, committedDesign.borderColor)

        // 3) Switch back to a curated preset through the REAL ThemeStudioStore and save.
        let reopenedService = HolmEngineService(client: reopenedClient)
        let presetStore = ThemeStudioStore(initial: reopenedTheme)
        presetStore.selectStyle(.warmClay)
        XCTAssertEqual(presetStore.draft.style, .warmClay)
        XCTAssertNil(presetStore.draft.customDesign,
                     "selecting a preset must clear Agent custom design in the UI store")

        let presetSaved = await presetStore.commit { spec in
            _ = try await reopenedService.setIslandTheme(
                islandId: islandId, theme: spec, nowMs: fixedNowMs
            )
        }
        XCTAssertTrue(presetSaved, "preset commit must succeed: \(presetStore.lastError ?? "unknown")")

        // 4) Reopen once more and assert the custom design is gone and the preset is stored.
        let presetClient = try LiveHolmEngineClient(
            dbPath: dbPath, nowMsProvider: { [fixedNowMs] in fixedNowMs },
            tzOffsetProvider: { [tzOffsetSecs] in tzOffsetSecs }
        )
        let presetTheme = try await presetClient.getIslandTheme(islandId: islandId)
        XCTAssertEqual(presetTheme.style, .warmClay)
        XCTAssertNil(presetTheme.customDesign,
                     "switching back to a preset must persistently clear custom_design after reopen")
    }

    // MARK: - Canonical Apply button path: confirm the real Rust sandbox preview

    func testApplyActivePreviewConfirmsRealSandboxThemePatchAndPersists() async throws {
        let dbURL = try makeTempDatabaseURL()
        defer { try? FileManager.default.removeItem(at: dbURL.deletingLastPathComponent()) }
        let dbPath = dbURL.path

        let client = try LiveHolmEngineClient(
            dbPath: dbPath, nowMsProvider: { [fixedNowMs] in fixedNowMs },
            tzOffsetProvider: { [tzOffsetSecs] in tzOffsetSecs }
        )
        _ = try await client.installBundledSeedsIfEmpty()

        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "theme_sandbox_1", name: "set_theme", argsJson: Self.customThemeArgs)
            ]),
            AgentChatResponse(text: "主题预览已生成。", toolCalls: [])
        ])
        let session = HolmAgentSession(engine: client, transport: transport)
        let controller = AgentTalkController(session: session, engine: client)

        controller.submit(islandId: islandId, explicitPrompt: "应用暮光珊瑚定制主题")
        await waitUntilIdle(controller)

        let proposal = try XCTUnwrap(controller.activePreviewProposal,
                                   "real set_theme must emit a sandbox preview proposal")
        XCTAssertEqual(proposal.kind, .theme)
        XCTAssertEqual(proposal.toolName, "set_theme")
        let decoded = AgentTalkController.decodeThemeSpec(from: proposal.payloadJson)
        XCTAssertEqual(decoded?.customDesign?.customThemeName, "暮光珊瑚")

        // This is exactly the IslandDetailContainer "Apply" button action.
        await controller.applyActivePreview()
        XCTAssertNil(controller.activePreviewProposal)

        // Reopen a fresh engine and verify the Rust PatchOp ThemeUpdate was committed.
        let reopened = try LiveHolmEngineClient(
            dbPath: dbPath, nowMsProvider: { [fixedNowMs] in fixedNowMs },
            tzOffsetProvider: { [tzOffsetSecs] in tzOffsetSecs }
        )
        let theme = try await reopened.getIslandTheme(islandId: islandId)
        XCTAssertEqual(theme.customDesign?.customThemeName, "暮光珊瑚")
        XCTAssertEqual(theme.customDesign?.appearance, .dark)
    }

    // MARK: - Bitmap evidence (opt-in)

    /// Renders the REAL ThemeStudioView for both the agent-generated custom theme and a
    /// curated preset, proving the UI store surfaces the chain's persisted spec.
    /// Writes only when HOLM_WRITE_THEME_SHOTS=1.
    func testGenerateThemeChainShots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_THEME_SHOTS"] == "1" else { return }

        let dbURL = try makeTempDatabaseURL()
        defer { try? FileManager.default.removeItem(at: dbURL.deletingLastPathComponent()) }

        let customDraft = try await generateCustomThemePreviewAndApplyViaStore(dbPath: dbURL.path)
        let directory = evidenceDirectory()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)

        let customStudio = ThemeStudioView(
            islandName: "咖啡因雷达",
            initialTheme: customDraft,
            onSave: { _ in }
        )
        writeHostingPNG(customStudio, name: "theme-custom-twilight-coral-studio-zh.png",
                        width: 640, height: 880, directory: directory)

        let presetStudio = ThemeStudioView(
            islandName: "咖啡因雷达",
            initialTheme: HolmThemeSpec(style: .warmClay),
            onSave: { _ in }
        )
        writeHostingPNG(presetStudio, name: "theme-preset-warm-clay-studio-zh.png",
                        width: 640, height: 880, directory: directory)

        print("THEME_SHOTS_WRITTEN to \(directory.path)")
    }

    // MARK: - Helpers

    /// Runs the scripted model against the real engine, decodes the preview through the
    /// production controller path, and commits it via the real `ThemeStudioStore`.
    /// Returns the store's committed draft so callers can assert normalized tokens.
    private func generateCustomThemePreviewAndApplyViaStore(dbPath: String) async throws -> HolmThemeSpec {
        let client = try LiveHolmEngineClient(
            dbPath: dbPath, nowMsProvider: { [fixedNowMs] in fixedNowMs },
            tzOffsetProvider: { [tzOffsetSecs] in tzOffsetSecs }
        )
        _ = try await client.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: client)

        let transport = MockAgentTransport(responses: [
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "theme_store_1", name: "set_theme", argsJson: Self.customThemeArgs)
            ]),
            AgentChatResponse(text: "已生成「暮光珊瑚」定制主题。", toolCalls: [])
        ])
        let session = HolmAgentSession(engine: client, transport: transport)
        let controller = AgentTalkController(session: session, engine: client)

        controller.submit(islandId: islandId, explicitPrompt: "把主题改成暮光珊瑚暗色定制风")
        await waitUntilIdle(controller)

        // Production event handler maps .previewReady -> decodeThemeSpec -> livePreviewTheme.
        let previewTheme = try XCTUnwrap(
            controller.livePreviewTheme,
            "controller must decode the real Rust theme_patch into livePreviewTheme"
        )
        let design = try XCTUnwrap(previewTheme.customDesign)
        XCTAssertEqual(design.customThemeName, "暮光珊瑚")

        // Real UI store (same type ThemeStudioView instantiates) seeded from the preview.
        let store = ThemeStudioStore(initial: previewTheme)
        let saved = await store.commit { spec in
            // Mirrors HolmAppModel.saveActiveTheme -> HolmEngineService.setIslandTheme.
            _ = try await service.setIslandTheme(
                islandId: islandId, theme: spec, nowMs: fixedNowMs
            )
        }
        XCTAssertTrue(saved, "ThemeStudioStore commit through the real engine must succeed: "
                      + (store.lastError ?? "unknown error"))
        return store.draft
    }

    private func waitUntilIdle(_ controller: AgentTalkController, timeout: TimeInterval = 10) async {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if !controller.isRunning { return }
            try? await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertFalse(controller.isRunning, "scripted real-engine theme run should finish")
    }

    private func makeTempDatabaseURL() throws -> URL {
        let dir = URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true)
            .appendingPathComponent("holm-theme-chain-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("holm-theme.sqlite")
    }

    /// Realistic model-emitted `set_theme` arguments for a "暮光珊瑚" dark custom theme.
    /// `island_id` is required by the Rust handler and is normally supplied by the model/context.
    private static let customThemeArgs = #"""
    {
      "island_id": "caffeine_tracker",
      "style": "native",
      "custom_design": {
        "custom_theme_name": "暮光珊瑚",
        "appearance": "dark",
        "canvas_bg": "#1C1216",
        "card_bg": "#2B1D23",
        "ink_primary": "#F7ECE6",
        "ink_secondary": "#CBB6AE",
        "accent": "#E8745C",
        "accent_fg": "#FFFFFF",
        "accent_secondary": "#F3A48C",
        "border_color": "#402C33",
        "card_radius": 18,
        "border_width": 1,
        "shadow_style": "soft",
        "surface_pattern": "none"
      }
    }
    """#

    private func evidenceDirectory() -> URL {
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<8 {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("Package.swift").path) {
                let repoRoot = dir.deletingLastPathComponent()
                return repoRoot.appendingPathComponent("evidence-v100/p1-apple/theme-chain/shots",
                                                       isDirectory: true)
            }
            dir = dir.deletingLastPathComponent()
        }
        return URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("evidence-v100/p1-apple/theme-chain/shots", isDirectory: true)
    }

    /// Real AppKit-hosted capture for ScrollView/NavigationStack-heavy ThemeStudioView.
    private func writeHostingPNG(_ view: some View, name: String, width: CGFloat,
                                 height: CGFloat, directory: URL) {
        let root = view
            .frame(width: width, height: height, alignment: .topLeading)
            .environment(\.colorScheme, .light)
        let hosting = NSHostingView(rootView: root)
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)

        let window = NSWindow(
            contentRect: hosting.frame,
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.contentView = hosting
        window.orderFrontRegardless()
        hosting.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.15))
        hosting.layoutSubtreeIfNeeded()

        guard let representation = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds) else {
            window.orderOut(nil)
            XCTFail("bitmapImageRepForCachingDisplay returned nil for \(name)")
            return
        }
        hosting.cacheDisplay(in: hosting.bounds, to: representation)
        window.orderOut(nil)

        // Flatten the (partly transparent) capture onto the same light neutral canvas the
        // sheet uses, so viewers never composite unpainted regions over black.
        let canvas = NSColor(red: 0.949, green: 0.949, blue: 0.969, alpha: 1.0)
        let flat = NSImage(size: hosting.bounds.size)
        flat.lockFocus()
        canvas.setFill()
        NSBezierPath(rect: NSRect(origin: .zero, size: hosting.bounds.size)).fill()
        if let cg = representation.cgImage {
            NSImage(cgImage: cg, size: hosting.bounds.size)
                .draw(in: NSRect(origin: .zero, size: hosting.bounds.size))
        }
        flat.unlockFocus()

        guard let tiff = flat.tiffRepresentation,
              let bitmap = NSBitmapImageRep(data: tiff),
              let png = bitmap.representation(using: .png, properties: [:]) else {
            XCTFail("PNG encoding failed for \(name)")
            return
        }
        let url = directory.appendingPathComponent(name)
        do {
            try png.write(to: url, options: .atomic)
            print("SHOT_WRITTEN \(url.path) (\(png.count) bytes)")
        } catch {
            XCTFail("failed writing \(name): \(error)")
        }
    }
}
