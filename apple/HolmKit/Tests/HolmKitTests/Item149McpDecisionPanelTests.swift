import Foundation
import SQLite3
import SwiftUI
import Testing
@testable import HolmKit

#if os(macOS)
import AppKit
#endif

@Suite("Item 149: Bidirectional MCP Decision Panel (A6 + A7)")
struct Item149McpDecisionPanelTests {

    // MARK: - Helpers

    private static func makeTempDbPath(tag: String) throws -> (dir: URL, dbPath: String) {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item149-\(tag)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return (dir, dir.appendingPathComponent("holm.sqlite").path)
    }

    private static func insertPendingPanelRowRaw(
        dbPath: String,
        requestId: String,
        clientName: String,
        panelKind: String,
        title: String,
        summary: String,
        islandId: String?,
        payloadJson: String,
        createdAtMs: Int64,
        expiresAtMs: Int64
    ) throws {
        var db: OpaquePointer?
        let rcOpen = sqlite3_open_v2(dbPath, &db, SQLITE_OPEN_READWRITE, nil)
        guard rcOpen == SQLITE_OK, let db else {
            if let db { sqlite3_close(db) }
            throw HolmEngineError.coreFailure("Failed to open temp DB for panel row insert (rc=\(rcOpen))")
        }
        defer { sqlite3_close(db) }
        sqlite3_busy_timeout(db, 5000)

        let sql = """
        INSERT INTO mcp_panel_requests (
            request_id, client_name, panel_kind, title, summary, island_id,
            payload_json, status, created_at_ms, expires_at_ms
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8, ?9);
        """
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else {
            let msg = String(cString: sqlite3_errmsg(db))
            throw HolmEngineError.coreFailure("Failed to prepare insert: \(msg)")
        }
        defer { sqlite3_finalize(stmt) }

        let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        sqlite3_bind_text(stmt, 1, requestId, -1, transient)
        sqlite3_bind_text(stmt, 2, clientName, -1, transient)
        sqlite3_bind_text(stmt, 3, panelKind, -1, transient)
        sqlite3_bind_text(stmt, 4, title, -1, transient)
        sqlite3_bind_text(stmt, 5, summary, -1, transient)
        if let islandId {
            sqlite3_bind_text(stmt, 6, islandId, -1, transient)
        } else {
            sqlite3_bind_null(stmt, 6)
        }
        sqlite3_bind_text(stmt, 7, payloadJson, -1, transient)
        sqlite3_bind_int64(stmt, 8, createdAtMs)
        sqlite3_bind_int64(stmt, 9, expiresAtMs)

        let rcStep = sqlite3_step(stmt)
        guard rcStep == SQLITE_DONE else {
            let msg = String(cString: sqlite3_errmsg(db))
            throw HolmEngineError.coreFailure("Insert failed (rc=\(rcStep)): \(msg)")
        }
    }

    private static func readPanelRowStatusRaw(
        dbPath: String,
        requestId: String
    ) throws -> (status: String, responseJson: String?)? {
        var db: OpaquePointer?
        let rcOpen = sqlite3_open_v2(dbPath, &db, SQLITE_OPEN_READONLY, nil)
        guard rcOpen == SQLITE_OK, let db else {
            if let db { sqlite3_close(db) }
            throw HolmEngineError.coreFailure("Failed to open temp DB RO (rc=\(rcOpen))")
        }
        defer { sqlite3_close(db) }
        sqlite3_busy_timeout(db, 5000)

        let sql = "SELECT status, response_json FROM mcp_panel_requests WHERE request_id = ?1;"
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else {
            throw HolmEngineError.coreFailure("Failed to prepare status query")
        }
        defer { sqlite3_finalize(stmt) }
        let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        sqlite3_bind_text(stmt, 1, requestId, -1, transient)

        guard sqlite3_step(stmt) == SQLITE_ROW else {
            return nil
        }
        let status = sqlite3_column_text(stmt, 0).map { String(cString: $0) } ?? ""
        let responseJson = sqlite3_column_text(stmt, 1).map { String(cString: $0) }
        return (status, responseJson)
    }

    private static func readOplogCountRaw(dbPath: String) throws -> Int64 {
        var db: OpaquePointer?
        let rcOpen = sqlite3_open_v2(dbPath, &db, SQLITE_OPEN_READONLY, nil)
        guard rcOpen == SQLITE_OK, let db else {
            if let db { sqlite3_close(db) }
            throw HolmEngineError.coreFailure("Failed to open temp DB RO (rc=\(rcOpen))")
        }
        defer { sqlite3_close(db) }
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(db, "SELECT COUNT(*) FROM oplog;", -1, &stmt, nil) == SQLITE_OK, let stmt else {
            throw HolmEngineError.coreFailure("Failed to prepare oplog count")
        }
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_step(stmt) == SQLITE_ROW else { return 0 }
        return sqlite3_column_int64(stmt, 0)
    }

