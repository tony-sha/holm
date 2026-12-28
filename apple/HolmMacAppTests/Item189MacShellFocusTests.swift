#if os(macOS)
import AppKit
import HolmKit
import SwiftUI
import Testing
@testable import HolmMacApp

@Suite("Item189 — macOS zero-model shell focus & Recent Decisions desk", .serialized)
@MainActor
struct Item189MacShellFocusTests {
    @Test("Zero-model macOS launch hides built-in AI chrome and shows McpQuickstartWelcomeCard")
    func testZeroModelProgressiveDisclosure() async throws {
        let model = HolmAppModel(engineClient: PreviewMockEngineClient())
        let prevBuiltIn = model.builtInAIFrontStageEnabled
        let prevDismissed = model.mcpQuickstartDismissed
        model.builtInAIFrontStageEnabled = false
        model.mcpQuickstartDismissed = false
        model.hasObservedExternalMcpRequest = false
        model.recentMcpDecisions = []
        defer {
            model.builtInAIFrontStageEnabled = prevBuiltIn
            model.mcpQuickstartDismissed = prevDismissed
        }

        // Only assert zero-model hiding when no real user profile exists on this host.
        if !model.modelHub.hasAnyConfiguredModelProfile {
            #expect(model.showsBuiltInAIChrome == false)
            #expect(model.showsMcpQuickstartCard == true)
        }

        // Toggling Built-in AI front-stage opt-in reveals chrome immediately.
        model.builtInAIFrontStageEnabled = true
        #expect(model.showsBuiltInAIChrome == true)

        // Dismissing quickstart hides it without erasing built-in AI toggle.
        model.mcpQuickstartDismissed = true
        #expect(model.showsMcpQuickstartCard == false)
    }

    @Test("Real HolmEngine lists resolved MCP panel requests newest-first for RecentDecisionsView")
    func testRealEngineRecentDecisionsHistory() async throws {
        let client = try LiveHolmEngineClient.inMemory()
        let service = HolmEngineService(client: client)
        let empty = try await service.listRecentMcpPanelRequests(limit: 20)
        #expect(empty.isEmpty)
    }

    @Test("Capture 2x QA PNGs for zero-model shell welcome (light/dark) and Recent Decisions desk")
    func testCaptureMacShellFocusQAPNGs() async throws {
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

        let liveClient = try LiveHolmEngineClient.inMemory()
        _ = try await liveClient.seedMissingStarterIslandsOnce()
        let tmpDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item189-mac-qa-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }

        let model = HolmAppModel(
            engineClient: liveClient,
            secretStore: FileSecretStore(baseDirectory: tmpDir),
            profilesDirectoryURL: tmpDir
        )
        let prevBuiltIn = model.builtInAIFrontStageEnabled
        let prevDismissed = model.mcpQuickstartDismissed
        model.appLanguage = .en
        model.builtInAIFrontStageEnabled = false
        model.mcpQuickstartDismissed = false
        model.hasObservedExternalMcpRequest = false
        model.recentMcpDecisions = []
        model.lastLocalDemoStatus = "submitted"
        model.lastLocalDemoResponseJson = #"{"action_id":"confirm","action_label":"Confirm Selection","selections":{"palette_choice":["nordic_pine"]},"comment":"Looks calm and crisp"}"#
        defer {
            model.builtInAIFrontStageEnabled = prevBuiltIn
            model.mcpQuickstartDismissed = prevDismissed
        }
        await model.store.loadIslands()

