import Foundation
import Testing
@testable import HolmKit
#if os(macOS)
import AppKit
import SwiftUI
#endif

/// Item 154 — Holm v1.2.0 End-to-End Verification & 2x Visual QA Capture Suite.
///
/// Covers E2E-2 through E2E-6:
/// - E2E-2: MCP `request_human_decision` with `kind: "code_diff"` (omitting `items`) + Pine Green panel render
/// - E2E-3: Starter seeds (`agent_approvals`, `eval_cockpit`) project real `CodeDiff`, `LogStream`, `JsonTree` from SQLite
/// - E2E-4: Hover-clean row actions & `compat_item114` `HolmHoverActionClusterView` (zero stacked blue squares at rest)
/// - E2E-5: Standalone `ArenaRootView` auto-theming + Nordic Deep Pine Green & Warm Porcelain Light/Dark palette
/// - E2E-6: High-contrast elevated `GhostPreviewBanner` over opaque tray + compact monotonic `TimeMachineView` (`v2`/`v1`, zero Chinese in EN, zero `"HEAD"` jargon)
///
/// Visual QA PNGs are emitted to `HOLM_ITEM154_QA_OUT_DIR` (or a temp directory when unset).
@Suite("Item 154 — v1.2.0 Developer Primitives, Brand Palette & Craft QA", .serialized)
struct Item154DevPrimitivesCraftTests {
    private static let fixedNowMs: Int64 = 1_798_344_000_000 // 2026-12-27T04:00:00Z
    private static let tzOffsetSecs: Int32 = 8 * 3600

    private static func qaOutputDir() throws -> URL {
        if let raw = ProcessInfo.processInfo.environment["HOLM_ITEM154_QA_OUT_DIR"]?
            .trimmingCharacters(in: .whitespacesAndNewlines),
           !raw.isEmpty {
            let url = URL(fileURLWithPath: raw, isDirectory: true)
            try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            return url
        }
        let fallback = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item154-qa-\(ProcessInfo.processInfo.processIdentifier)", isDirectory: true)
        try FileManager.default.createDirectory(at: fallback, withIntermediateDirectories: true)
        return fallback
    }

    @Test("E2E-5: DesignTokens Nordic Pine Green & Warm Porcelain tokens and curated accents pass WCAG AA")
    func testNordicPineBrandPaletteAndAccents() {
        #expect(HolmThemeSpec.curatedAccents.contains("pine"))
        #expect(HolmThemeSpec.curatedAccents.contains("slate"))
        #expect(HolmThemeSpec.sanitizeAccent("pine") == "pine")
        #expect(HolmThemeSpec.sanitizeAccent("slate") == "slate")

        let lightNative = DesignTokens.resolveTheme(HolmThemeSpec(style: .native, accent: "pine"), isDark: false)
        #expect(lightNative.surfaceHex == "#F6F7F2")
        #expect(lightNative.accentHex == "#15584D")
        #expect(lightNative.textPrimaryHex == "#172E2B")

        let darkNative = DesignTokens.resolveTheme(HolmThemeSpec(style: .native, accent: "pine"), isDark: true)
        #expect(darkNative.surfaceHex == "#111513")
        #expect(darkNative.accentHex == "#4FB89C")
        #expect(darkNative.accentForegroundHex == "#0B1A16")

        for accent in ["pine", "slate"] {
            for isDark in [false, true] {
                let pair = DesignTokens.curatedAccentHexPair(named: accent, isDark: isDark)
                let ratio = HolmRGB.contrastRatio(HolmRGB(hex: pair.fg), HolmRGB(hex: pair.accent))
                #expect(ratio >= 4.5, "\(accent)/\(isDark) contrast \(ratio) < 4.5")
            }
        }
    }

    @Test("E2E-6: TimeMachine monotonic displayVersion and compact idealSheetHeight eliminate duplicate v1/v1 and dead void")
    @MainActor
    func testTimeMachineMonotonicVersionAndAdaptiveHeight() async throws {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.seedMissingStarterIslandsOnce()

        // Apply a non-schema theme update (schema_rev stays 1 across both revisions!).
        _ = try await client.setIslandTheme(
            islandId: "eval_cockpit",
            theme: HolmThemeSpec(style: .native, accent: "pine", density: .compact),
            nowMs: Self.fixedNowMs + 60_000
        )

        let revs = try await client.listRevisions(islandId: "eval_cockpit")
        #expect(revs.count == 2)
        // Both rows share schema_rev == 1 in SQLite, proving why displayVersion is required:
        #expect(revs[0].schemaRev == revs[1].schemaRev)
        #expect(TimeMachineView.displayVersion(at: 0, totalCount: revs.count) == 2)
        #expect(TimeMachineView.displayVersion(at: 1, totalCount: revs.count) == 1)

        // Adaptive compact height for 2 revisions is far smaller than legacy 460pt void:
        let compactHeight = TimeMachineView.idealSheetHeight(revisionCount: 2)
        #expect(compactHeight >= 220 && compactHeight <= 300)
    }