    private static func findRepoRoot() -> URL? {
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<10 {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("Cargo.toml").path) {
                return dir
            }
            dir = dir.deletingLastPathComponent()
        }
        return nil
    }

    // MARK: - 1. Canonical Wire Schema Decode & Response Encode (P1-1)

    @Test("Canonical Rust CanonicalPanelSpec wire keys (kind, sections[].title, schema_version, island_id) and response action_label round-trip accurately")
    func canonicalRustWireSchemaDecodingAndResponseEncoding() throws {
        for kind in ["approval", "decision", "form", "a2ui_panel"] {
            let rustWireJson = """
            {
              "schema_version": 1,
              "kind": "\(kind)",
              "title": "Panel \(kind)",
              "summary": "Summary for \(kind)",
              "island_id": "caffeine_tracker",
              "sections": [
                {
                  "title": "Rust Section Title \(kind)",
                  "items": [
                    {"label": "Check", "value": "Green", "tone": "positive"}
                  ]
                }
              ],
              "fields": [],
              "actions": [
                {"id": "confirm", "label": "Confirm \(kind)", "style": "primary"}
              ],
              "allow_comment": true,
              "degraded_components": []
            }
            """
            let decoded = McpPanelPayload.decode(
                from: rustWireJson,
                fallbackTitle: "Fallback",
                fallbackSummary: "",
                fallbackPanelKind: "approval"
            )
            #expect(decoded.schemaVersion == 1)
            #expect(decoded.panelKind == kind)
            #expect(decoded.islandId == "caffeine_tracker")
            #expect(decoded.sections.count == 1)
            #expect(decoded.sections[0].title == "Rust Section Title \(kind)")
        }

        // When payload omits `kind`, fallbackPanelKind (from FfiMcpPanelRequest.panelKind) MUST win over hardcoded "approval".
        let omittedKindJson = #"{"title":"No Kind","summary":"","sections":[{"title":"Sec A","items":[]}],"fields":[],"actions":[{"id":"ok","label":"OK","style":"primary"}],"allow_comment":false,"degraded_components":[]}"#
        let fallbackDecoded = McpPanelPayload.decode(
            from: omittedKindJson,
            fallbackTitle: "No Kind",
            fallbackSummary: "",
            fallbackPanelKind: "form"
        )
        #expect(fallbackDecoded.panelKind == "form")
        #expect(fallbackDecoded.sections[0].title == "Sec A")

        // Response JSON must include `action_id`, `action_label`, `values`, and `comment`.
        let encodedResp = try McpPanelPayloadValidator.encodeResponseJson(
            actionId: "deploy",
            actionLabel: "Deploy Now",
            values: ["percent": .number(25), "dry_run": .bool(false)],
            comment: "Ready"
        )
        #expect(encodedResp.contains("\"action_id\":\"deploy\""))
        #expect(encodedResp.contains("\"action_label\":\"Deploy Now\""))
        #expect(encodedResp.contains("\"percent\":25"))
        #expect(encodedResp.contains("\"dry_run\":false"))
        #expect(encodedResp.contains("\"comment\":\"Ready\""))
    }

    // MARK: - 2. Real Rust `holm` CLI -> SQLite -> Swift `LiveHolmEngineClient` -> `holm` stdout Cross-Boundary E2E (P1-1)

    #if os(macOS)
    @MainActor
    @Test("Real Rust holm CLI (form + A2UI v0.8) round-trips end-to-end with Swift McpDecisionPanelCoordinator")
    func realRustHolmCliToSwiftPanelCrossBoundaryE2E() async throws {
        let repoRoot = try #require(Self.findRepoRoot())
        let holmBin = try Self.ensureHolmCliBinary(repoRoot: repoRoot)

        let (dir, dbPath) = try Self.makeTempDbPath(tag: "rust-swift-e2e")
        defer { try? FileManager.default.removeItem(at: dir) }

        let liveClient = try LiveHolmEngineClient(dbPath: dbPath)
        _ = try await liveClient.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: liveClient)

        let coordinator = McpDecisionPanelCoordinator(
            engineService: service,
            pollInterval: 0.05
        )
        defer { coordinator.stopCountdownLoop() }

        // Spawn real `holm mcp --db <dbPath> --allow-ui --client-name claude-code`.
        let proc = Process()
        proc.executableURL = holmBin
        proc.arguments = ["mcp", "--db", dbPath, "--allow-ui", "--client-name", "claude-code"]
        let stdinPipe = Pipe()
        let stdoutPipe = Pipe()
        let stderrPipe = Pipe()
        proc.standardInput = stdinPipe
        proc.standardOutput = stdoutPipe
        proc.standardError = stderrPipe
        try proc.run()
        defer {
            try? stdinPipe.fileHandleForWriting.close()
            if proc.isRunning {
                proc.terminate()
            }
            proc.waitUntilExit()
        }

        let lineReader = AsyncLineReader(handle: stdoutPipe.fileHandleForReading)

        func sendRpc(_ obj: [String: Any]) throws {
            let data = try JSONSerialization.data(withJSONObject: obj, options: [])
            stdinPipe.fileHandleForWriting.write(data)
            stdinPipe.fileHandleForWriting.write(Data("\n".utf8))
        }

        // 1. Initialize handshake
        try sendRpc([
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": [
                "protocolVersion": "2024-11-05",
                "clientInfo": ["name": "claude-code", "version": "1.0.0"],
            ],
        ])
        let initLine = try await lineReader.nextLine(timeoutSeconds: 10.0)
        #expect(initLine.contains("\"result\""))

        // 2. Sub-test A: Canonical `form` request with structured `sections[].title`
        try sendRpc([
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": [
                "name": "request_human_decision",
                "arguments": [
                    "kind": "form",
                    "title": "Rollout Parameters",
                    "summary": "Confirm rollout before tagging.",
                    "island_id": "caffeine_tracker",
                    "sections": [
                        [
                            "title": "Rollout Checks",
                            "items": [
                                ["label": "Unit Tests", "value": "875 passed", "tone": "positive"],
                            ],
                        ],
                    ],
                    "fields": [
                        [
                            "id": "percent",
                            "label": "Canary Percent",
                            "field_type": "number",
                            "required": true,
                            "default_value": 10,
                            "min": 1,
                            "max": 100,
                        ],
                    ],
                    "actions": [
                        ["id": "deploy", "label": "Deploy Now", "style": "primary"],
                    ],
                    "allow_comment": true,
                    "timeout_sec": 30,
                ],
            ],
        ])

        // Wait up to 10s for real Rust CLI to insert row into SQLite and Swift coordinator to observe it.
        let formDeadline = Date().addingTimeInterval(10.0)
        while coordinator.activeRequest == nil && Date() < formDeadline {
            await coordinator.refreshPendingRequests()
            if coordinator.activeRequest == nil {
                try await Task.sleep(nanoseconds: 50_000_000)
            }
        }
        let formReq = try #require(coordinator.activeRequest)
        let formPayload = try #require(coordinator.activePayload)
        #expect(formReq.panelKind == "form")
        #expect(formPayload.panelKind == "form")
        #expect(formPayload.sections.count == 1)
        #expect(formPayload.sections[0].title == "Rollout Checks")
        #expect(formPayload.islandId == "caffeine_tracker")

        // Fill field + comment and submit via Swift coordinator.
        coordinator.setTextDraft("25", for: formReq.requestId, fieldId: "percent")
        coordinator.setComment("Ship it", for: formReq.requestId)
        let deployAction = try #require(formPayload.actions.first(where: { $0.id == "deploy" }))
        let formSubmitted = await coordinator.submitAction(deployAction, isEnglish: true)
        #expect(formSubmitted == true)

        // Read real Rust `holm` stdout JSON-RPC response and verify round-trip!
        let formRespLine = try await lineReader.nextLine(timeoutSeconds: 10.0)
        let formRpc = try #require(
            JSONSerialization.jsonObject(with: Data(formRespLine.utf8)) as? [String: Any]
        )
        let formResult = try #require(formRpc["result"] as? [String: Any])
        #expect((formResult["isError"] as? Bool) == false)
        let formContent = try #require(formResult["content"] as? [[String: Any]])
        let formText = try #require(formContent.first?["text"] as? String)
        let formBody = try #require(
            JSONSerialization.jsonObject(with: Data(formText.utf8)) as? [String: Any]
        )
        #expect((formBody["ok"] as? Bool) == true)
        #expect((formBody["status"] as? String) == "submitted")
        #expect((formBody["action_id"] as? String) == "deploy")
        #expect((formBody["action_label"] as? String) == "Deploy Now")
        let formValues = try #require(formBody["values"] as? [String: Any])
        #expect((formValues["percent"] as? NSNumber)?.intValue == 25)
        #expect((formBody["comment"] as? String) == "Ship it")

        // 3. Sub-test B: Real A2UI v0.8 `surfaceUpdate` producing `a2ui_panel` + section title + degraded Video
        try sendRpc([
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": [
                "name": "request_human_decision",
                "arguments": [
                    "a2ui": [
                        "surfaceUpdate": [
                            "surfaceId": "triage_surface",
                            "components": [
                                [
                                    "id": "root",
                                    "component": [
                                        "Column": [
                                            "children": ["explicitList": ["hdr", "card_main", "vid_1", "btn_ok"]],
                                        ],
                                    ],
                                ],
                                [
                                    "id": "hdr",
                                    "component": [
                                        "Text": [
                                            "text": ["literalString": "A2UI Triage Panel"],
                                            "usageHint": "h1",
                                        ],
                                    ],
                                ],
                                [
                                    "id": "card_main",
                                    "component": [
                                        "Card": [
                                            "title": ["literalString": "Release Signals"],
                                            "children": ["explicitList": ["metric_txt", "lane_pick"]],
                                        ],
                                    ],
                                ],
                                [
                                    "id": "metric_txt",
                                    "component": [
                                        "Text": [
                                            "text": ["literalString": "Regression Suite: 100% green"],
                                            "usageHint": "body",
                                        ],
                                    ],
                                ],
                                [
                                    "id": "lane_pick",
                                    "component": [
                                        "ChoicePicker": [
                                            "label": ["literalString": "Release Lane"],
                                            "options": [
                                                ["value": "canary", "label": "Canary"],
                                                ["value": "stable", "label": "Stable"],
                                            ],
                                        ],
                                    ],
                                ],
                                [
                                    "id": "vid_1",
                                    "component": [
                                        "Video": [
                                            "url": ["literalString": "https://example.com/demo.mp4"],
                                        ],
                                    ],
                                ],
                                [
                                    "id": "btn_ok",
                                    "component": [
                                        "Button": [
                                            "label": ["literalString": "Confirm Scope"],
                                            "primary": true,
                                        ],
                                    ],
                                ],
                            ],
                        ],
                    ],
                    "timeout_sec": 30,
                ],
            ],
        ])

        let a2uiDeadline = Date().addingTimeInterval(10.0)
        while coordinator.activeRequest == nil && Date() < a2uiDeadline {
            await coordinator.refreshPendingRequests()
            if coordinator.activeRequest == nil {
                try await Task.sleep(nanoseconds: 50_000_000)
            }
        }
        let a2uiReq = try #require(coordinator.activeRequest)
        let a2uiPayload = try #require(coordinator.activePayload)
        #expect(a2uiReq.panelKind == "a2ui_panel")
        #expect(a2uiPayload.panelKind == "a2ui_panel")
        #expect(!a2uiPayload.sections.isEmpty)
        #expect(a2uiPayload.sections[0].title == "Release Signals")
        #expect(a2uiPayload.degradedComponents.contains(where: { $0.contains("Video") }))

        let a2uiAction = try #require(a2uiPayload.actions.first)
        let a2uiSubmitted = await coordinator.submitAction(a2uiAction, isEnglish: true)
        #expect(a2uiSubmitted == true)

        let a2uiRespLine = try await lineReader.nextLine(timeoutSeconds: 10.0)
        let a2uiRpc = try #require(
            JSONSerialization.jsonObject(with: Data(a2uiRespLine.utf8)) as? [String: Any]
        )
        let a2uiResult = try #require(a2uiRpc["result"] as? [String: Any])
        #expect((a2uiResult["isError"] as? Bool) == false)
        let a2uiContent = try #require(a2uiResult["content"] as? [[String: Any]])
        let a2uiText = try #require(a2uiContent.first?["text"] as? String)
        let a2uiBody = try #require(
            JSONSerialization.jsonObject(with: Data(a2uiText.utf8)) as? [String: Any]
        )
        #expect((a2uiBody["ok"] as? Bool) == true)
        #expect((a2uiBody["status"] as? String) == "submitted")
        #expect((a2uiBody["action_label"] as? String) == "Confirm Scope")
        let degraded = try #require(a2uiBody["degraded_components"] as? [String])
        #expect(degraded.contains(where: { $0.contains("Video") }))
    }

    private static func ensureHolmCliBinary(repoRoot: URL) throws -> URL {
        let debugBin = repoRoot.appendingPathComponent("target/debug/holm")
        if FileManager.default.isExecutableFile(atPath: debugBin.path) {
            return debugBin
        }
        let releaseBin = repoRoot.appendingPathComponent("target/release/holm")
        if FileManager.default.isExecutableFile(atPath: releaseBin.path) {
            return releaseBin
        }
        let build = Process()
        build.currentDirectoryURL = repoRoot
        build.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        build.arguments = ["cargo", "build", "-q", "-p", "holm-cli", "--bin", "holm"]
        try build.run()
        build.waitUntilExit()
        guard build.terminationStatus == 0,
              FileManager.default.isExecutableFile(atPath: debugBin.path) else {
            throw HolmEngineError.coreFailure("Could not build holm CLI binary for cross-boundary E2E test")
        }
        return debugBin
    }
    #endif

    // MARK: - 3. Dynamic Swift Dispatch (A6)

    @Test("v1.1.0 MCP panel methods dynamically dispatch through HolmEngineService to LiveHolmEngineClient")
    func dynamicDispatchThroughHolmEngineService() async throws {
        let (dir, dbPath) = try Self.makeTempDbPath(tag: "dispatch")
        defer { try? FileManager.default.removeItem(at: dir) }

        let liveClient = try LiveHolmEngineClient(dbPath: dbPath)
        _ = try await liveClient.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: liveClient)

        let nowMs: Int64 = 1_765_000_000_000
        let payloadJson = """
        {
          "schema_version": 1,
          "kind": "approval",
          "title": "Confirm Tag",
          "summary": "Verify dispatch",
          "island_id": "caffeine_tracker",
          "sections": [],
          "fields": [],
          "actions": [{"id": "approve", "label": "Approve", "style": "primary"}],
          "allow_comment": false,
          "degraded_components": []
        }
        """

        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "req_dispatch_1",
            clientName: "claude-code",
            panelKind: "approval",
            title: "Confirm Tag",
            summary: "Verify dispatch",
            islandId: "caffeine_tracker",
            payloadJson: payloadJson,
            createdAtMs: nowMs,
            expiresAtMs: nowMs + 60_000
        )

        let watermark = try await service.getContentChangeWatermark()
        #expect(!watermark.isEmpty)

        let pending = try await service.listPendingMcpPanelRequests(nowMs: nowMs + 1000)
        #expect(pending.count == 1)
        #expect(pending[0].requestId == "req_dispatch_1")
        #expect(pending[0].clientName == "claude-code")

        let firstResolve = try await service.resolveMcpPanelRequest(
            requestId: "req_dispatch_1",
            status: "submitted",
            responseJson: #"{"action_id":"approve","action_label":"Approve","values":{}}"#,
            nowMs: nowMs + 2000
        )
        #expect(firstResolve == true)

        // Anti-replay: second resolve MUST return false.
        let secondResolve = try await service.resolveMcpPanelRequest(
            requestId: "req_dispatch_1",
            status: "cancelled",
            responseJson: nil,
            nowMs: nowMs + 3000
        )
        #expect(secondResolve == false)

        // Expired dismissal via HolmEngineService.
        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "req_dispatch_expired",
            clientName: "codex",
            panelKind: "approval",
            title: "Stale",
            summary: "",
            islandId: nil,
            payloadJson: payloadJson,
            createdAtMs: nowMs,
            expiresAtMs: nowMs + 500
        )
        let expiredCount = try await service.dismissAllExpiredMcpPanelRequests(nowMs: nowMs + 5000)
        #expect(expiredCount == 1)
    }

    // MARK: - 4. Coordinator E2E Round-Trip (Submit, Validation, Destructive Bypass, Cancel, Queue, Auto-Dismiss)

    @MainActor
    @Test("Coordinator handles FIFO queue, validation, submit, cancel, focus-once, and auto-dismiss cleanly")
    func coordinatorE2ERoundTrip() async throws {
        let (dir, dbPath) = try Self.makeTempDbPath(tag: "coordinator")
        defer { try? FileManager.default.removeItem(at: dir) }

        let liveClient = try LiveHolmEngineClient(dbPath: dbPath)
        _ = try await liveClient.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: liveClient)

        let clockBox = LockedClock(nowMs: 1_765_100_000_000)
        let coordinator = McpDecisionPanelCoordinator(
            engineService: service,
            pollInterval: 0.05,
            nowMsProvider: { clockBox.nowMs }
        )

        var newArrivalIds: [String] = []
        var localMutateCount = 0
        var allDismissedCount = 0
        coordinator.onNewRequestArrived = { rec in
            newArrivalIds.append(rec.requestId)
        }
        coordinator.onDidMutateLocalPanelTable = {
            localMutateCount += 1
        }
        coordinator.onAllRequestsDismissed = {
            allDismissedCount += 1
        }

        let payload1 = """
        {
          "schema_version": 1,
          "kind": "form",
          "title": "Release Parameters",
          "summary": "Confirm rollout parameters before tagging.",
          "island_id": "caffeine_tracker",
          "sections": [
            {
              "title": "Pre-flight",
              "items": [
                {"label": "Branch", "value": "v1.1.0", "tone": "neutral"}
              ]
            }
          ],
          "fields": [
            {
              "id": "reason",
              "label": "Release Note",
              "field_type": "text",
              "required": true,
              "default_value": null,
              "placeholder": "Summary",
              "options": [],
              "min": null,
              "max": null
            },
            {
              "id": "percent",
              "label": "Canary Percent",
              "field_type": "number",
              "required": true,
              "default_value": 10,
              "placeholder": null,
              "options": [],
              "min": 1,
              "max": 100
            }
          ],
          "actions": [
            {"id": "approve", "label": "Approve", "style": "primary"},
            {"id": "reject", "label": "Reject", "style": "destructive"}
          ],
          "allow_comment": true,
          "degraded_components": []
        }
        """
        let payload2 = """
        {
          "schema_version": 1,
          "kind": "decision",
          "title": "Second Queued Request",
          "summary": "Pending behind first request.",
          "island_id": null,
          "sections": [],
          "fields": [],
          "actions": [{"id": "ok", "label": "OK", "style": "primary"}],
          "allow_comment": false,
          "degraded_components": []
        }
        """

        let t0 = clockBox.nowMs
        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "req_q1",
            clientName: "claude-code",
            panelKind: "form",
            title: "Release Parameters",
            summary: "Confirm rollout parameters before tagging.",
            islandId: "caffeine_tracker",
            payloadJson: payload1,
            createdAtMs: t0,
            expiresAtMs: t0 + 180_000
        )
        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "req_q2",
            clientName: "codex",
            panelKind: "decision",
            title: "Second Queued Request",
            summary: "Pending behind first request.",
            islandId: nil,
            payloadJson: payload2,
            createdAtMs: t0 + 100,
            expiresAtMs: t0 + 180_000
        )

        await coordinator.refreshPendingRequests()
        #expect(coordinator.pendingRequests.count == 2)
        #expect(coordinator.activeRequest?.requestId == "req_q1")
        #expect(coordinator.activePayload?.panelKind == "form")
        #expect(coordinator.activePayload?.sections.first?.title == "Pre-flight")
        #expect(newArrivalIds == ["req_q1"])

        // Refreshing again must NOT re-fire onNewRequestArrived (never re-steals focus).
        await coordinator.refreshPendingRequests()
        #expect(newArrivalIds == ["req_q1"])

        // Primary action fails validation while required `reason` is blank.
        let approveAction = McpPanelAction(id: "approve", label: "Approve", style: .primary)
        let blocked = await coordinator.submitAction(approveAction, isEnglish: true)
        #expect(blocked == false)
        #expect(coordinator.fieldErrorsByRequestId["req_q1"]?["reason"] != nil)

        // Fill required field + out-of-range number -> still blocked.
        coordinator.setTextDraft("Ship v1.1.0", for: "req_q1", fieldId: "reason")
        coordinator.setTextDraft("250", for: "req_q1", fieldId: "percent")
        let blockedRange = await coordinator.submitAction(approveAction, isEnglish: true)
        #expect(blockedRange == false)
        #expect(coordinator.fieldErrorsByRequestId["req_q1"]?["percent"] != nil)

        // Fix number + add comment -> submit succeeds!
        coordinator.setTextDraft("25", for: "req_q1", fieldId: "percent")
        coordinator.setComment("Looks solid", for: "req_q1")
        let submitted = await coordinator.submitAction(approveAction, isEnglish: true)
        #expect(submitted == true)
        #expect(localMutateCount >= 1)

        let row1 = try Self.readPanelRowStatusRaw(dbPath: dbPath, requestId: "req_q1")
        #expect(row1?.status == "submitted")
        let respJson = try #require(row1?.responseJson)
        #expect(respJson.contains("\"action_id\":\"approve\""))
        #expect(respJson.contains("\"action_label\":\"Approve\""))
        #expect(respJson.contains("\"percent\":25"))
        #expect(respJson.contains("\"reason\":\"Ship v1.1.0\""))
        #expect(respJson.contains("\"comment\":\"Looks solid\""))

        // Queue advances automatically to req_q2; cancel it.
        #expect(coordinator.activeRequest?.requestId == "req_q2")
        #expect(coordinator.activePayload?.panelKind == "decision")
        let cancelled = await coordinator.cancelActiveRequest()
        #expect(cancelled == true)
        let row2 = try Self.readPanelRowStatusRaw(dbPath: dbPath, requestId: "req_q2")
        #expect(row2?.status == "cancelled")
        #expect(coordinator.pendingRequests.isEmpty)
        #expect(allDismissedCount == 1)
        #expect(!coordinator.isCountdownLoopRunning)

        // Test auto-dismiss via countdown loop when a 3rd request expires.
        let t1 = clockBox.nowMs
        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "req_q3_expiring",
            clientName: "cursor",
            panelKind: "decision",
            title: "Auto Dismiss Test",
            summary: "Expires soon",
            islandId: nil,
            payloadJson: payload2,
            createdAtMs: t1,
            expiresAtMs: t1 + 1000
        )
        await coordinator.refreshPendingRequests()
        #expect(coordinator.pendingRequests.count == 1)
        #expect(coordinator.isCountdownLoopRunning)

        // Advance virtual clock past expiry and wait up to 5s (CI-safe) for 0.05s loop to auto-dismiss.
        clockBox.nowMs = t1 + 2000
        let deadline = Date().addingTimeInterval(5.0)
        while !coordinator.pendingRequests.isEmpty && Date() < deadline {
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        #expect(coordinator.pendingRequests.isEmpty)
        #expect(allDismissedCount == 2)
        let row3 = try Self.readPanelRowStatusRaw(dbPath: dbPath, requestId: "req_q3_expiring")
        #expect(row3?.status == "timed_out")
        coordinator.stopCountdownLoop()
    }

    @MainActor
    @Test("onAllRequestsDismissed is strictly edge-triggered across overlapping and repeated empty refreshes")
    func onAllRequestsDismissedEdgeTriggeredRegression() async throws {
        let (dir, dbPath) = try Self.makeTempDbPath(tag: "dismiss-edge")
        defer { try? FileManager.default.removeItem(at: dir) }

        let liveClient = try LiveHolmEngineClient(dbPath: dbPath)
        _ = try await liveClient.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: liveClient)

        let clockBox = LockedClock(nowMs: 1_765_150_000_000)
        let coordinator = McpDecisionPanelCoordinator(
            engineService: service,
            pollInterval: 0.05,
            nowMsProvider: { clockBox.nowMs }
        )
        defer { coordinator.stopCountdownLoop() }

        var allDismissedCount = 0
        coordinator.onAllRequestsDismissed = {
            allDismissedCount += 1
        }

        // Repeated empty refreshes while idle must never fire onAllRequestsDismissed.
        for _ in 0..<3 {
            await coordinator.refreshPendingRequests()
        }
        #expect(coordinator.pendingRequests.isEmpty)
        #expect(allDismissedCount == 0)

        let payloadJson = #"{"schema_version":1,"kind":"decision","title":"Edge Check","summary":"Single transition","island_id":null,"sections":[],"fields":[],"actions":[{"id":"ok","label":"OK","style":"primary"}],"allow_comment":false,"degraded_components":[]}"#
        let t0 = clockBox.nowMs
        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "req_edge_1",
            clientName: "codex",
            panelKind: "decision",
            title: "Edge Check",
            summary: "Single transition",
            islandId: nil,
            payloadJson: payloadJson,
            createdAtMs: t0,
            expiresAtMs: t0 + 1000
        )

        await coordinator.refreshPendingRequests()
        #expect(coordinator.pendingRequests.count == 1)
        #expect(allDismissedCount == 0)

        // Advance past expiry and race multiple concurrent refreshes across the non-empty -> empty transition.
        clockBox.nowMs = t0 + 2000
        let dismissTasks = (0..<6).map { _ in
            Task { @MainActor in
                await coordinator.refreshPendingRequests()
            }
        }
        for task in dismissTasks {
            await task.value
        }
        #expect(coordinator.pendingRequests.isEmpty)
        #expect(allDismissedCount == 1)
        #expect(!coordinator.isCountdownLoopRunning)

        // Repeated empty refreshes after dismissal must never double-fire onAllRequestsDismissed.
        for _ in 0..<3 {
            await coordinator.refreshPendingRequests()
        }
        let idleTasks = (0..<4).map { _ in
            Task { @MainActor in
                await coordinator.refreshPendingRequests()
            }
        }
        for task in idleTasks {
            await task.value
        }
        #expect(coordinator.pendingRequests.isEmpty)
        #expect(allDismissedCount == 1)
    }

    // MARK: - 5. Anti-Self-Wake Watermark Invariance (A1 + A6 + A7)

    @MainActor
    @Test("Local mcp_panel_requests writes keep content watermark invariant and produce zero oplog rows")
    func antiSelfWakeWatermarkInvariance() async throws {
        let (dir, dbPath) = try Self.makeTempDbPath(tag: "watermark")
        defer { try? FileManager.default.removeItem(at: dir) }

        let liveClient = try LiveHolmEngineClient(dbPath: dbPath)
        _ = try await liveClient.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: liveClient)

        let oplogBefore = try Self.readOplogCountRaw(dbPath: dbPath)
        let watermarkBefore = try await service.getContentChangeWatermark()
        #expect(!watermarkBefore.isEmpty)

        let nowMs: Int64 = 1_765_200_000_000
        let payloadJson = #"{"schema_version":1,"kind":"approval","title":"Ping","summary":"","island_id":null,"sections":[],"fields":[],"actions":[{"id":"ok","label":"OK","style":"primary"}],"allow_comment":false,"degraded_components":[]}"#
        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "req_wm_1",
            clientName: "claude-code",
            panelKind: "approval",
            title: "Ping",
            summary: "",
            islandId: nil,
            payloadJson: payloadJson,
            createdAtMs: nowMs,
            expiresAtMs: nowMs + 60_000
        )

        let watermarkAfterInsert = try await service.getContentChangeWatermark()
        #expect(watermarkAfterInsert == watermarkBefore)

        let resolved = try await service.resolveMcpPanelRequest(
            requestId: "req_wm_1",
            status: "submitted",
            responseJson: #"{"action_id":"ok","action_label":"OK","values":{}}"#,
            nowMs: nowMs + 500
        )
        #expect(resolved == true)

        let watermarkAfterResolve = try await service.getContentChangeWatermark()
        #expect(watermarkAfterResolve == watermarkBefore)

        let oplogAfter = try Self.readOplogCountRaw(dbPath: dbPath)
        #expect(oplogAfter == oplogBefore)

        // Real island content write MUST advance the content watermark.
        _ = try await service.executeAction(
            islandId: "caffeine_tracker",
            actionId: "quick_add",
            args: ["drink": .text("Espresso"), "mg": .int(75), "size_ml": .int(35)],
            viewId: "home",
            nowMs: nowMs + 1000
        )
        let watermarkAfterContentWrite = try await service.getContentChangeWatermark()
        #expect(watermarkAfterContentWrite != watermarkBefore)
    }

    // MARK: - 6. Real-Engine 2x Offscreen Visual Captures (A7, Canonical Rust Wire Keys)

    #if os(macOS)
    @MainActor
    @Test("Renders 6 real-engine 2x Retina PNG visuals (Approval, Parameter Form, A2UI Panel in Light & Dark)")
    func captureRealEngine2xPanelVisuals() async throws {
        let outDir: URL
        if let envDir = ProcessInfo.processInfo.environment["HOLM_ITEM149_QA_OUT_DIR"],
           !envDir.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            outDir = URL(fileURLWithPath: envDir, isDirectory: true)
        } else {
            outDir = FileManager.default.temporaryDirectory
                .appendingPathComponent("holm-item149-qa-2x-\(UUID().uuidString)", isDirectory: true)
        }
        try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)

        let (dbDir, dbPath) = try Self.makeTempDbPath(tag: "qa2x")
        defer { try? FileManager.default.removeItem(at: dbDir) }

        let liveClient = try LiveHolmEngineClient(dbPath: dbPath)
        _ = try await liveClient.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: liveClient)

        let nowMs: Int64 = 1_765_300_000_000

        // Scenario 1: Approval Card (canonical Rust wire keys: `kind`, `sections[].title`, `schema_version`, `island_id`)
        let approvalPayload = """
        {
          "schema_version": 1,
          "kind": "approval",
          "title": "Approve Release Package v1.1.0",
          "summary": "All automated checks passed locally. Confirm rollout strategy before building the signed disk image.",
          "island_id": "caffeine_tracker",
          "sections": [
            {
              "title": "Verification Summary",
              "items": [
                {"label": "Core Engine Tests", "value": "875 passed", "tone": "positive"},
                {"label": "Network Dependencies", "value": "Zero external calls", "tone": "positive"},
                {"label": "Signed Archive Size", "value": "24.8 MB", "tone": "neutral"},
                {"label": "Pending Tag Push", "value": "Waiting for approval", "tone": "warning"}
              ]
            },
            {
              "title": "Target Artifact",
              "items": [
                {"label": "Version", "value": "1.1.0 (Build 8)", "tone": "neutral"},
                {"label": "Target Platform", "value": "macOS Apple Silicon", "tone": "neutral"}
              ]
            }
          ],
          "fields": [
            {
              "id": "rollout_mode",
              "label": "Rollout Channel",
              "field_type": "enum",
              "required": true,
              "default_value": "canary",
              "placeholder": null,
              "options": [
                {"value": "canary", "label": "Canary (10%)"},
                {"value": "staged", "label": "Staged (50%)"},
                {"value": "full", "label": "Full Release"}
              ],
              "min": null,
              "max": null
            }
          ],
          "actions": [
            {"id": "reject", "label": "Reject", "style": "destructive"},
            {"id": "approve", "label": "Approve", "style": "primary"}
          ],
          "allow_comment": true,
          "degraded_components": []
        }
        """

        // Scenario 2: Parameter Form (all 5 field types)
        let paramFormPayload = """
        {
          "schema_version": 1,
          "kind": "form",
          "title": "Configure Daily Coffee Budget",
          "summary": "Review and adjust the daily caffeine intake guardrails before updating your personal tracker.",
          "island_id": "caffeine_tracker",
          "sections": [],
          "fields": [
            {
              "id": "label",
              "label": "Plan Name",
              "field_type": "text",
              "required": true,
              "default_value": "Weekday Focus Plan",
              "placeholder": "e.g. Weekday Focus Plan",
              "options": [],
              "min": null,
              "max": null
            },
            {
              "id": "daily_limit_mg",
              "label": "Daily Limit (mg)",
              "field_type": "number",
              "required": true,
              "default_value": 240,
              "placeholder": "240",
              "options": [],
              "min": 50,
              "max": 600
            },
            {
              "id": "cutoff_window",
              "label": "Afternoon Cutoff",
              "field_type": "enum",
              "required": true,
              "default_value": "14_00",
              "placeholder": null,
              "options": [
                {"value": "12_00", "label": "12:00 PM"},
                {"value": "14_00", "label": "2:00 PM"},
                {"value": "16_00", "label": "4:00 PM"},
                {"value": "18_00", "label": "6:00 PM"}
              ],
              "min": null,
              "max": null
            },
            {
              "id": "gentle_alert",
              "label": "Notify when reaching 80% of daily limit",
              "field_type": "bool",
              "required": false,
              "default_value": true,
              "placeholder": null,
              "options": [],
              "min": null,
              "max": null
            },
            {
              "id": "notes",
              "label": "Personal Reminder",
              "field_type": "multiline",
              "required": false,
              "default_value": "Switch to decaf or green tea after lunch.",
              "placeholder": "Add optional note",
              "options": [],
              "min": null,
              "max": null
            }
          ],
          "actions": [
            {"id": "save", "label": "Apply Plan", "style": "primary"}
          ],
          "allow_comment": false,
          "degraded_components": []
        }
        """

        // Scenario 3: Lowered A2UI Panel (`kind: "a2ui_panel"`, `sections[].title`, degraded Video chip)
        let a2uiPanelPayload = """
        {
          "schema_version": 1,
          "kind": "a2ui_panel",
          "title": "Sprint Triage Decision",
          "summary": "Lowered from an assistant card with structured release metrics and interactive confirmation.",
          "island_id": null,
          "sections": [
            {
              "title": "Candidate Scope",
              "items": [
                {"label": "Open High-Priority Items", "value": "3 items", "tone": "warning"},
                {"label": "Regression Suite", "value": "100% green", "tone": "positive"},
                {"label": "Local Storage Footprint", "value": "4.2 MB", "tone": "neutral"}
              ]
            }
          ],
          "fields": [
            {
              "id": "lane",
              "label": "Target Milestone",
              "field_type": "enum",
              "required": true,
              "default_value": "next_minor",
              "placeholder": null,
              "options": [
                {"value": "hotfix", "label": "Hotfix"},
                {"value": "next_minor", "label": "v1.1.0"},
                {"value": "backlog", "label": "Next Cycle"}
              ],
              "min": null,
              "max": null
            },
            {
              "id": "confidence",
              "label": "Readiness Score",
              "field_type": "number",
              "required": true,
              "default_value": 92,
              "placeholder": null,
              "options": [],
              "min": 0,
              "max": 100
            }
          ],
          "actions": [
            {"id": "defer", "label": "Defer", "style": "secondary"},
            {"id": "ship", "label": "Confirm Scope", "style": "primary"}
          ],
          "allow_comment": true,
          "degraded_components": ["Video"]
        }
        """

        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "qa_01_approval",
            clientName: "claude-code",
            panelKind: "approval",
            title: "Approve Release Package v1.1.0",
            summary: "All automated checks passed locally.",
            islandId: "caffeine_tracker",
            payloadJson: approvalPayload,
            createdAtMs: nowMs,
            expiresAtMs: nowMs + 165_000
        )
        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "qa_02_param_form",
            clientName: "codex",
            panelKind: "form",
            title: "Configure Daily Coffee Budget",
            summary: "Review and adjust the daily caffeine intake guardrails.",
            islandId: "caffeine_tracker",
            payloadJson: paramFormPayload,
            createdAtMs: nowMs + 100,
            expiresAtMs: nowMs + 118_000
        )
        try Self.insertPendingPanelRowRaw(
            dbPath: dbPath,
            requestId: "qa_03_a2ui_panel",
            clientName: "cursor",
            panelKind: "a2ui_panel",
            title: "Sprint Triage Decision",
            summary: "Lowered from an assistant card.",
            islandId: nil,
            payloadJson: a2uiPanelPayload,
            createdAtMs: nowMs + 200,
            expiresAtMs: nowMs + 135_000
        )

        let allPending = try await service.listPendingMcpPanelRequests(nowMs: nowMs)
        #expect(allPending.count == 3)

        let scenarios: [(lightName: String, darkName: String, expectedKind: String, expectedSectionTitle: String?, records: [McpPanelRequestRecord], height: CGFloat)] = [
            ("01-approval-light.png", "02-approval-dark.png", "approval", "Verification Summary", [allPending[0], allPending[1]], 670),
            ("03-param-form-light.png", "04-param-form-dark.png", "form", nil, [allPending[1]], 620),
            ("05-a2ui-panel-light.png", "06-a2ui-panel-dark.png", "a2ui_panel", "Candidate Scope", [allPending[2]], 620),
        ]

        for scenario in scenarios {
            let coord = McpDecisionPanelCoordinator(
                engineService: service,
                pollInterval: 10.0,
                nowMsProvider: { nowMs }
            )
            coord.loadSnapshotForDisplay(scenario.records, nowMs: nowMs)
            #expect(coord.activePayload?.panelKind == scenario.expectedKind)
            if let expectedTitle = scenario.expectedSectionTitle {
                #expect(coord.activePayload?.sections.first?.title == expectedTitle)
            }

            let lightView = McpDecisionPanelView(coordinator: coord, isEnglish: true)
                .frame(width: 540, height: scenario.height)
            let lightData = try Self.renderOffscreen2xPng(
                lightView,
                width: 540,
                height: scenario.height,
                appearance: .aqua,
                colorScheme: .light
            )
            let lightUrl = outDir.appendingPathComponent(scenario.lightName)
            try lightData.write(to: lightUrl, options: .atomic)
            #expect(lightData.count > 10_000)
            #expect(Self.pngPixelWidth(lightData) == 1080)

            let darkView = McpDecisionPanelView(coordinator: coord, isEnglish: true)
                .frame(width: 540, height: scenario.height)
            let darkData = try Self.renderOffscreen2xPng(
                darkView,
                width: 540,
                height: scenario.height,
                appearance: .darkAqua,
                colorScheme: .dark
            )
            let darkUrl = outDir.appendingPathComponent(scenario.darkName)
            try darkData.write(to: darkUrl, options: .atomic)
            #expect(darkData.count > 10_000)
            #expect(Self.pngPixelWidth(darkData) == 1080)
        }
    }

    @Test("v1.2.0 McpPanelSection decodes code_diff, log_stream, json_tree without items and keeps unique stable ids")
    func devPrimitiveSectionsDecodeAndKeepLegacyKvCompatible() throws {
        let json = """
        {
          "schema_version": 1,
          "kind": "approval",
          "title": "Approve v1.2.0 Release",
          "summary": "Review patch diff, check logs, and confirm payload.",
          "sections": [
            {
              "title": "Gate Summary",
              "items": [{ "label": "Suite", "value": "100% green", "tone": "positive" }]
            },
            {
              "title": "IR Patch",
              "kind": "code_diff",
              "code_diff": {
                "file_path": "crates/holm-ir/src/ir.rs",
                "language": "rust",
                "diff_text": "@@ -1,2 +1,3 @@\\n pub const IR_VERSION_V1_0: &str = \\"1.0\\";\\n+pub const IR_VERSION_V1_1: &str = \\"1.1\\";"
              }
            },
            {
              "title": "Gate Log",
              "kind": "log_stream",
              "log_stream": {
                "raw_log": "14:20:01 [OK] All 41 primitives validated"
              }
            },
            {
              "title": "Decision Payload",
              "kind": "json_tree",
              "json_tree": {
                "json_text": "{\\"channel\\":\\"canary\\",\\"rollout_pct\\":10}",
                "initial_expand_depth": 2
              }
            }
          ],
          "fields": [],
          "actions": [{ "id": "approve", "label": "Approve", "style": "primary" }]
        }
        """
        let payload = try JSONDecoder().decode(McpPanelPayload.self, from: Data(json.utf8))
        #expect(payload.sections.count == 4)
        #expect(payload.sections[0].kind == nil)
        #expect(payload.sections[0].items.count == 1)
        #expect(payload.sections[1].kind == "code_diff")
        #expect(payload.sections[1].items.isEmpty)
        #expect(payload.sections[1].codeDiff?.filePath == "crates/holm-ir/src/ir.rs")
        #expect(payload.sections[2].kind == "log_stream")
        #expect(payload.sections[2].logStream?.rawLog?.contains("41 primitives") == true)
        #expect(payload.sections[3].kind == "json_tree")
        #expect(payload.sections[3].jsonTree?.initialExpandDepth == 2)
        // Ensure zero ForEach ID collisions even when items is empty across multiple sections
        let uniqueIds = Set(payload.sections.map(\.id))
        #expect(uniqueIds.count == 4)
    }

    @MainActor
    private static func renderOffscreen2xPng<V: View>(
        _ view: V,
        width: CGFloat,
        height: CGFloat,
        appearance: NSAppearance.Name,
        colorScheme: ColorScheme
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
        pumpRunLoop(0.25)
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
}

