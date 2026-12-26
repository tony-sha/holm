#if os(macOS)
import Foundation
import SQLite3
import Testing
@testable import HolmKit
@testable import HolmMacApp

/// Item102 P1-rework: a REAL-engine chain regression for the agent
/// `create_island` preview.
///
/// Unlike `Item102NewIslandAgentPreviewTests` (which uses `Item102SpyEngine`),
/// this test wires the production stack end-to-end:
///
///   scripted `ScriptedAgentTransport` (only the LLM transport is scripted)
///     -> real `HolmAgentSession` + holm-agent-bridge `create_island` tool
///        (`normalize_output` + `validate_candidate` + sandbox park)
///     -> real `AgentTalkController` `.previewReady` -> `AgentPreviewProposal`
///     -> real `HolmAppModel.bindCreateIslandPreview` draft binding
///     -> real `IslandDetailContainer` sandbox arena loader
///     -> real FFI `confirmAgentSandboxPreview` commit
///     -> real file-backed SQLite island/revision rows
///     -> `HolmAppModel.selectIsland` + snapshot load of the new island.
///
/// The LLM script is the only fake component; no network or API key is used.
@Suite("Item102 real-engine create_island preview chain", .serialized)
@MainActor
struct Item102RealEngineCreateIslandChainTests {
    static let newIslandId = "item102_real_chain_island"
    static let newIslandName = "Item102 真实链路岛"
    static let oldIslandId = "caffeine_tracker"
    static let seedHomeTitle = "习惯与健身打卡"

    @Test("Scripted create_island tool binds draft, applies through FFI and persists to SQLite")
    func createIslandPreviewBindsAppliesAndPersistsThroughRealEngine() async throws {
        // MARK: 1. Isolated temp SQLite + real engine + built-in seeds.
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_item102_real_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        let dbPath = tmp.appendingPathComponent("holm.sqlite").path
        let engine = try LiveHolmEngineClient(dbPath: dbPath)
        _ = try await engine.restoreBuiltInSeeds()

        // MARK: 2. A valid full create_island IR derived from the shipped
        // habit_pulse seed (same mutation the sidebar create flow uses), with a
        // unique synthetic identity.
        let seedJson = try HolmSeedLoader.loadSeedJson(named: "habit_pulse")
        var ir = try #require(
            JSONSerialization.jsonObject(with: Data(seedJson.utf8)) as? [String: Any]
        )
        ir["kind"] = "create_island"
        var meta = try #require(ir["meta"] as? [String: Any])
        meta["island_id"] = Self.newIslandId
        meta["name"] = Self.newIslandName
        ir["meta"] = meta
        let irJson = String(
            decoding: try JSONSerialization.data(withJSONObject: ir),
            as: UTF8.self
        )

        let args: [String: Any] = [
            "ir_json": irJson,
            "summary": "Item102 real-engine chain create",
        ]
        let argsJson = String(
            decoding: try JSONSerialization.data(withJSONObject: args),
            as: UTF8.self
        )

        // MARK: 3. Scripted transport: turn 1 emits the real tool call; turn 2
        // is the follow-up final text after the tool result is fed back.
        let toolCall = AgentToolCall(
            id: "call_item102_create_1",
            name: "create_island",
            argsJson: argsJson
        )
        let first = AgentChatResponse(
            text: "",
            toolCalls: [toolCall],
            finishReason: "tool_calls"
        )
        let second = AgentChatResponse(
            text: "已为你生成新小岛预览，确认后即创建。",
            finishReason: "stop"
        )
        let transport = ScriptedAgentTransport(scripts: [
            .init(response: first, chunkSize: 1, chunkDelayNs: 0),
            .init(response: second, chunkSize: 24, chunkDelayNs: 1_000_000),
        ])

        // MARK: 4. Real App model/session/controller over the real engine.
        let model = HolmAppModel(engineClient: engine, agentTransport: transport)
        model.agentController.isModelReadyProvider = { true }
        await model.store.loadIslands()
        await model.selectIsland(Self.oldIslandId)
        let oldId = try #require(model.store.currentIslandId)
        #expect(oldId == Self.oldIslandId)
        let oldArenaTitle = pageTitle(of: model.store.arena)

        model.agentController.submit(
            islandId: Self.oldIslandId,
            explicitPrompt: "用这份结构创建一个新的习惯打卡小岛"
        )

        // MARK: 5. Wait for the REAL session/controller to stage the proposal.
        let proposalReady = await waitUntil(timeout: 40) {
            model.agentController.activePreviewProposal != nil
        }
        guard proposalReady, let proposal = model.agentController.activePreviewProposal else {
            Issue.record("real create_island proposal was not staged; steps=\(model.agentController.steps)")
            return
        }
        #expect(proposal.toolName == "create_island")
        #expect(proposal.kind == .createIsland)
        #expect(proposal.islandId == Self.newIslandId)
        #expect(proposal.previewId.isEmpty == false)