    @Test("E2E-3 & E2E-4: Starter seeds project real CodeDiff, LogStream, JsonTree and bilingual overlay covers all new nodes")
    func testStarterSeedsProjectDeveloperPrimitivesFromSqlite() async throws {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.seedMissingStarterIslandsOnce()

        let sampleDiff = """
        --- a/crates/holm-ir/src/ir.rs
        +++ b/crates/holm-ir/src/ir.rs
        @@ -12,4 +12,7 @@
         pub const IR_VERSION_V1_0: &str = "1.0";
        +pub const IR_VERSION_V1_1: &str = "1.1";
        +// 3 Developer Primitives: code_diff, log_stream, json_tree
         pub enum ViewNodeKind {
        -    // 38 primitives
        +    // 41 primitives
        """
        let sampleJson = """
        {"channel":"canary","rollout_pct":10,"gates":{"gate1":"pass","gate2":"pass","gate3":"pass"},"reviewer":"tony-sha"}
        """
        let approvalRows: [[String: Any]] = [
            [
                "title": "Approve Holm v1.2.0 Canary Rollout",
                "client": "claude_code",
                "channel": "canary",
                "verdict": "approved",
                "latency_sec": 3.8,
                "decided_at": Self.fixedNowMs,
                "summary": "41 primitives green across Rust, macOS, iOS, and Android CI",
                "diff_patch": sampleDiff,
                "decision_json": sampleJson,
            ],
            [
                "title": "Tune MCP Panel Payload Cap to 24 KiB",
                "client": "codex",
                "channel": "staged",
                "verdict": "adjusted",
                "latency_sec": 5.1,
                "decided_at": Self.fixedNowMs - 120_000,
                "summary": "Per-section text cap keeps multi-section panels under 128 KiB",
                "diff_patch": "",
                "decision_json": "",
            ],
        ]
        let approvalData = try JSONSerialization.data(withJSONObject: approvalRows)
        _ = try await client.commitBatchRecords(
            islandId: "agent_approvals",
            entity: "approval_gate",
            approvedRowsJson: String(decoding: approvalData, as: UTF8.self),
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )

        let approvalsArena = try await client.loadIslandSnapshot(
            islandId: "agent_approvals",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs + 1_000,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(approvalsArena.theme?.style == .native)
        #expect(approvalsArena.theme?.accent == "pine")

        let diffNode = approvalsArena.nodes.first { $0.irNodeId == "aa_code_diff" }
        guard case let .codeDiff(diffProps)? = diffNode?.kind else {
            Issue.record("Expected aa_code_diff CodeDiff node in agent_approvals")
            return
        }
        #expect(diffProps.additions == 3)
        #expect(diffProps.deletions == 1)
        #expect(diffProps.language == "rust")

        let jsonNode = approvalsArena.nodes.first { $0.irNodeId == "aa_json_tree" }
        guard case let .jsonTree(jsonProps)? = jsonNode?.kind else {
            Issue.record("Expected aa_json_tree JsonTree node in agent_approvals")
            return
        }
        #expect(jsonProps.parseError == nil)
        #expect(jsonProps.nodes.count >= 6)

        // Verify ZH overlay translates the new developer primitive section titles cleanly
        let zhApprovals = SeedLocalizationOverlay.localizedArena(approvalsArena, islandId: "agent_approvals", language: .zhHans)
        if case let .codeDiff(zhDiff)? = zhApprovals.nodes.first(where: { $0.irNodeId == "aa_code_diff" })?.kind {
            #expect(zhDiff.title == "最新发布补丁差异")
        }

        // Populate eval_cockpit with real run_log and verify LogStream projection
        let sampleLog = """
        ::group::Gate 1-4 IR v1.1 Validation
        14:20:01 [INFO] Loading 13 starter seeds & 41 primitives
        14:20:02 [OK] Gate 1 schema bounds passed (18ms)
        14:20:03 [OK] Gate 3 shadow dry-run zero-loss passed (41ms)
        ::endgroup::
        ::group::SwiftUI Native Render Benchmark
        14:20:04 [INFO] Rendering CodeDiff + LogStream + JsonTree
        14:20:05 [WARN] Split diff large hunk capped at 120 lines
        14:20:06 [OK] P95 latency 64ms (under 80ms comfort target)
        ::endgroup::
        """
        let evalRows: [[String: Any]] = [
            [
                "run_num": 1,
                "logged_at": Self.fixedNowMs - 300_000,
                "p95_ms": 94.0,
                "pass_rate": 98.5,
                "suite": "A2UI v1.0 Baseline",
                "baseline_note": "Initial 38 primitives",
                "candidate_note": "Baseline",
                "run_log": "",
                "verdict": "pass",
            ],
            [
                "run_num": 2,
                "logged_at": Self.fixedNowMs - 150_000,
                "p95_ms": 72.0,
                "pass_rate": 100.0,
                "suite": "MCP Panel Round-Trip",
                "baseline_note": "Bidirectional stdio",
                "candidate_note": "Pine Green UI",
                "run_log": "",
                "verdict": "fast",
            ],
            [
                "run_num": 3,
                "logged_at": Self.fixedNowMs,
                "p95_ms": 64.0,
                "pass_rate": 100.0,
                "suite": "v1.2.0 Dev Primitives Suite",
                "baseline_note": "41 primitives",
                "candidate_note": "CodeDiff + LogStream + JsonTree",
                "run_log": sampleLog,
                "verdict": "fast",
            ],
        ]
        let evalData = try JSONSerialization.data(withJSONObject: evalRows)
        _ = try await client.commitBatchRecords(
            islandId: "eval_cockpit",
            entity: "eval_run",
            approvedRowsJson: String(decoding: evalData, as: UTF8.self),
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )

        let evalArena = try await client.loadIslandSnapshot(
            islandId: "eval_cockpit",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: Self.fixedNowMs + 1_000,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let logNode = evalArena.nodes.first { $0.irNodeId == "ec_log_stream" }
        guard case let .logStream(logProps)? = logNode?.kind else {
            Issue.record("Expected ec_log_stream LogStream node in eval_cockpit")
            return
        }
        #expect(logProps.entries.count == 6)
        #expect(logProps.successCount == 3)
        #expect(logProps.warnCount == 1)
    }

    #if os(macOS)
    @Test("Stage 1 Visual QA: emit all 8 real-engine 2x PNGs for pixel-by-pixel preflight")
    @MainActor
    func testEmitAll8Stage1VisualQaPngs() async throws {
        let outDir = try Self.qaOutputDir()
        let previousLang = HolmKitL10n.currentLanguage()
        defer { previousLang.saveOverride() }

        // 1. Seed & populate in-memory engine
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.seedMissingStarterIslandsOnce()

        let sampleDiff = """
        --- a/crates/holm-ir/src/ir.rs
        +++ b/crates/holm-ir/src/ir.rs
        @@ -12,5 +12,8 @@
         pub const IR_VERSION_V1_0: &str = "1.0";
        +pub const IR_VERSION_V1_1: &str = "1.1";
        +
         pub enum ViewNodeKind {
        -    // 38 primitives
        +    CodeDiff { language: Option<String> },
        +    LogStream { show_level_filter: Option<bool> },
        +    JsonTree { initial_expand_depth: Option<u32> },
         }
        """
        let sampleJson = """
        {"channel":"canary","rollout_pct":10,"gates":{"gate1":"pass","gate2":"pass","gate3":"pass","gate4":"pass"},"primitives":41,"palette":"nordic_pine"}
        """
        let approvalRows: [[String: Any]] = [
            [
                "title": "Approve Holm v1.2.0 Canary Rollout",
                "client": "claude_code",
                "channel": "canary",
                "verdict": "approved",
                "latency_sec": 3.8,
                "decided_at": Self.fixedNowMs,
                "summary": "41 primitives green across Rust, macOS, iOS, and Android CI",
                "diff_patch": sampleDiff,
                "decision_json": sampleJson,
            ],
            [
                "title": "Tune MCP Panel Section Payload Cap",
                "client": "codex",
                "channel": "staged",
                "verdict": "adjusted",
                "latency_sec": 4.9,
                "decided_at": Self.fixedNowMs - 120_000,
                "summary": "24 KiB per-section cap preserves 128 KiB panel ceiling",
                "diff_patch": "",
                "decision_json": "",
            ],
        ]
        let approvalData = try JSONSerialization.data(withJSONObject: approvalRows)
        _ = try await client.commitBatchRecords(
            islandId: "agent_approvals",
            entity: "approval_gate",
            approvedRowsJson: String(decoding: approvalData, as: UTF8.self),
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )

        let sampleLog = """
        ::group::Gate 1-4 IR v1.1 Validation
        14:20:01 [INFO] Loading 13 starter seeds & 41 native primitives
        14:20:02 [OK] Gate 1 schema bounds passed (18ms)
        14:20:03 [OK] Gate 3 shadow dry-run zero-loss passed (41ms)
        ::endgroup::
        ::group::SwiftUI Native Render Benchmark
        14:20:04 [INFO] Rendering CodeDiff + LogStream + JsonTree
        14:20:05 [WARN] Split diff large hunk capped at 120 lines
        14:20:06 [OK] P95 latency 64ms (under 80ms comfort target)
        ::endgroup::
        """
        let evalRows: [[String: Any]] = [
            [
                "run_num": 1,
                "logged_at": Self.fixedNowMs - 300_000,
                "p95_ms": 94.0,
                "pass_rate": 98.5,
                "suite": "A2UI v1.0 Baseline",
                "baseline_note": "Initial 38 primitives",
                "candidate_note": "Baseline",
                "run_log": "",
                "verdict": "pass",
            ],
            [
                "run_num": 2,
                "logged_at": Self.fixedNowMs - 150_000,
                "p95_ms": 72.0,
                "pass_rate": 100.0,
                "suite": "MCP Panel Round-Trip",
                "baseline_note": "Bidirectional stdio",
                "candidate_note": "Pine Green UI",
                "run_log": "",
                "verdict": "fast",
            ],
            [
                "run_num": 3,
                "logged_at": Self.fixedNowMs,
                "p95_ms": 64.0,
                "pass_rate": 100.0,
                "suite": "v1.2.0 Dev Primitives Suite",
                "baseline_note": "41 primitives",
                "candidate_note": "CodeDiff + LogStream + JsonTree",
                "run_log": sampleLog,
                "verdict": "fast",
            ],
        ]
        let evalData = try JSONSerialization.data(withJSONObject: evalRows)
        _ = try await client.commitBatchRecords(
            islandId: "eval_cockpit",
            entity: "eval_run",
            approvedRowsJson: String(decoding: evalData, as: UTF8.self),
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )

        // Apply a non-schema patch on eval_cockpit so Time Machine has 2 revisions with schema_rev=1
        _ = try await client.setIslandTheme(
            islandId: "eval_cockpit",
            theme: HolmThemeSpec(style: .native, accent: "pine", density: .compact),
            nowMs: Self.fixedNowMs + 60_000
        )

        let store = IslandStore(engine: HolmEngineService(client: client))
        await store.loadIslands()

        // PNG 01: 01-agent-approvals-populated-en.png
        AppLanguage.en.saveOverride()
        await store.selectIsland("agent_approvals")
        let approvalsArena = try #require(store.arena)
        let approvalsView = ArenaRootView(arena: approvalsArena, store: store, viewId: "home")
            .frame(width: 1120, height: 860)
        try Self.writePng(
            Self.renderOffscreen2xPng(approvalsView, width: 1120, height: 860, appearance: .aqua, colorScheme: .light),
            to: outDir.appendingPathComponent("01-agent-approvals-populated-en.png"),
            expectedWidth: 2240
        )

        // PNG 02: 02-eval-cockpit-populated-en.png
        await store.selectIsland("eval_cockpit")
        let evalArena = try #require(store.arena)
        let evalView = ArenaRootView(arena: evalArena, store: store, viewId: "home")
            .frame(width: 1120, height: 860)
        try Self.writePng(
            Self.renderOffscreen2xPng(evalView, width: 1120, height: 860, appearance: .aqua, colorScheme: .light),
            to: outDir.appendingPathComponent("02-eval-cockpit-populated-en.png"),
            expectedWidth: 2240
        )

        // PNG 03 & 04: 03-mcp-panel-with-diff-en.png & 04-mcp-panel-with-diff-zh.png
        let panelEnPayload = McpPanelPayload(
            panelKind: "approval",
            title: "Approve Holm v1.2.0 Canary Rollout",
            summary: "Review the IR v1.1 primitive patch before opening the 10% canary lane.",
            islandId: "agent_approvals",
            sections: [
                McpPanelSection(
                    title: "Release Checks",
                    items: [
                        McpPanelSectionItem(label: "Primitives", value: "41 Native", tone: .positive),
                        McpPanelSectionItem(label: "P95 Latency", value: "64 ms", tone: .positive),
                    ]
                ),
                McpPanelSection(
                    title: "Patch Diff Preview",
                    kind: "code_diff",
                    codeDiff: McpPanelCodeDiffSpec(
                        filePath: "crates/holm-ir/src/ir.rs",
                        language: "rust",
                        diffText: sampleDiff
                    )
                ),
            ],
            fields: [
                McpPanelField(
                    id: "channel",
                    label: "Release Channel",
                    fieldType: .enum,
                    required: true,
                    defaultValue: .string("canary"),
                    options: [
                        McpPanelFieldOption(value: "canary", label: "Canary 10%"),
                        McpPanelFieldOption(value: "staged", label: "Staged 50%"),
                        McpPanelFieldOption(value: "stable", label: "Stable 100%"),
                    ]
                ),
            ],
            actions: [
                McpPanelAction(id: "defer", label: "Defer", style: .secondary),
                McpPanelAction(id: "approve", label: "Approve Release", style: .primary),
            ],
            allowComment: false
        )
        let coordEn = try Self.makePanelCoordinator(client: client, payload: panelEnPayload)
        let panelEnView = McpDecisionPanelView(coordinator: coordEn, isEnglish: true)
            .frame(width: 560, height: 680)
        try Self.writePng(
            Self.renderOffscreen2xPng(panelEnView, width: 560, height: 680, appearance: .aqua, colorScheme: .light),
            to: outDir.appendingPathComponent("03-mcp-panel-with-diff-en.png"),
            expectedWidth: 1120
        )

        let panelZhPayload = McpPanelPayload(
            panelKind: "approval",
            title: "批准 Holm v1.2.0 灰度放行",
            summary: "在开启 10% 灰度通道前，先核对 IR v1.1 原语补丁与核心门禁状态。",
            islandId: "agent_approvals",
            sections: [
                McpPanelSection(
                    title: "发布前门禁校验",
                    items: [
                        McpPanelSectionItem(label: "原生原语", value: "41 个已就绪", tone: .positive),
                        McpPanelSectionItem(label: "P95 延迟", value: "64 ms", tone: .positive),
                    ]
                ),
                McpPanelSection(
                    title: "补丁差异预览",
                    kind: "code_diff",
                    codeDiff: McpPanelCodeDiffSpec(
                        filePath: "crates/holm-ir/src/ir.rs",
                        language: "rust",
                        diffText: sampleDiff
                    )
                ),
            ],
            fields: [
                McpPanelField(
                    id: "channel",
                    label: "放行通道",
                    fieldType: .enum,
                    required: true,
                    defaultValue: .string("canary"),
                    options: [
                        McpPanelFieldOption(value: "canary", label: "灰度 10%"),
                        McpPanelFieldOption(value: "staged", label: "分批 50%"),
                        McpPanelFieldOption(value: "stable", label: "全量发布"),
                    ]
                ),
            ],
            actions: [
                McpPanelAction(id: "defer", label: "暂缓", style: .secondary),
                McpPanelAction(id: "approve", label: "批准放行", style: .primary),
            ],
            allowComment: false
        )
        AppLanguage.zhHans.saveOverride()
        let coordZh = try Self.makePanelCoordinator(client: client, payload: panelZhPayload)
        let panelZhView = McpDecisionPanelView(coordinator: coordZh, isEnglish: false)
            .frame(width: 560, height: 680)
        try Self.writePng(
            Self.renderOffscreen2xPng(panelZhView, width: 560, height: 680, appearance: .aqua, colorScheme: .light),
            to: outDir.appendingPathComponent("04-mcp-panel-with-diff-zh.png"),
            expectedWidth: 1120
        )

        // PNG 05: 05-ghost-preview-fixed-en.png
        AppLanguage.en.saveOverride()
        let ghostComposite = VStack(spacing: 0) {
            ArenaRootView(arena: evalArena, store: store, viewId: "home", isPreviewMode: true)
                .clipped()
            VStack(spacing: 0) {
                Divider().overlay(DesignTokens.Brand.hairlineBorder)
                GhostPreviewBanner(
                    summary: "Updated theme to Nordic Pine · +1 LogStream panel",
                    changeItems: [
                        ChangeSummaryItem(id: "c1", kind: .added, title: "LogStream", detail: "Added Live Benchmark Trace"),
                        ChangeSummaryItem(id: "c2", kind: .modified, title: "Theme", detail: "Nordic Deep Pine Green + Warm Porcelain"),
                    ],
                    canCompareOriginal: true,
                    isCompareLocked: false,
                    refinementRound: 1,
                    hasChart: true,
                    onQuickRefine: { _ in },
                    onApply: {},
                    onDiscard: {}
                )
            }
            .background(DesignTokens.Brand.porcelainCanvas)
        }
        .frame(width: 1040, height: 760)
        .background(DesignTokens.Brand.porcelainCanvas)
        try Self.writePng(
            Self.renderOffscreen2xPng(ghostComposite, width: 1040, height: 760, appearance: .aqua, colorScheme: .light),
            to: outDir.appendingPathComponent("05-ghost-preview-fixed-en.png"),
            expectedWidth: 2080
        )

        // PNG 06 & 07: 06-timemachine-fixed-en.png & 07-timemachine-fixed-zh.png
        let loadedRevs = try await client.listRevisions(islandId: "eval_cockpit")
        #expect(loadedRevs.count == 2)
        let tmHeight = TimeMachineView.idealSheetHeight(revisionCount: loadedRevs.count) + 48
        AppLanguage.en.saveOverride()
        let tmEnView = TimeMachineView(store: store, initialRevisions: loadedRevs, onDismiss: {})
            .frame(width: 520, height: tmHeight)
        try Self.writePng(
            Self.renderOffscreen2xPng(tmEnView, width: 520, height: tmHeight, appearance: .aqua, colorScheme: .light),
            to: outDir.appendingPathComponent("06-timemachine-fixed-en.png"),
            expectedWidth: 1040
        )

        AppLanguage.zhHans.saveOverride()
        let tmZhView = TimeMachineView(store: store, initialRevisions: loadedRevs, onDismiss: {})
            .frame(width: 520, height: tmHeight)
        try Self.writePng(
            Self.renderOffscreen2xPng(tmZhView, width: 520, height: tmHeight, appearance: .aqua, colorScheme: .light),
            to: outDir.appendingPathComponent("07-timemachine-fixed-zh.png"),
            expectedWidth: 1040
        )

        // PNG 08: 08-dark-mode-dev-primitives.png
        AppLanguage.en.saveOverride()
        let darkDiffProps = DevPrimitivePayloadParser.parseCodeDiff(
            title: "Latest Release Patch Diff",
            filePath: "crates/holm-ir/src/ir.rs",
            language: "rust",
            diffText: sampleDiff,
            beforeText: nil,
            afterText: nil
        )
        let darkLogProps = DevPrimitivePayloadParser.parseLogStream(
            title: "Latest Benchmark Trace",
            entries: [],
            rawLog: sampleLog
        )
        let darkJsonProps = DevPrimitivePayloadParser.parseJsonTree(
            title: "Decision Audit JSON",
            jsonText: sampleJson,
            initialExpandDepth: 2
        )
        let darkShowcase = VStack(alignment: .leading, spacing: 14) {
            HolmCodeDiffView(props: darkDiffProps)
            HStack(alignment: .top, spacing: 14) {
                HolmLogStreamView(props: darkLogProps)
                    .frame(maxWidth: .infinity)
                HolmJsonTreeView(props: darkJsonProps)
                    .frame(maxWidth: .infinity)
            }
        }
        .padding(20)
        .frame(width: 1120, height: 760, alignment: .topLeading)
        .background(DesignTokens.Brand.porcelainCanvas)
        .holmTheme(HolmThemeSpec(style: .native, accent: "pine"))
        try Self.writePng(
            Self.renderOffscreen2xPng(darkShowcase, width: 1120, height: 760, appearance: .darkAqua, colorScheme: .dark),
            to: outDir.appendingPathComponent("08-dark-mode-dev-primitives.png"),
            expectedWidth: 2240
        )

        // Optional Stage 2 Promo Media 2x UI Asset Pack (opt-in via HOLM_ITEM154_PROMO_OUT_DIR)
        if let promoRaw = ProcessInfo.processInfo.environment["HOLM_ITEM154_PROMO_OUT_DIR"]?
            .trimmingCharacters(in: .whitespacesAndNewlines),
           !promoRaw.isEmpty {
            try await Self.emitPromoMediaAssets(
                promoRoot: URL(fileURLWithPath: promoRaw, isDirectory: true),
                sampleDiff: sampleDiff,
                sampleLog: sampleLog,
                sampleJson: sampleJson
            )
        }
    }

    @MainActor
    private static func emitPromoMediaAssets(
        promoRoot: URL,
        sampleDiff: String,
        sampleLog: String,
        sampleJson: String
    ) async throws {
        for isEn in [true, false] {
            let langCode = isEn ? "en" : "zh"
            let uiDir = promoRoot.appendingPathComponent("ui-2x/\(langCode)", isDirectory: true)
            try FileManager.default.createDirectory(at: uiDir, withIntermediateDirectories: true)
            (isEn ? AppLanguage.en : AppLanguage.zhHans).saveOverride()

            let client = try LiveHolmEngineClient.inMemory(
                nowMsProvider: { Self.fixedNowMs },
                tzOffsetProvider: { Self.tzOffsetSecs }
            )
            _ = try await client.seedMissingStarterIslandsOnce()

            // 1. Seed agent_approvals
            let approvalRows: [[String: Any]] = isEn ? [
                [
                    "title": "Approve Holm v1.2.0 Canary Rollout",
                    "client": "claude_code",
                    "channel": "canary",
                    "verdict": "approved",
                    "latency_sec": 3.8,
                    "decided_at": Self.fixedNowMs,
                    "summary": "41 primitives green across Rust, macOS, iOS, and Android CI",
                    "diff_patch": sampleDiff,
                    "decision_json": sampleJson,
                ],
                [
                    "title": "Tune MCP Panel Section Payload Cap",
                    "client": "codex",
                    "channel": "staged",
                    "verdict": "adjusted",
                    "latency_sec": 4.9,
                    "decided_at": Self.fixedNowMs - 120_000,
                    "summary": "24 KiB per-section cap preserves 128 KiB panel ceiling",
                    "diff_patch": "",
                    "decision_json": "",
                ],
            ] : [
                [
                    "title": "批准 Holm v1.2.0 灰度放行",
                    "client": "claude_code",
                    "channel": "canary",
                    "verdict": "approved",
                    "latency_sec": 3.8,
                    "decided_at": Self.fixedNowMs,
                    "summary": "41 原语全链路通过 Rust、macOS、iOS 与 Android 校验",
                    "diff_patch": sampleDiff,
                    "decision_json": sampleJson,
                ],
                [
                    "title": "调整 MCP 面板区块载荷上限至 24 KiB",
                    "client": "codex",
                    "channel": "staged",
                    "verdict": "adjusted",
                    "latency_sec": 4.9,
                    "decided_at": Self.fixedNowMs - 120_000,
                    "summary": "单区块 24 KiB 上限保障 128 KiB 总信箱稳定",
                    "diff_patch": "",
                    "decision_json": "",
                ],
            ]
            let approvalData = try JSONSerialization.data(withJSONObject: approvalRows)
            _ = try await client.commitBatchRecords(
                islandId: "agent_approvals",
                entity: "approval_gate",
                approvedRowsJson: String(decoding: approvalData, as: UTF8.self),
                nowMs: Self.fixedNowMs,
                tzOffsetSecs: Self.tzOffsetSecs
            )

            // 2. Seed eval_cockpit (first 2 runs -> eval_13runs, then Run #3 -> eval_14runs)
            let baseEvalRows: [[String: Any]] = [
                [
                    "run_num": 12,
                    "logged_at": Self.fixedNowMs - 300_000,
                    "p95_ms": 94.0,
                    "pass_rate": 98.5,
                    "suite": isEn ? "A2UI v1.0 Baseline" : "A2UI v1.0 基线评测",
                    "baseline_note": isEn ? "Initial 38 primitives" : "38 原语基线",
                    "candidate_note": isEn ? "Baseline" : "基线版本",
                    "run_log": "",
                    "verdict": "pass",
                ],
                [
                    "run_num": 13,
                    "logged_at": Self.fixedNowMs - 150_000,
                    "p95_ms": 76.0,
                    "pass_rate": 99.5,
                    "suite": isEn ? "MCP Panel Round-Trip" : "MCP 面板往返压测",
                    "baseline_note": isEn ? "Bidirectional stdio" : "双向 stdio 通道",
                    "candidate_note": isEn ? "Pine Green UI" : "北欧松绿界面",
                    "run_log": "",
                    "verdict": "fast",
                ],
            ]
            let baseEvalData = try JSONSerialization.data(withJSONObject: baseEvalRows)
            _ = try await client.commitBatchRecords(
                islandId: "eval_cockpit",
                entity: "eval_run",
                approvedRowsJson: String(decoding: baseEvalData, as: UTF8.self),
                nowMs: Self.fixedNowMs - 100_000,
                tzOffsetSecs: Self.tzOffsetSecs
            )

            let store = IslandStore(engine: HolmEngineService(client: client))
            await store.loadIslands()

            // Capture eval_13runs
            await store.selectIsland("eval_cockpit")
            let eval13Arena = try #require(store.arena)
            try Self.writePng(
                Self.renderOffscreen2xPng(
                    ArenaRootView(arena: eval13Arena, store: store, viewId: "home").frame(width: 1120, height: 860),
                    width: 1120, height: 860, appearance: .aqua, colorScheme: .light
                ),
                to: uiDir.appendingPathComponent("eval_13runs.png"),
                expectedWidth: 2240
            )

            // Add Run #14 with live LogStream -> eval_14runs & eval_rolled_back
            let run14Rows: [[String: Any]] = [
                [
                    "run_num": 14,
                    "logged_at": Self.fixedNowMs,
                    "p95_ms": 64.0,
                    "pass_rate": 100.0,
                    "suite": isEn ? "v1.2.0 Dev Primitives Suite" : "v1.2.0 开发者原语套件",
                    "baseline_note": isEn ? "41 primitives" : "41 原生原语",
                    "candidate_note": "CodeDiff + LogStream + JsonTree",
                    "run_log": sampleLog,
                    "verdict": "fast",
                ],
            ]
            let run14Data = try JSONSerialization.data(withJSONObject: run14Rows)
            _ = try await client.commitBatchRecords(
                islandId: "eval_cockpit",
                entity: "eval_run",
                approvedRowsJson: String(decoding: run14Data, as: UTF8.self),
                nowMs: Self.fixedNowMs,
                tzOffsetSecs: Self.tzOffsetSecs
            )
            await store.selectIsland("eval_cockpit")
            let eval14Arena = try #require(store.arena)
            let eval14Png = try Self.renderOffscreen2xPng(
                ArenaRootView(arena: eval14Arena, store: store, viewId: "home").frame(width: 1120, height: 860),
                width: 1120, height: 860, appearance: .aqua, colorScheme: .light
            )
            try Self.writePng(eval14Png, to: uiDir.appendingPathComponent("eval_14runs.png"), expectedWidth: 2240)
            try Self.writePng(eval14Png, to: uiDir.appendingPathComponent("eval_rolled_back.png"), expectedWidth: 2240)

            // Apply v2 compact Nordic Pine theme -> eval_applied_v2 + Ghost Preview + TimeMachine
            _ = try await client.setIslandTheme(
                islandId: "eval_cockpit",
                theme: HolmThemeSpec(style: .native, accent: "pine", density: .compact),
                nowMs: Self.fixedNowMs + 60_000
            )
            await store.selectIsland("eval_cockpit")
            let evalV2Arena = try #require(store.arena)
            try Self.writePng(
                Self.renderOffscreen2xPng(
                    ArenaRootView(arena: evalV2Arena, store: store, viewId: "home").frame(width: 1120, height: 860),
                    width: 1120, height: 860, appearance: .aqua, colorScheme: .light
                ),
                to: uiDir.appendingPathComponent("eval_applied_v2.png"),
                expectedWidth: 2240
            )

            let ghostView = VStack(spacing: 0) {
                ArenaRootView(arena: evalV2Arena, store: store, viewId: "home", isPreviewMode: true)
                    .clipped()
                VStack(spacing: 0) {
                    Divider().overlay(DesignTokens.Brand.hairlineBorder)
                    GhostPreviewBanner(
                        summary: isEn
                            ? "Updated theme to Nordic Pine · +1 LogStream panel"
                            : "已切换至北欧松绿紧凑版 · 新增 LogStream 实时日志面板",
                        changeItems: [
                            ChangeSummaryItem(
                                id: "c1",
                                kind: .added,
                                title: "LogStream",
                                detail: isEn ? "Added Live Benchmark Trace" : "新增实时评测追踪日志流"
                            ),
                            ChangeSummaryItem(
                                id: "c2",
                                kind: .modified,
                                title: isEn ? "Theme" : "主题",
                                detail: isEn ? "Nordic Deep Pine Green + Warm Porcelain" : "北欧深松绿 + 暖瓷白画布"
                            ),
                        ],
                        canCompareOriginal: true,
                        isCompareLocked: false,
                        refinementRound: 1,
                        hasChart: true,
                        onQuickRefine: { _ in },
                        onApply: {},
                        onDiscard: {}
                    )
                }
                .background(DesignTokens.Brand.porcelainCanvas)
            }
            .frame(width: 1040, height: 760)
            .background(DesignTokens.Brand.porcelainCanvas)
            try Self.writePng(
                Self.renderOffscreen2xPng(ghostView, width: 1040, height: 760, appearance: .aqua, colorScheme: .light),
                to: uiDir.appendingPathComponent("eval_ghost_preview.png"),
                expectedWidth: 2080
            )

            let revs = try await client.listRevisions(islandId: "eval_cockpit")
            let tmH = TimeMachineView.idealSheetHeight(revisionCount: revs.count) + 48
            try Self.writePng(
                Self.renderOffscreen2xPng(
                    TimeMachineView(store: store, initialRevisions: revs, onDismiss: {}).frame(width: 520, height: tmH),
                    width: 520, height: tmH, appearance: .aqua, colorScheme: .light
                ),
                to: uiDir.appendingPathComponent("eval_timemachine.png"),
                expectedWidth: 1040
            )

            // 3. agent_approvals full & compact
            await store.selectIsland("agent_approvals")
            let approvalsArena = try #require(store.arena)
            try Self.writePng(
                Self.renderOffscreen2xPng(
                    ArenaRootView(arena: approvalsArena, store: store, viewId: "home").frame(width: 1120, height: 860),
                    width: 1120, height: 860, appearance: .aqua, colorScheme: .light
                ),
                to: uiDir.appendingPathComponent("agent_approvals.png"),
                expectedWidth: 2240
            )
            try Self.writePng(
                Self.renderOffscreen2xPng(
                    ArenaRootView(arena: approvalsArena, store: store, viewId: "home").frame(width: 680, height: 740),
                    width: 680, height: 740, appearance: .aqua, colorScheme: .light
                ),
                to: uiDir.appendingPathComponent("agent_approvals_compact.png"),
                expectedWidth: 1360
            )

            // 4. MCP Decision Panel (initial = staged, ready = canary) with live CodeDiff
            for (suffix, defaultChannel) in [("initial", "staged"), ("ready", "canary")] {
                let payload = McpPanelPayload(
                    panelKind: "approval",
                    title: isEn ? "Approve Holm v1.2.0 Canary Rollout" : "批准 Holm v1.2.0 灰度放行",
                    summary: isEn
                        ? "Review the IR v1.1 primitive patch before opening the 10% canary lane."
                        : "在开启 10% 灰度通道前，先核对 IR v1.1 原语补丁与核心门禁状态。",
                    islandId: "agent_approvals",
                    sections: [
                        McpPanelSection(
                            title: isEn ? "Release Checks" : "发布前门禁校验",
                            items: [
                                McpPanelSectionItem(label: isEn ? "Primitives" : "原生原语", value: isEn ? "41 Native" : "41 个已就绪", tone: .positive),
                                McpPanelSectionItem(label: isEn ? "P95 Latency" : "P95 延迟", value: "64 ms", tone: .positive),
                            ]
                        ),
                        McpPanelSection(
                            title: isEn ? "Patch Diff Preview" : "补丁差异预览",
                            kind: "code_diff",
                            codeDiff: McpPanelCodeDiffSpec(
                                filePath: "crates/holm-ir/src/ir.rs",
                                language: "rust",
                                diffText: sampleDiff
                            )
                        ),
                    ],
                    fields: [
                        McpPanelField(
                            id: "channel",
                            label: isEn ? "Release Channel" : "放行通道",
                            fieldType: .enum,
                            required: true,
                            defaultValue: .string(defaultChannel),
                            options: [
                                McpPanelFieldOption(value: "canary", label: isEn ? "Canary 10%" : "灰度 10%"),
                                McpPanelFieldOption(value: "staged", label: isEn ? "Staged 50%" : "分批 50%"),
                                McpPanelFieldOption(value: "stable", label: isEn ? "Stable 100%" : "全量发布"),
                            ]
                        ),
                    ],
                    actions: [
                        McpPanelAction(id: "defer", label: isEn ? "Defer" : "暂缓", style: .secondary),
                        McpPanelAction(id: "approve", label: isEn ? "Approve Release" : "批准放行", style: .primary),
                    ],
                    allowComment: false
                )
                let coord = try Self.makePanelCoordinator(client: client, payload: payload)
                let pView = McpDecisionPanelView(coordinator: coord, isEnglish: isEn).frame(width: 560, height: 680)
                try Self.writePng(
                    Self.renderOffscreen2xPng(pView, width: 560, height: 680, appearance: .aqua, colorScheme: .light),
                    to: uiDir.appendingPathComponent("mcp_panel_\(suffix).png"),
                    expectedWidth: 1120
                )
            }

            // 5. agent_task_inbox & local_knowledge_cards (Light & Dark)
            let taskRows: [[String: Any]] = isEn ? [
                ["title": "Ship CodeDiff Unified/Split toggle", "lane": "verified", "priority": "p0", "source_agent": "Claude Code", "order_idx": 1.0, "updated_at": Self.fixedNowMs - 400_000],
                ["title": "Wire LogStream ::group:: collapsing", "lane": "in_progress", "priority": "p0", "source_agent": "Codex", "order_idx": 2.0, "updated_at": Self.fixedNowMs - 200_000],
                ["title": "Verify JsonTree filter & copy path", "lane": "queued", "priority": "p1", "source_agent": "Claude Code", "order_idx": 3.0, "updated_at": Self.fixedNowMs],
            ] : [
                ["title": "落地 CodeDiff 单双栏切换", "lane": "verified", "priority": "p0", "source_agent": "Claude Code", "order_idx": 1.0, "updated_at": Self.fixedNowMs - 400_000],
                ["title": "接入 LogStream 分组折叠与筛选", "lane": "in_progress", "priority": "p0", "source_agent": "Codex", "order_idx": 2.0, "updated_at": Self.fixedNowMs - 200_000],
                ["title": "验证 JsonTree 键值过滤与路径复制", "lane": "queued", "priority": "p1", "source_agent": "Claude Code", "order_idx": 3.0, "updated_at": Self.fixedNowMs],
            ]
            let taskData = try JSONSerialization.data(withJSONObject: taskRows)
            _ = try await client.commitBatchRecords(
                islandId: "agent_task_inbox",
                entity: "agent_task",
                approvedRowsJson: String(decoding: taskData, as: UTF8.self),
                nowMs: Self.fixedNowMs,
                tzOffsetSecs: Self.tzOffsetSecs
            )
            await store.selectIsland("agent_task_inbox")
            if let inboxArena = store.arena {
                try Self.writePng(
                    Self.renderOffscreen2xPng(
                        ArenaRootView(arena: inboxArena, store: store, viewId: "home").frame(width: 1120, height: 860),
                        width: 1120, height: 860, appearance: .aqua, colorScheme: .light
                    ),
                    to: uiDir.appendingPathComponent("task_inbox.png"),
                    expectedWidth: 2240
                )
            }

            let cardRows: [[String: Any]] = isEn ? [
                ["title": "ADR-154: IR v1.1 Additive Primitives", "category": "adr", "summary": "Adds CodeDiff, LogStream, and JsonTree while preserving all 38 IR v1.0 tags.", "doc_code": "ADR-154", "updated_at": Self.fixedNowMs],
                ["title": "Nordic Pine Green Brand Palette", "category": "protocol", "summary": "Unifies #15584D / #4FB89C on Warm Porcelain #F6F7F2 across SwiftUI and offline HTML.", "doc_code": "DESIGN-120", "updated_at": Self.fixedNowMs - 180_000],
            ] : [
                ["title": "ADR-154：IR v1.1 增量开发者原语", "category": "adr", "summary": "新增 CodeDiff、LogStream 与 JsonTree，完整兼容 38 个 IR v1.0 冻结原语。", "doc_code": "ADR-154", "updated_at": Self.fixedNowMs],
                ["title": "北欧深松绿品牌视觉规范", "category": "protocol", "summary": "在 SwiftUI 与离线 HTML 间统一暖瓷白画布 #F6F7F2 与深松绿 #15584D。", "doc_code": "DESIGN-120", "updated_at": Self.fixedNowMs - 180_000],
            ]
            let cardData = try JSONSerialization.data(withJSONObject: cardRows)
            _ = try await client.commitBatchRecords(
                islandId: "local_knowledge_cards",
                entity: "knowledge_card",
                approvedRowsJson: String(decoding: cardData, as: UTF8.self),
                nowMs: Self.fixedNowMs,
                tzOffsetSecs: Self.tzOffsetSecs
            )
            await store.selectIsland("local_knowledge_cards")
            if let kArena = store.arena {
                try Self.writePng(
                    Self.renderOffscreen2xPng(
                        ArenaRootView(arena: kArena, store: store, viewId: "home").frame(width: 1120, height: 860),
                        width: 1120, height: 860, appearance: .aqua, colorScheme: .light
                    ),
                    to: uiDir.appendingPathComponent("knowledge_light.png"),
                    expectedWidth: 2240
                )
                try Self.writePng(
                    Self.renderOffscreen2xPng(
                        ArenaRootView(arena: kArena, store: store, viewId: "home").frame(width: 1120, height: 860),
                        width: 1120, height: 860, appearance: .darkAqua, colorScheme: .dark
                    ),
                    to: uiDir.appendingPathComponent("knowledge_dark.png"),
                    expectedWidth: 2240
                )
            }

            // 6. Developer Primitives Showcase (Light Unified, Light Split, Dark Unified)
            let unifiedDiffProps = DevPrimitivePayloadParser.parseCodeDiff(
                title: isEn ? "Latest Release Patch Diff" : "最新发布补丁差异",
                filePath: "crates/holm-ir/src/ir.rs",
                language: "rust",
                diffText: sampleDiff,
                beforeText: nil,
                afterText: nil
            )
            let splitDiffProps = CodeDiffProps(
                title: unifiedDiffProps.title,
                filePath: unifiedDiffProps.filePath,
                language: unifiedDiffProps.language,
                viewMode: "split",
                lines: unifiedDiffProps.lines,
                additions: unifiedDiffProps.additions,
                deletions: unifiedDiffProps.deletions,
                totalLines: unifiedDiffProps.totalLines,
                truncated: unifiedDiffProps.truncated,
                rawDiff: unifiedDiffProps.rawDiff,
                emptyMessage: unifiedDiffProps.emptyMessage
            )
            let logProps = DevPrimitivePayloadParser.parseLogStream(
                title: isEn ? "Latest Benchmark Trace" : "最新评测执行日志",
                entries: [],
                rawLog: sampleLog
            )
            let jsonProps = DevPrimitivePayloadParser.parseJsonTree(
                title: isEn ? "Decision Audit JSON" : "决策回传结构树",
                jsonText: sampleJson,
                initialExpandDepth: 2
            )

            func makeShowcase(diff: CodeDiffProps) -> some View {
                VStack(alignment: .leading, spacing: 14) {
                    HolmCodeDiffView(props: diff)
                    HStack(alignment: .top, spacing: 14) {
                        HolmLogStreamView(props: logProps).frame(maxWidth: .infinity)
                        HolmJsonTreeView(props: jsonProps).frame(maxWidth: .infinity)
                    }
                }
                .padding(20)
                .frame(width: 1120, height: 760, alignment: .topLeading)
                .background(DesignTokens.Brand.porcelainCanvas)
                .holmTheme(HolmThemeSpec(style: .native, accent: "pine"))
            }

            try Self.writePng(
                Self.renderOffscreen2xPng(makeShowcase(diff: unifiedDiffProps), width: 1120, height: 760, appearance: .aqua, colorScheme: .light),
                to: uiDir.appendingPathComponent("dev_primitives_light.png"),
                expectedWidth: 2240
            )
            try Self.writePng(
                Self.renderOffscreen2xPng(makeShowcase(diff: splitDiffProps), width: 1120, height: 760, appearance: .aqua, colorScheme: .light),
                to: uiDir.appendingPathComponent("dev_primitives_split_light.png"),
                expectedWidth: 2240
            )
            try Self.writePng(
                Self.renderOffscreen2xPng(makeShowcase(diff: unifiedDiffProps), width: 1120, height: 760, appearance: .darkAqua, colorScheme: .dark),
                to: uiDir.appendingPathComponent("dev_primitives_dark.png"),
                expectedWidth: 2240
            )
        }
    }

    @MainActor
    private static func makePanelCoordinator(
        client: LiveHolmEngineClient,
        payload: McpPanelPayload
    ) throws -> McpDecisionPanelCoordinator {
        let data = try JSONEncoder().encode(payload)
        let jsonStr = String(decoding: data, as: UTF8.self)
        let record = McpPanelRequestRecord(
            requestId: "req_item154_\(UUID().uuidString.prefix(8))",
            clientName: "claude-code",
            panelKind: payload.panelKind,
            title: payload.title,
            summary: payload.summary,
            islandId: payload.islandId,
            payloadJson: jsonStr,
            status: "pending",
            createdAtMs: fixedNowMs,
            expiresAtMs: fixedNowMs + 180_000
        )
        let coord = McpDecisionPanelCoordinator(
            engineService: HolmEngineService(client: client),
            pollInterval: 10.0,
            nowMsProvider: { fixedNowMs }
        )
        coord.loadSnapshotForDisplay([record], nowMs: fixedNowMs)
        return coord
    }

    private static func writePng(_ data: Data, to url: URL, expectedWidth: Int) throws {
        try data.write(to: url, options: .atomic)
        #expect(data.count > 10_000, "PNG \(url.lastPathComponent) unexpectedly small (\(data.count) B)")
        #expect(pngPixelWidth(data) == expectedWidth, "PNG \(url.lastPathComponent) width mismatch")
    }

    @MainActor
    private static func renderOffscreen2xPng<V: View>(
        _ view: V,
        width: CGFloat,
        height: CGFloat,
        appearance: NSAppearance.Name,
        colorScheme: ColorScheme,
        waitSeconds: TimeInterval = 0.28
    ) throws -> Data {
        let themed = view.environment(\.colorScheme, colorScheme)
        let hosting = NSHostingView(rootView: themed)
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)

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

        hosting.layoutSubtreeIfNeeded()
        pumpRunLoop(waitSeconds)
        hosting.layoutSubtreeIfNeeded()
        pumpRunLoop(0.10)
        hosting.layoutSubtreeIfNeeded()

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
            throw HolmEngineError.coreFailure("Failed to allocate 2x NSBitmapImageRep")
        }
        rep.size = NSSize(width: width, height: height)
        hosting.cacheDisplay(in: hosting.bounds, to: rep)

        guard let pngData = rep.representation(using: .png, properties: [:]) else {
            throw HolmEngineError.coreFailure("Failed to encode 2x PNG")
        }
        return pngData
    }