#if os(macOS)
/// Background non-blocking newline-delimited reader for child process stdout pipes.
private final class AsyncLineReader: @unchecked Sendable {
    private let lock = NSLock()
    private var lines: [String] = []
    private var eof = false

    init(handle: FileHandle) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            var buffer = Data()
            while true {
                let chunk = handle.availableData
                if chunk.isEmpty {
                    break
                }
                buffer.append(chunk)
                while let nlIndex = buffer.firstIndex(of: 0x0A) {
                    let lineData = buffer[..<nlIndex]
                    buffer.removeSubrange(...nlIndex)
                    let line = String(decoding: lineData, as: UTF8.self)
                        .trimmingCharacters(in: .whitespacesAndNewlines)
                    if !line.isEmpty, let self {
                        self.lock.lock()
                        self.lines.append(line)
                        self.lock.unlock()
                    }
                }
            }
            if let self {
                self.lock.lock()
                self.eof = true
                self.lock.unlock()
            }
        }
    }

    private func popNext() -> (line: String?, eof: Bool) {
        lock.withLock {
            if !lines.isEmpty {
                return (lines.removeFirst(), false)
            }
            return (nil, eof)
        }
    }

    func nextLine(timeoutSeconds: TimeInterval) async throws -> String {
        let deadline = Date().addingTimeInterval(timeoutSeconds)
        while Date() < deadline {
            let state = popNext()
            if let line = state.line {
                return line
            }
            if state.eof {
                throw HolmEngineError.coreFailure("Subprocess stdout closed before emitting expected JSON-RPC line")
            }
            try await Task.sleep(nanoseconds: 25_000_000)
        }
        throw HolmEngineError.coreFailure("Timed out waiting for subprocess stdout JSON-RPC line")
    }
}
#endif

private final class LockedClock: @unchecked Sendable {
    private let lock = NSLock()
    private var _nowMs: Int64

    init(nowMs: Int64) {
        self._nowMs = nowMs
    }

    var nowMs: Int64 {
        get {
            lock.lock()
            defer { lock.unlock() }
            return _nowMs
        }
        set {
            lock.lock()
            _nowMs = newValue
            lock.unlock()
        }
    }
}