        // The automatic drawer callback bound the proposal to a new-island draft.
        let draftId = try #require(model.activeNewIslandDraftId)
        guard case let .newIsland(scopeDraftId) = model.activeShaperScope else {
            Issue.record("expected .newIsland scope after real create preview")
            return
        }
        #expect(scopeDraftId == draftId)
        #expect(model.store.currentIslandId == oldId)
        #expect(model.sidebarSelection == .newIslandDraft(draftId))

        // The real container selects the agent-create canvas branch and loads
        // the REAL sandbox preview arena through FFI rendering.
        #expect(model.gatedCanvasAgentPreview(proposal)?.previewId == proposal.previewId)
        let container = IslandDetailContainer(appModel: model)
        #expect(container.mainCanvasBranch == .agentCreateIslandPreview)
        let previewArena = await container.loadAgentPreviewIfNeeded()
        #expect(previewArena != nil)
        #expect(previewArena?.rootNode != nil)
        #expect(pageTitle(of: previewArena) == Self.seedHomeTitle)
        #expect(pageTitle(of: model.store.arena) == oldArenaTitle)

        // MARK: 6. Apply through the real controller -> FFI confirm -> model
        // commit handler (select new island + retire draft).
        await model.agentController.applyActivePreview()

        #expect(model.agentController.activePreviewProposal == nil)
        #expect(model.store.currentIslandId == Self.newIslandId)
        #expect(model.store.currentIslandId != oldId)
        #expect(model.sidebarSelection == .island(Self.newIslandId))
        #expect(model.newIslandDrafts.isEmpty)
        #expect(model.newIslandShapers[draftId] == nil)
        #expect(model.activeNewIslandDraftId == nil)
        #expect(model.activeShaperScope == .island(Self.newIslandId))
        #expect(model.store.islands.contains { $0.islandId == Self.newIslandId })
        #expect(model.store.currentIslandSummary?.name == Self.newIslandName)
        #expect(pageTitle(of: model.store.arena) == Self.seedHomeTitle)

        // Async watcher/refresh reconciliation must not rebound to the old island.
        try await Task.sleep(for: .milliseconds(150))
        await model.store.loadIslands(selectFirstIfNeeded: false)
        #expect(model.store.currentIslandId == Self.newIslandId)
        #expect(model.sidebarSelection == .island(Self.newIslandId))

        // MARK: 7. Durable SQLite proof via a raw reader AND a freshly reopened
        // engine connection.
        let sqlite = try Item102SqliteReader(path: dbPath)
        defer { sqlite.close() }
        let storedName = sqlite.text(
            "SELECT name FROM islands WHERE island_id = '\(Self.newIslandId)';"
        )
        #expect(storedName == Self.newIslandName, "islands row should be committed to SQLite")
        let revisionCount = sqlite.int(
            "SELECT COUNT(*) FROM revisions WHERE island_id = '\(Self.newIslandId)';"
        )
        #expect(revisionCount >= 1, "at least one head revision must be persisted")

        let reopened = try LiveHolmEngineClient(dbPath: dbPath)
        let persisted = try await reopened.listIslands()
        #expect(persisted.contains { $0.islandId == Self.newIslandId })
        let reopenedSnapshot = try await reopened.loadIslandSnapshot(
            islandId: Self.newIslandId,
            viewId: "home",
            params: [:],
            viewState: [:],
            snapshotSeq: 1,
            nowMs: Int64(Date().timeIntervalSince1970 * 1000),
            tzOffsetSecs: 0
        )
        #expect(reopenedSnapshot.rootNode != nil)
    }

    // MARK: - Helpers

    private func pageTitle(of arena: ResolvedArena?) -> String? {
        guard let arena, let root = arena.rootNode else { return nil }
        if case let .page(props) = root.kind { return props.title }
        return nil
    }

    private func waitUntil(
        timeout: TimeInterval,
        condition: @escaping () -> Bool
    ) async -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(40))
        }
        return condition()
    }
}

/// Minimal raw SQLite reader for durable readback assertions.
private final class Item102SqliteReader {
    private var handle: OpaquePointer?

    init(path: String) throws {
        let rc = sqlite3_open(path, &handle)
        guard rc == SQLITE_OK else {
            throw NSError(domain: "Item102SqliteReader", code: Int(rc))
        }
    }

    func close() {
        sqlite3_close(handle)
        handle = nil
    }

    func int(_ sql: String) -> Int64 {
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(handle, sql, -1, &stmt, nil) == SQLITE_OK else { return -1 }
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_step(stmt) == SQLITE_ROW else { return 0 }
        return sqlite3_column_int64(stmt, 0)
    }

    func text(_ sql: String) -> String? {
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(handle, sql, -1, &stmt, nil) == SQLITE_OK else { return nil }
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_step(stmt) == SQLITE_ROW,
              let c = sqlite3_column_text(stmt, 0) else { return nil }
        return String(cString: c)
    }
}
#endif