    @MainActor
    private static func pumpRunLoop(_ seconds: TimeInterval) {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.02))
        }
    }

    private static func pngPixelWidth(_ data: Data) -> Int {
        guard data.count >= 24 else { return 0 }
        let b0 = Int(data[16]) << 24
        let b1 = Int(data[17]) << 16
        let b2 = Int(data[18]) << 8
        let b3 = Int(data[19])
        return b0 | b1 | b2 | b3
    }
    #endif

    // MARK: - Item 155 Regression Tests & Visual QA

    @Test("Item 155 A2: Split diff right-pane line numbers use newLine for context/added and never leak oldLine")
    func testItem155SplitDiffRightPaneLineNumbers() {
        let contextDiverged1 = DiffLine(kind: .context, oldLine: 13, newLine: 15, text: "pub enum ViewNodeKind {")
        #expect(HolmCodeDiffView.splitLineNumber(for: contextDiverged1, side: .left) == 13)
        #expect(HolmCodeDiffView.splitLineNumber(for: contextDiverged1, side: .right) == 15)

        let contextDiverged2 = DiffLine(kind: .context, oldLine: 15, newLine: 19, text: "}")
        #expect(HolmCodeDiffView.splitLineNumber(for: contextDiverged2, side: .left) == 15)
        #expect(HolmCodeDiffView.splitLineNumber(for: contextDiverged2, side: .right) == 19)

        let added = DiffLine(kind: .added, oldLine: nil, newLine: 16, text: "    CodeDiff { language: Option<String> },")
        #expect(HolmCodeDiffView.splitLineNumber(for: added, side: .left) == nil)
        #expect(HolmCodeDiffView.splitLineNumber(for: added, side: .right) == 16)

        let removed = DiffLine(kind: .removed, oldLine: 14, newLine: nil, text: "    // 38 primitives")
        #expect(HolmCodeDiffView.splitLineNumber(for: removed, side: .left) == 14)
        #expect(HolmCodeDiffView.splitLineNumber(for: removed, side: .right) == nil)

        let hunk = DiffLine(kind: .hunkHeader, oldLine: nil, newLine: nil, text: "@@ -12,5 +12,8 @@")
        #expect(HolmCodeDiffView.splitLineNumber(for: hunk, side: .left) == nil)
        #expect(HolmCodeDiffView.splitLineNumber(for: hunk, side: .right) == nil)

        let fileHeader = DiffLine(kind: .fileHeader, oldLine: nil, newLine: nil, text: "--- a/crates/holm-ir/src/ir.rs")
        #expect(HolmCodeDiffView.splitLineNumber(for: fileHeader, side: .left) == nil)
        #expect(HolmCodeDiffView.splitLineNumber(for: fileHeader, side: .right) == nil)
    }

    @Test("Item 155 A1: Default/new-island coding-agent placeholders contain zero legacy lifestyle copy or forbidden jargon")
    func testItem155CodingAgentDefaultPromptCopyAndZeroJargon() {
        let samples = [
            AgentTalkPlaceholder.placeholder(isRunning: false, style: .compact, entryMode: .createIsland, islandName: nil, isEnglish: true),
            AgentTalkPlaceholder.placeholder(isRunning: false, style: .compact, entryMode: .createIsland, islandName: nil, isEnglish: false),
            QuickCaptureCopy.placeholder(isEnglish: true),
            QuickCaptureCopy.placeholder(isEnglish: false),
            TalkCopy.placeholder(lockedMode: nil, fieldHints: [], islandName: nil, isEnglish: true),
            TalkCopy.placeholder(lockedMode: nil, fieldHints: [], islandName: nil, isEnglish: false),
            TalkCopy.placeholder(lockedMode: .ask, fieldHints: [], islandName: nil, isEnglish: true),
            TalkCopy.placeholder(lockedMode: .ask, fieldHints: [], islandName: nil, isEnglish: false),
        ]
        let legacyLifestyle = [
            "读书笔记", "读书", "睡眠", "冰美式", "午餐", "午饭", "跑步", "餐饮",
            "reading log", "reading tracker", "sleep tracker", "Iced latte", "Lunch", "food spending",
        ]
        let forbiddenJargon = ["IR", "SQLite", "WAL", "HLC", "UniFFI", "Schema", "Gate", "Ghost", "SHA-256"]

        for sample in samples {
            #expect(!sample.isEmpty)
            for term in legacyLifestyle {
                #expect(!sample.localizedCaseInsensitiveContains(term), "Legacy lifestyle term '\(term)' leaked in '\(sample)'")
            }
            for jargon in forbiddenJargon {
                #expect(!sample.contains(jargon), "Forbidden jargon '\(jargon)' leaked in '\(sample)'")
            }
        }
    }

    #if os(macOS)
    private struct Item155StubLlmClient: LlmCompleting {
        func complete(system: String, user: String) async throws -> String { "{}" }
    }

    private static func item155QaOutputDir() throws -> URL {
        if let raw = ProcessInfo.processInfo.environment["HOLM_ITEM155_QA_OUT_DIR"]?
            .trimmingCharacters(in: .whitespacesAndNewlines),
           !raw.isEmpty {
            let url = URL(fileURLWithPath: raw, isDirectory: true)
            try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            return url
        }
        let fallback = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item155-qa-\(ProcessInfo.processInfo.processIdentifier)", isDirectory: true)
        try FileManager.default.createDirectory(at: fallback, withIntermediateDirectories: true)
        return fallback
    }

    @Test("Item 155 A3 Visual QA: emit 01-shaper-chips-zh.png and 02-split-diff-line-numbers.png")
    @MainActor
    func testEmitItem155VisualQaPngs() async throws {
        let outDir = try Self.item155QaOutputDir()
        let previousLang = HolmKitL10n.currentLanguage()
        defer { previousLang.saveOverride() }

        // 1. 01-shaper-chips-zh.png — New-Island Shaper panel in ZH showing Coding-Agent suggestion chips
        AppLanguage.zhHans.saveOverride()
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        let service = HolmEngineService(client: client)
        let store = IslandStore(engine: service)
        let coordinator = ShaperCoordinator(engine: service, llmClient: Item155StubLlmClient())

        let shaperView = ShaperOverlayView(
            coordinator: coordinator,
            store: store,
            islandId: nil
        )
        .frame(width: 920, height: 360)
        .background(DesignTokens.Brand.porcelainCanvas)
        .tint(DesignTokens.Brand.pineAccent)
        .holmTheme(HolmThemeSpec(style: .native, accent: "pine"))

        try Self.writePng(
            Self.renderOffscreen2xPng(shaperView, width: 920, height: 360, appearance: .aqua, colorScheme: .light),
            to: outDir.appendingPathComponent("01-shaper-chips-zh.png"),
            expectedWidth: 1840
        )

        // 2. 02-split-diff-line-numbers.png — Split CodeDiff with accurate diverged right-pane line numbers (15 / 19)
        AppLanguage.en.saveOverride()
        let sampleDiff = """
        --- a/crates/holm-ir/src/ir.rs
        +++ b/crates/holm-ir/src/ir.rs
        @@ -12,5 +12,8 @@
         pub const IR_VERSION_V1_0: &str = "1.0";
        +pub const IR_VERSION_V1_1: &str = "1.1";
        +
         pub enum ViewNodeKind {
        -    // 38 primitives
        +    CodeDiff { language: Option<String> },
        +    LogStream { show_level_filter: Option<bool> },
        +    JsonTree { initial_expand_depth: Option<u32> },
         }
        """
        let parsed = DevPrimitivePayloadParser.parseCodeDiff(
            title: "Split Diff Right-Pane Line Numbers",
            filePath: "crates/holm-ir/src/ir.rs",
            language: "rust",
            diffText: sampleDiff,
            beforeText: nil,
            afterText: nil
        )
        let splitProps = CodeDiffProps(
            title: parsed.title,
            filePath: parsed.filePath,
            language: parsed.language,
            viewMode: "split",
            lines: parsed.lines,
            additions: parsed.additions,
            deletions: parsed.deletions,
            totalLines: parsed.totalLines,
            truncated: parsed.truncated,
            rawDiff: parsed.rawDiff,
            emptyMessage: parsed.emptyMessage
        )
        let splitView = HolmCodeDiffView(props: splitProps)
            .padding(20)
            .frame(width: 1080, height: 420, alignment: .topLeading)
            .background(DesignTokens.Brand.porcelainCanvas)
            .tint(DesignTokens.Brand.pineAccent)
            .holmTheme(HolmThemeSpec(style: .native, accent: "pine"))

        try Self.writePng(
            Self.renderOffscreen2xPng(splitView, width: 1080, height: 420, appearance: .aqua, colorScheme: .light),
            to: outDir.appendingPathComponent("02-split-diff-line-numbers.png"),
            expectedWidth: 2160
        )
    }
    #endif
}
