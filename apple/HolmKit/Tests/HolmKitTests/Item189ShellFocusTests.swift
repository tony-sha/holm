import Foundation
import SwiftUI
import Testing
@testable import HolmKit

#if os(macOS)
import AppKit
#endif

@Suite("Item189 — MCP swatches, auto-hex, presets & shell focus policy", .serialized)
struct Item189ShellFocusTests {
    @Test("Explicit #RGB/#RRGGBB swatches normalize to uppercase #RRGGBB, deduplicate, and cap at 6")
    func testExplicitSwatchesNormalization() {
        let opt = McpPanelChoiceCardOption(
            id: "opt_a",
            title: "Nordic Pine",
            swatches: ["#0f0", "#00ff00", " #1f4e46 ", "bad", "#111", "#222", "#333", "#444", "#555"]
        )
        let resolved = HolmChoiceCardsView.resolvedSwatches(for: opt)
        #expect(resolved == [
            "#00FF00",
            "#1F4E46",
            "#111111",
            "#222222",
            "#333333",
            "#444444",
        ])
    }

    @Test("Auto-hex extraction scans summary, pros, cons, and metrics.value when swatches is omitted")
    func testAutoHexExtractionFromText() {
        let opt = McpPanelChoiceCardOption(
            id: "opt_b",
            title: "Text Palette",
            summary: "Canvas #f7f5f0 paired with pine #1F4E46 and ignored #1234567.",
            pros: ["Accent #2d6a5e matches border #1f4e46"],
            cons: ["Avoid harsh #DC2626 unless critical"],
            metrics: [McpPanelChoiceCardMetric(label: "Mist", value: "#d9e4df", tone: "positive")]
        )
        let resolved = HolmChoiceCardsView.resolvedSwatches(for: opt)
        #expect(resolved == ["#F7F5F0", "#1F4E46", "#2D6A5E", "#DC2626", "#D9E4DF"])
    }

    @Test("McpPanelPayload decodes and encodes optional preset and choice_cards swatches")
    func testPayloadPresetAndSwatchesCodable() throws {
        let rawJson = """
        {
          "schema_version": 1,
          "kind": "decision",
          "preset": "compare_options",
          "title": "Pick Palette",
          "summary": "Compare two themes",
          "allow_comment": true,
          "sections": [
            {
              "id": "pal",
              "title": "Palette",
              "kind": "choice_cards",
              "choice_cards": {
                "selection_mode": "single",
                "options": [
                  { "id": "a", "title": "A", "swatches": ["#F7F5F0", "#1F4E46"] },
                  { "id": "b", "title": "B", "summary": "Uses #334155" }
                ]
              }
            }
          ],
          "fields": [],
          "actions": [
            { "id": "confirm", "label": "Confirm Selection", "style": "primary" }
          ],
          "degraded_components": []
        }
        """
        let decoded = try JSONDecoder().decode(McpPanelPayload.self, from: Data(rawJson.utf8))
        #expect(decoded.preset == "compare_options")
        let opts = try #require(decoded.sections.first?.choiceCards?.options)
        #expect(opts[0].swatches == ["#F7F5F0", "#1F4E46"])
        #expect(HolmChoiceCardsView.resolvedSwatches(for: opts[1]) == ["#334155"])

        let reencoded = try JSONEncoder().encode(decoded)
        let roundtrip = try JSONDecoder().decode(McpPanelPayload.self, from: reencoded)
        #expect(roundtrip.preset == "compare_options")
        #expect(roundtrip.sections.first?.choiceCards?.options[0].swatches == ["#F7F5F0", "#1F4E46"])

        let viaHelper = McpPanelPayload.decode(
            from: rawJson,
            fallbackTitle: "Fallback",
            fallbackSummary: "",
            fallbackPanelKind: "decision"
        )
        #expect(viaHelper.preset == "compare_options")
    }

    @Test("CanvasTalkBarVisibilityPolicy respects isBuiltInAIEnabled while preserving defaults")
    func testTalkBarVisibilityWithBuiltInAiFlag() {
        #expect(CanvasTalkBarVisibilityPolicy.shouldShowIslandCanvasBar(isShaperPreviewVisible: false, isShaperPresented: false) == true)
        #expect(CanvasTalkBarVisibilityPolicy.shouldShowIslandCanvasBar(isShaperPreviewVisible: false, isShaperPresented: false, isBuiltInAIEnabled: false) == false)
        #expect(CanvasTalkBarVisibilityPolicy.shouldShowTodaySpaceBar(isShaperPresented: false) == true)
        #expect(CanvasTalkBarVisibilityPolicy.shouldShowTodaySpaceBar(isShaperPresented: false, isBuiltInAIEnabled: false) == false)
    }

    @MainActor
    @Test("ModelHubStore.hasAnyConfiguredModelProfile checks modelId plus API key or local provider")
    func testHasAnyConfiguredModelProfile() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item189-hub-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let suiteName = "holm.item189.hub.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suiteName))
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let store = ModelHubStore(
            secretStore: FileSecretStore(baseDirectory: dir),
            profilesDirectoryURL: dir,
            userDefaults: defaults
        )
        #expect(store.hasAnyConfiguredModelProfile == false)

        // Cloud profile without API key does NOT count.
        let openai = try #require(store.preset(for: "openai"))
        var cloudDraft = ModelProfileDraft(preset: openai, name: "OpenAI")
        cloudDraft.modelId = "gpt-4.1-mini"
        _ = try store.upsertProfile(cloudDraft, apiKeyInput: "")
        #expect(store.hasAnyConfiguredModelProfile == false)

        // Adding a key makes it configured.
        _ = try store.upsertProfile(cloudDraft, apiKeyInput: "sk-test-123456")
        #expect(store.hasAnyConfiguredModelProfile == true)

        // Local profile with non-empty modelId counts without API key.
        if let activeId = store.activeProfileId {
            try store.deleteProfile(id: activeId)
        }
        #expect(store.hasAnyConfiguredModelProfile == false)

        let ollama = try #require(store.preset(for: "ollama"))
        var localDraft = ModelProfileDraft(preset: ollama, name: "Ollama")
        localDraft.modelId = "qwen2.5-coder:7b"
        _ = try store.upsertProfile(localDraft, apiKeyInput: nil)
        #expect(store.hasAnyConfiguredModelProfile == true)
    }

    @MainActor
    @Test("presentLocalDemo submits and returns JSON in-process without calling SQLite")
    func testLocalDemoNeverWritesToDatabase() async throws {
        let mock = PreviewMockEngineClient()
        let coordinator = McpDecisionPanelCoordinator(engineService: HolmEngineService(client: mock))
        var callbackResult: (String, String, String?)?
        coordinator.localDemoHandler = { id, status, json in
            callbackResult = (id, status, json)
        }

        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let payload = McpPanelPayload(
            panelKind: "decision",
            title: "Demo",
            summary: "Pick one",
            sections: [
                McpPanelSection(
                    id: "palette",
                    title: "Palette",
                    kind: "choice_cards",
                    choiceCards: McpPanelChoiceCardsSpec(
                        selectionMode: "single",
                        options: [
                            McpPanelChoiceCardOption(id: "pine", title: "Pine", defaultSelected: true, swatches: ["#1F4E46"]),
                            McpPanelChoiceCardOption(id: "slate", title: "Slate", swatches: ["#334155"]),
                        ]
                    )
                )
            ],
            actions: [McpPanelAction(id: "confirm", label: "Confirm Selection", style: .primary)],
            preset: "compare_options"
        )
        let jsonStr = String(data: try JSONEncoder().encode(payload), encoding: .utf8)!
        let record = McpPanelRequestRecord(
            requestId: "local_demo_test",
            clientName: "holm-demo",
            panelKind: "decision",
            title: "Demo",
            summary: "Pick one",
            islandId: nil,
            payloadJson: jsonStr,
            status: "pending",
            createdAtMs: nowMs,
            expiresAtMs: nowMs + 60_000
        )

        coordinator.presentLocalDemo(record)
        #expect(coordinator.activeRequest?.requestId == "local_demo_test")
        let submitted = await coordinator.submitAction(payload.actions[0], isEnglish: true)
        #expect(submitted == true)
        #expect(coordinator.activeRequest == nil)
        let res = try #require(callbackResult)
        #expect(res.0 == "local_demo_test")
        #expect(res.1 == "submitted")
        #expect(res.2?.contains("pine") == true)
    }

    #if os(macOS)
    @MainActor
    @Test("Capture 2x QA PNGs for choice_cards swatches & preset eyebrow (light and dark)")
    func testCaptureChoiceCardsSwatchesQAPNGs() throws {
        let env = ProcessInfo.processInfo.environment
        let outDir: URL
        if let explicit = env["HOLM_ITEM189_QA_OUT_DIR"], !explicit.isEmpty {
            outDir = URL(fileURLWithPath: explicit, isDirectory: true)
        } else if env["XCTestConfigurationFilePath"] != nil {
            outDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("holm-item189-qa", isDirectory: true)
        } else {
            return
        }
        try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)

        let payload = McpPanelPayload(
            schemaVersion: 1,
            panelKind: "decision",
            title: "Choose a Shell Accent Palette",
            summary: "Explicit swatches (#F7F5F0, #1F4E46) and auto-extracted hex colors from card copy render side-by-side.",
            sections: [
                McpPanelSection(
                    id: "palette_choice",
                    title: "Visual Theme Options",
                    kind: "choice_cards",
                    choiceCards: McpPanelChoiceCardsSpec(
                        selectionMode: "single",
                        options: [
                            McpPanelChoiceCardOption(
                                id: "nordic_pine",
                                title: "Nordic Pine",
                                badge: "Balanced",
                                recommended: true,
                                risk: "low",
                                reversible: true,
                                summary: "Warm porcelain canvas anchored by deep pine green.",
                                pros: ["High AA contrast in light & dark mode"],
                                cons: ["Softer than high-chroma themes"],
                                metrics: [
                                    McpPanelChoiceCardMetric(label: "Contrast", value: "8.9:1", tone: "positive"),
                                    McpPanelChoiceCardMetric(label: "Delta E", value: "0.8", tone: "positive"),
                                ],
                                defaultSelected: true,
                                swatches: ["#F7F5F0", "#1F4E46", "#2D6A5E", "#D9E4DF"]
                            ),
                            McpPanelChoiceCardOption(
                                id: "slate_mono",
                                title: "Slate Mono",
                                badge: "Auto-Hex",
                                risk: "low",
                                reversible: true,
                                summary: "Cool graphite #334155 with canvas #F4F6F8 extracted automatically from summary.",
                                pros: ["Zero distraction around diffs #64748B"],
                                cons: ["Cooler mood for product demos"],
                                metrics: [
                                    McpPanelChoiceCardMetric(label: "Contrast", value: "10.2:1", tone: "positive"),
                                    McpPanelChoiceCardMetric(label: "Chroma", value: "0.02", tone: "neutral"),
                                ]
                            ),
                            McpPanelChoiceCardOption(
                                id: "amber_atelier",
                                title: "Amber Atelier",
                                badge: "Expressive",
                                risk: "medium",
                                reversible: true,
                                summary: "Sunlit terracotta accent for creative critiques.",
                                pros: ["Clear primary call-to-action focus"],
                                cons: ["Verify contrast near warning pills"],
                                metrics: [
                                    McpPanelChoiceCardMetric(label: "Contrast", value: "6.1:1", tone: "warning"),
                                ],
                                swatches: ["#FBF8F3", "#9A4A2E", "#D97706"]
                            ),
                        ],
                        allowCustom: true,
                        customLabel: "Other / My own idea",
                        customPlaceholder: "Describe a custom palette or hex tokens..."
                    )
                ),
            ],
            actions: [
                McpPanelAction(id: "confirm", label: "Confirm Selection", style: .primary),
                McpPanelAction(id: "revise", label: "Revise Options", style: .secondary),
            ],
            allowComment: true,
            preset: "compare_options"
        )
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let record = McpPanelRequestRecord(
            requestId: "qa_swatches",
            clientName: "claude-code",
            panelKind: "decision",
            title: payload.title,
            summary: payload.summary,
            islandId: nil,
            payloadJson: String(data: try JSONEncoder().encode(payload), encoding: .utf8)!,
            status: "pending",
            createdAtMs: nowMs,
            expiresAtMs: nowMs + 180_000
        )

        for (fileName, appearanceName, scheme) in [
            ("03-choice-cards-swatches-light.png", NSAppearance.Name.aqua, ColorScheme.light),
            ("04-choice-cards-swatches-dark.png", NSAppearance.Name.darkAqua, ColorScheme.dark),
        ] {
            let coordinator = McpDecisionPanelCoordinator(
                engineService: HolmEngineService(client: PreviewMockEngineClient())
            )
            coordinator.loadSnapshotForDisplay([record], nowMs: nowMs)
            let view = McpDecisionPanelView(coordinator: coordinator, isEnglish: true)
                .frame(width: 880, height: 760)
                .environment(\.colorScheme, scheme)

            let png = try renderHosted2xPng(view, width: 880, height: 760, appearance: appearanceName)
            try png.write(to: outDir.appendingPathComponent(fileName))
        }
    }

    @MainActor
    private func renderHosted2xPng<V: View>(
        _ view: V,
        width: CGFloat,
        height: CGFloat,
        appearance: NSAppearance.Name
    ) throws -> Data {
        let hosting = NSHostingView(rootView: view)
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)
        hosting.appearance = NSAppearance(named: appearance)

        let window = NSWindow(
            contentRect: NSRect(x: -20_000, y: 0, width: width, height: height),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.appearance = NSAppearance(named: appearance)
        window.backgroundColor = .windowBackgroundColor
        window.contentView = hosting
        window.ignoresMouseEvents = true
        window.orderFrontRegardless()
        defer { window.orderOut(nil) }

        for _ in 0..<8 {
            RunLoop.current.run(until: Date().addingTimeInterval(0.05))
            hosting.layoutSubtreeIfNeeded()
        }

        let pxW = Int((width * 2.0).rounded())
        let pxH = Int((height * 2.0).rounded())
        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: pxW,
            pixelsHigh: pxH,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ) else {
            throw NSError(domain: "Item189ShellFocusTests", code: 1)
        }
        rep.size = NSSize(width: width, height: height)
        hosting.cacheDisplay(in: NSRect(x: 0, y: 0, width: width, height: height), to: rep)
        guard let png = rep.representation(using: .png, properties: [:]) else {
            throw NSError(domain: "Item189ShellFocusTests", code: 2)
        }
        return png
    }
    #endif
}
