import Foundation
import Testing
@testable import HolmKit
#if os(macOS)
import AppKit
import SwiftUI
#endif

@Suite("Item 152 Coding-Agent Starter Seeds (v1.1.1)")
struct Item152AgentStarterSeedsTests {
    private static let fixedNowMs: Int64 = 1_798_344_000_000 // 2026-12-27T04:00:00Z
    private static let tzOffsetSecs: Int32 = 8 * 3600

    @Test("Fresh launch seeds strictly the 4 coding-agent workspaces in canonical order while preserving 3 classic seeds")
    func testFreshInstallSeedsFourCodingAgentWorkspaces() async throws {
        #expect(HolmSeedLoader.starterSeedNames == [
            "agent_approvals",
            "eval_cockpit",
            "agent_task_inbox",
            "local_knowledge_cards",
        ])
        #expect(HolmSeedLoader.classicSeedNames.count == 3)
        #expect(HolmSeedLoader.lifeStarterSeedNames.count == 6)
        #expect(HolmSeedLoader.builtInSeedNames.count == 13)
        #expect(try HolmSeedLoader.loadAllSeedJsons().count == 3)
        #expect(try HolmSeedLoader.loadStarterSeedJsons().count == 4)

        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )

        let installed = try await client.seedMissingStarterIslandsOnce()
        #expect(installed == HolmSeedLoader.starterSeedNames)
        #expect(try await client.listIslands().map(\.islandId) == HolmSeedLoader.starterSeedNames)
        #expect(try await client.seedMissingStarterIslandsOnce().isEmpty)

        // All 4 workspaces render valid home arenas with zero error placeholders on empty DB.
        for islandId in HolmSeedLoader.starterSeedNames {
            let arena = try await client.loadIslandSnapshot(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: [:],
                nowMs: Self.fixedNowMs,
                tzOffsetSecs: Self.tzOffsetSecs
            )
            #expect(arena.rootNode != nil)
            #expect(!arena.nodes.isEmpty)
        }
    }

    @Test("Bidirectional EN <-> ZH SeedLocalizationOverlay covers all 4 coding-agent workspaces")
    func testCodingAgentBilingualOverlay() async throws {
        #expect(SeedLocalizationOverlay.agentStarterIslandIds == [
            "agent_approvals",
            "eval_cockpit",
            "agent_task_inbox",
            "local_knowledge_cards",
        ])
        #expect(SeedLocalizationOverlay.builtInSeedIslandIds.count == 13)
        #expect(SeedLocalizationOverlay.starterSeedOrder == HolmSeedLoader.starterSeedNames)

        let expected: [(id: String, enName: String, zhName: String, enumKey: String, enEnum: String, zhEnum: String)] = [
            ("agent_approvals", "Agent Approvals", "Agent 审批中心", "canary", "Canary 10%", "灰度 10%"),
            ("eval_cockpit", "Eval Cockpit", "评测实验舱", "fast", "Sub-80ms", "<80ms 极速"),
            ("agent_task_inbox", "Agent Task Inbox", "Agent 任务收件箱", "in_progress", "In Progress", "进行中"),
            ("local_knowledge_cards", "Local Knowledge Cards", "本地知识卡片", "security", "Guardrail", "安全门禁"),
        ]

        for item in expected {
            #expect(SeedLocalizationOverlay.isBuiltInSeed(item.id))
            #expect(SeedLocalizationOverlay.isAgentStarterSeed(item.id))

            let summary = IslandSummary(
                islandId: item.id,
                name: item.enName,
                icon: "sparkles",
                accent: "blue",
                headRevId: "rev_1",
                schemaRev: 1,
                recordCount: 0,
                updatedAtMs: Self.fixedNowMs
            )
            let zhSummary = SeedLocalizationOverlay.localizedSummary(summary, language: .zhHans)
            #expect(zhSummary.name == item.zhName)
            let enRoundTrip = SeedLocalizationOverlay.localizedSummary(zhSummary, language: .en)
            #expect(enRoundTrip.name == item.enName)

            #expect(
                SeedLocalizationOverlay.localizedEnumDisplayValue(item.enumKey, islandId: item.id, language: .en)
                    == item.enEnum
            )
            #expect(
                SeedLocalizationOverlay.localizedEnumDisplayValue(item.enumKey, islandId: item.id, language: .zhHans)
                    == item.zhEnum
            )
        }

        // Verify reverse search maps localized Chinese/English labels back to canonical enum keys.
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "local_knowledge_cards", rawQuery: "安全门禁", language: .zhHans) == "security")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "local_knowledge_cards", rawQuery: "Guardrail", language: .en) == "security")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "agent_task_inbox", rawQuery: "进行中", language: .zhHans) == "in_progress")

        // V1/V2/V3 regression checks on fresh arenas.
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.seedMissingStarterIslandsOnce()

        // V1: eval_cockpit must not contain image-only compare_slider placeholder card.
        let evalArena = try await client.loadIslandSnapshot(
            islandId: "eval_cockpit",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(evalArena.nodes.allSatisfy {
            if case .compareSlider = $0.kind { return false }
            return true
        })

        // V2: agent_task_inbox starter prompt chips stay short and localize cleanly in ZH.
        let inboxRaw = try await client.loadIslandSnapshot(
            islandId: "agent_task_inbox",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let inboxZh = SeedLocalizationOverlay.localizedArena(inboxRaw, islandId: "agent_task_inbox", language: .zhHans)
        let draftNode = try #require(inboxZh.nodes.first { $0.irNodeId == "ati_natural_draft" })
        guard case let .form(draftProps) = draftNode.kind else {
            Issue.record("Expected form node for ati_natural_draft")
            return
        }
        #expect(draftProps.samplePrompts == ["P0 核验 Cask", "P1 MCP 上限"])

        // V3: local_knowledge_cards keeps 3 top-level children so editorial_magazine places
        // Architecture & Protocol Timeline in the wide main column alongside the header stack.
        let knowledgeArena = try await client.loadIslandSnapshot(
            islandId: "local_knowledge_cards",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let knowledgeRoot = try #require(knowledgeArena.rootNode)
        #expect(knowledgeRoot.childrenIndices.count == 3)
    }

    @Test("agent_task_inbox supports NaturalDraftCard queue creation and dynamic Kanban moves across all lanes")
    func testAgentTaskInboxKanbanDynamicMove() async throws {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.seedMissingStarterIslandsOnce()

        let create = try await client.executeAction(
            islandId: "agent_task_inbox",
            actionId: "quick_add_task",
            args: [:],
            formDraft: [
                "title": .text("Verify homebrew cask binary"),
                "lane": .text("queued"),
                "priority": .text("p0"),
            ],
            viewId: "home",
            params: [:],
            viewState: [:],
            snapshotSeq: 1,
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(create.succeeded == true)
        let recordId = try #require(create.insertedRecords.first?.recordId)

        // Move queued -> in_progress (proving move_lane is dynamic, not hardcoded to verified).
        let moveToInProgress = try await client.executeAction(
            islandId: "agent_task_inbox",
            actionId: "move_lane",
            args: [
                "record_id": .text(recordId),
                "target_group": .text("in_progress"),
            ],
            formDraft: [:],
            viewId: "home",
            params: [:],
            viewState: [:],
            snapshotSeq: 2,
            nowMs: Self.fixedNowMs + 1_000,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(moveToInProgress.succeeded == true)
        let midArena = try await client.loadIslandSnapshot(
            islandId: "agent_task_inbox",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs + 1_100,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let midKanban = midArena.nodes.first { $0.irNodeId == "ati_kanban" }
        guard case let .kanbanBoard(midProps)? = midKanban?.kind else {
            Issue.record("Missing ati_kanban node")
            return
        }
        #expect(midProps.items.first(where: { $0.recordId == recordId })?.columnKey == "in_progress")

        // Move in_progress -> verified.
        let moveToVerified = try await client.executeAction(
            islandId: "agent_task_inbox",
            actionId: "move_lane",
            args: [
                "record_id": .text(recordId),
                "target_group": .text("verified"),
            ],
            formDraft: [:],
            viewId: "home",
            params: [:],
            viewState: [:],
            snapshotSeq: 3,
            nowMs: Self.fixedNowMs + 2_000,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(moveToVerified.succeeded == true)
        let doneArena = try await client.loadIslandSnapshot(
            islandId: "agent_task_inbox",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs + 2_100,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let doneKanban = doneArena.nodes.first { $0.irNodeId == "ati_kanban" }
        guard case let .kanbanBoard(doneProps)? = doneKanban?.kind else {
            Issue.record("Missing ati_kanban node after verified move")
            return
        }
        #expect(doneProps.items.first(where: { $0.recordId == recordId })?.columnKey == "verified")
    }

    @Test("local_knowledge_cards add_card and SearchBar filter query_records accurately")
    func testLocalKnowledgeCardsSearchAndForm() async throws {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.seedMissingStarterIslandsOnce()

        for (seq, card) in [
            ("ADR-014", "Frozen 38 Primitives", "adr", "Deterministic IR v1.0 contract"),
            ("SEC-009", "Permission Matrix", "security", "Read-only lock on A2UI islands"),
        ].enumerated() {
            let res = try await client.executeAction(
                islandId: "local_knowledge_cards",
                actionId: "add_card",
                args: [:],
                formDraft: [
                    "doc_code": .text(card.0),
                    "title": .text(card.1),
                    "category": .text(card.2),
                    "summary": .text(card.3),
                ],
                viewId: "home",
                params: [:],
                viewState: [:],
                snapshotSeq: UInt64(seq + 1),
                nowMs: Self.fixedNowMs + Int64(seq * 1_000),
                tzOffsetSecs: Self.tzOffsetSecs
            )
            #expect(res.succeeded == true)
        }

        // Unfiltered shows 2 cards.
        let allArena = try await client.loadIslandSnapshot(
            islandId: "local_knowledge_cards",
            viewId: "home",
            params: [:],
            viewState: ["search_text": .text("")],
            nowMs: Self.fixedNowMs + 5_000,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(allArena.nodes.filter { $0.irNodeId == "lkc_row" }.count == 2)

        // Filtering by "SEC-009" narrows to 1 matching card.
        let filteredArena = try await client.loadIslandSnapshot(
            islandId: "local_knowledge_cards",
            viewId: "home",
            params: [:],
            viewState: ["search_text": .text("sec-009")],
            nowMs: Self.fixedNowMs + 6_000,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let rows = filteredArena.nodes.filter { $0.irNodeId == "lkc_row" }
        #expect(rows.count == 1)
        if case let .recordRow(rowProps) = rows[0].kind {
            #expect(rowProps.title.contains("SEC-009"))
        } else {
            Issue.record("Expected recordRow for lkc_row")
        }
    }

    @Test("agent_approvals and eval_cockpit inline forms create valid local records")
    func testApprovalsAndEvalCockpitForms() async throws {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.seedMissingStarterIslandsOnce()

        let approvalRes = try await client.executeAction(
            islandId: "agent_approvals",
            actionId: "log_approval",
            args: [:],
            formDraft: [
                "title": .text("Ship v1.1.1 Homebrew Cask"),
                "client": .text("claude_code"),
                "channel": .text("canary"),
                "verdict": .text("approved"),
                "summary": .text("All gates green"),
            ],
            viewId: "home",
            params: [:],
            viewState: [:],
            snapshotSeq: 1,
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(approvalRes.succeeded == true)

        let evalRes = try await client.executeAction(
            islandId: "eval_cockpit",
            actionId: "log_eval_run",
            args: [:],
            formDraft: [
                "suite": .text("A2UI v1.0 Round-Trip"),
                "p95_ms": .float(64.0),
                "pass_rate": .float(100.0),
                "verdict": .text("fast"),
            ],
            viewId: "home",
            params: [:],
            viewState: [:],
            snapshotSeq: 2,
            nowMs: Self.fixedNowMs + 1_000,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(evalRes.succeeded == true)
    }

    #if os(macOS)
    @MainActor
    @Test("Offscreen 2x visual QA capture of all 4 fresh coding-agent starter workspaces when HOLM_ITEM152_QA_OUT_DIR is set")
    func testCaptureStarterWorkspaceVisuals() async throws {
        guard let rawDir = ProcessInfo.processInfo.environment["HOLM_ITEM152_QA_OUT_DIR"],
              !rawDir.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return
        }

        let outDir = URL(fileURLWithPath: rawDir, isDirectory: true)
        try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)

        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.seedMissingStarterIslandsOnce()
        let service = HolmEngineService(client: client)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        let captures: [(islandId: String, lang: AppLanguage, filename: String)] = [
            ("agent_approvals", .en, "01-agent-approvals-en.png"),
            ("eval_cockpit", .en, "02-eval-cockpit-en.png"),
            ("agent_task_inbox", .en, "03-agent-task-inbox-en.png"),
            ("local_knowledge_cards", .en, "04-local-knowledge-cards-en.png"),
            ("agent_task_inbox", .zhHans, "05-agent-task-inbox-zh.png"),
        ]

        let savedLang = UserDefaults.standard.string(forKey: AppLanguage.userDefaultsKey)
        defer {
            if let savedLang {
                UserDefaults.standard.set(savedLang, forKey: AppLanguage.userDefaultsKey)
            } else {
                UserDefaults.standard.removeObject(forKey: AppLanguage.userDefaultsKey)
            }
        }

        for item in captures {
            UserDefaults.standard.set(item.lang.rawValue, forKey: AppLanguage.userDefaultsKey)
            let rawArena = try await client.loadIslandSnapshot(
                islandId: item.islandId,
                viewId: "home",
                params: [:],
                viewState: [:],
                nowMs: Self.fixedNowMs,
                tzOffsetSecs: Self.tzOffsetSecs
            )
            let arena = SeedLocalizationOverlay.localizedArena(rawArena, islandId: item.islandId, language: item.lang)
            let root = try #require(arena.rootNode)
            guard case let .page(props) = root.kind else {
                Issue.record("Missing page root for \(item.islandId)")
                continue
            }
            let ctx = RenderContext(arena: arena, store: store, viewId: "home")
            let view = HolmPageView(node: root, props: props, context: ctx)
                .environment(\.colorScheme, .light)
                .frame(width: 1200, height: 820, alignment: .top)

            let pngData = await captureOffscreen2x(view, width: 1200, height: 820)
            let data = try #require(pngData, "Failed to render \(item.filename)")
            #expect(data.count > 4_000, "Rendered PNG unexpectedly tiny for \(item.filename)")
            let dest = outDir.appendingPathComponent(item.filename)
            try data.write(to: dest, options: .atomic)
        }
    }

    @MainActor
    private func captureOffscreen2x<V: View>(_ view: V, width: CGFloat, height: CGFloat) async -> Data? {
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
        window.backgroundColor = NSColor(red: 0.96, green: 0.96, blue: 0.97, alpha: 1)
        window.contentView = hosting
        window.ignoresMouseEvents = true
        window.orderFrontRegardless()

        hosting.layoutSubtreeIfNeeded()
        await pumpRunLoop(0.30)
        hosting.layoutSubtreeIfNeeded()
        await pumpRunLoop(0.15)
        hosting.layoutSubtreeIfNeeded()

        defer { window.orderOut(nil) }

        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(width * 2),
            pixelsHigh: Int(height * 2),
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ) else {
            return nil
        }
        rep.size = NSSize(width: width, height: height)
        hosting.cacheDisplay(in: hosting.bounds, to: rep)
        return rep.representation(using: .png, properties: [:])
    }

    @MainActor
    private func pumpRunLoop(_ seconds: TimeInterval) async {
        let steps = max(1, Int((seconds / 0.02).rounded()))
        for _ in 0..<steps {
            stepMainRunLoopOnce()
            await Task.yield()
        }
    }

    @MainActor
    private func stepMainRunLoopOnce() {
        RunLoop.main.run(until: Date().addingTimeInterval(0.02))
    }
    #endif
}