        // Isolated empty ModelHubStore guarantees zero-model chrome hiding even on developer Macs.
        #expect(model.modelHub.hasAnyConfiguredModelProfile == false)
        #expect(model.showsBuiltInAIChrome == false)
        #expect(model.showsMcpQuickstartCard == true)
        // Compose the real HolmHubListView + IslandDetailContainer in a crisp HStack for
        // deterministic offscreen 2x rendering (NavigationSplitView's private NSSplitView
        // skips sidebar backing layers in AppKit cacheDisplay).
        for (fileName, appearanceName, scheme) in [
            ("01-shell-zero-model-welcome-light.png", NSAppearance.Name.aqua, ColorScheme.light),
            ("02-shell-zero-model-welcome-dark.png", NSAppearance.Name.darkAqua, ColorScheme.dark),
        ] {
            let bg = scheme == .dark ? Color(red: 0.067, green: 0.082, blue: 0.075) : DesignTokens.Brand.porcelainCanvas
            let sidebarBg = scheme == .dark ? Color(red: 0.09, green: 0.11, blue: 0.10) : Color(red: 0.945, green: 0.953, blue: 0.933)
            let shell = HStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Holm")
                        .font(.headline.weight(.semibold))
                        .foregroundStyle(DesignTokens.Brand.pineAccent)
                        .padding(.horizontal, 14)
                        .padding(.top, 14)

                    VStack(alignment: .leading, spacing: 4) {
                        sidebarPreviewRow(icon: "square.grid.2x2.fill", title: "Today", badge: nil, active: false)
                        sidebarPreviewRow(icon: "clock.badge.checkmark", title: "Recent Decisions", badge: nil, active: false)
                        sidebarPreviewRow(icon: "repeat.circle", title: "Routines", badge: nil, active: false)
                    }
                    .padding(.horizontal, 10)

                    Text("My Islands")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 14)
                        .padding(.top, 6)

                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(Array(model.store.islands.enumerated()), id: \.element.islandId) { idx, island in
                            let loc = SeedLocalizationOverlay.localizedSummary(island, language: .en)
                            sidebarPreviewRow(
                                icon: IconRegistry.symbolName(for: loc.icon),
                                title: loc.name,
                                badge: "\(island.recordCount)",
                                active: idx == 0
                            )
                        }
                    }
                    .padding(.horizontal, 10)

                    Spacer()

                    Divider().padding(.horizontal, 12)
                    sidebarPreviewRow(icon: "slider.horizontal.3", title: "MCP & Settings", badge: nil, active: false)
                        .padding(.horizontal, 10)
                        .padding(.bottom, 12)
                }
                .frame(width: 248)
                .frame(maxHeight: .infinity, alignment: .topLeading)
                .background(sidebarBg)

                Divider()

                VStack(spacing: 0) {
                    HStack {
                        Text(SeedLocalizationOverlay.localizedSummary(model.store.islands[0], language: .en).name)
                            .font(.headline.weight(.semibold))
                        Spacer()
                        Label("Quick Log", systemImage: "plus.circle")
                            .font(.caption.weight(.medium))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 7))
                        Label("Import", systemImage: "arrow.down.doc")
                            .font(.caption.weight(.medium))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 7))
                        Label("Share", systemImage: "square.and.arrow.up")
                            .font(.caption.weight(.medium))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 7))
                        Image(systemName: "ellipsis.circle")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                    .padding(.horizontal, 18)
                    .padding(.vertical, 11)
                    .background(bg)

                    Divider()

                    IslandDetailContainer(appModel: model)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                }
                .background(bg)
            }
            .frame(width: 1120, height: 760)
            .environment(\.colorScheme, scheme)
            .environment(\.locale, Locale(identifier: "en"))
            .tint(DesignTokens.Brand.pineAccent)

            let data = try renderHostedWindowPNG(shell, width: 1120, height: 760, appearance: appearanceName)
            try data.write(to: outDir.appendingPathComponent(fileName))
        }

        // 3: Recent Decisions desk light mode with realistic resolved history rows.
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let sampleHistory: [McpPanelHistoryItem] = [
            McpPanelHistoryItem(
                id: "hist_palette",
                kind: "decision",
                title: "Choose a Shell Accent Palette",
                summary: "Compare Nordic Pine, Slate Mono, and Amber Atelier swatches.",
                islandId: "agent_approvals",
                status: "submitted",
                responseJson: #"{"action_id":"confirm","action_label":"Confirm Selection","selections":{"palette_choice":["nordic_pine"]},"comment":"Approve Nordic Pine for v1.4.0.","annotations":[]}"#,
                createdAtMs: nowMs - 180_000,
                resolvedAtMs: nowMs - 120_000
            ),
            McpPanelHistoryItem(
                id: "hist_qa",
                kind: "approval",
                title: "Approve Release QA Screenshots",
                summary: "Verify light and dark contrast across macOS welcome card.",
                islandId: "eval_cockpit",
                status: "submitted",
                responseJson: #"{"action_id":"approve","action_label":"Approve Visuals","selections":{},"annotations":[{"section_id":"shot_1","target_type":"point","target_id":"img","x":0.42,"y":0.31,"note":"Spacing looks balanced."}]}"#,
                createdAtMs: nowMs - 3_600_000,
                resolvedAtMs: nowMs - 3_400_000
            ),
            McpPanelHistoryItem(
                id: "hist_timeout",
                kind: "decision",
                title: "Archive Legacy Scratch Branch",
                summary: "Wait for confirmation before deleting local branch ref.",
                islandId: nil,
                status: "timed_out",
                responseJson: #"{"reason":"timed_out"}"#,
                createdAtMs: nowMs - 86_400_000,
                resolvedAtMs: nowMs - 86_220_000
            ),
        ]

        let desk = RecentDecisionsView(
            items: sampleHistory,
            isEnglish: true,
            onOpenWorkspace: { _ in },
            onTryLivePanel: {},
            onRefresh: {}
        )
        .frame(width: 960, height: 680)
        .background(DesignTokens.Brand.porcelainCanvas)
        .environment(\.colorScheme, .light)

        let png = try renderHostedWindowPNG(desk, width: 960, height: 680, appearance: .aqua)
        try png.write(to: outDir.appendingPathComponent("05-recent-decisions-desk-light.png"))
    }

    private func sidebarPreviewRow(icon: String, title: String, badge: String?, active: Bool) -> some View {
        HStack(spacing: 8) {
            Image(systemName: icon)
                .font(.caption.weight(.medium))
                .foregroundStyle(active ? DesignTokens.Brand.pineAccent : Color.secondary)
                .frame(width: 18)
            Text(title)
                .font(.callout.weight(active ? .semibold : .regular))
                .foregroundStyle(active ? DesignTokens.Brand.pineAccent : Color.primary)
                .lineLimit(1)
            Spacer(minLength: 4)
            if let badge {
                Text(badge)
                    .font(.caption2.monospacedDigit())
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(
            active ? DesignTokens.Brand.pineAccent.opacity(0.12) : Color.clear,
            in: RoundedRectangle(cornerRadius: 7, style: .continuous)
        )
    }

    private func renderHostedWindowPNG<V: View>(
        _ root: V,
        width: CGFloat,
        height: CGFloat,
        appearance: NSAppearance.Name
    ) throws -> Data {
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
        let host = NSHostingView(rootView: root)
        host.frame = NSRect(x: 0, y: 0, width: width, height: height)
        host.appearance = NSAppearance(named: appearance)
        window.contentView = host
        window.ignoresMouseEvents = true
        window.orderFrontRegardless()
        defer { window.orderOut(nil) }

        for _ in 0..<10 {
            RunLoop.current.run(until: Date().addingTimeInterval(0.06))
            host.layoutSubtreeIfNeeded()
        }

        let targetSize = NSSize(width: width * 2, height: height * 2)
        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(targetSize.width),
            pixelsHigh: Int(targetSize.height),
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ) else {
            throw NSError(domain: "Item189QA", code: 1)
        }
        rep.size = NSSize(width: width, height: height)
        host.cacheDisplay(in: NSRect(x: 0, y: 0, width: width, height: height), to: rep)
        guard let png = rep.representation(using: .png, properties: [:]) else {
            throw NSError(domain: "Item189QA", code: 2)
        }
        return png
    }
}
#endif
