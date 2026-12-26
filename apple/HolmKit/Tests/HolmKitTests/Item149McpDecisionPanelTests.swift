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

    // MARK: - 1. Dynamic Swift Dispatch (A6)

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
          "panel_kind": "approval",
          "title": "Confirm Tag",
          "summary": "Verify dispatch",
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
            responseJson: #"{"action_id":"approve","values":{}}"#,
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

    // MARK: - 2. Coordinator E2E Round-Trip (Submit, Validation, Destructive Bypass, Cancel, Queue, Auto-Dismiss)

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
          "panel_kind": "form",
          "title": "Release Parameters",
          "summary": "Confirm rollout parameters before tagging.",
          "sections": [],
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
          "panel_kind": "approval",
          "title": "Second Queued Request",
          "summary": "Pending behind first request.",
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
            panelKind: "approval",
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
        #expect(respJson.contains("\"percent\":25"))
        #expect(respJson.contains("\"reason\":\"Ship v1.1.0\""))
        #expect(respJson.contains("\"comment\":\"Looks solid\""))

        // Queue advances automatically to req_q2; cancel it.
        #expect(coordinator.activeRequest?.requestId == "req_q2")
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
            panelKind: "approval",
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

    // MARK: - 3. Anti-Self-Wake Watermark Invariance (A1 + A6 + A7)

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
        let payloadJson = #"{"panel_kind":"approval","title":"Ping","summary":"","sections":[],"fields":[],"actions":[{"id":"ok","label":"OK","style":"primary"}],"allow_comment":false,"degraded_components":[]}"#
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
            responseJson: #"{"action_id":"ok","values":{}}"#,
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

    // MARK: - 4. Real-Engine 2x Offscreen Visual Captures (A7)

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

        // Scenario 1: Approval Card (with 2 queued requests to show 1 / 2 stepper + Open Island + tones)
        let approvalPayload = """
        {
          "panel_kind": "approval",
          "title": "Approve Release Package v1.1.0",
          "summary": "All automated checks passed locally. Confirm rollout strategy before building the signed disk image.",
          "sections": [
            {
              "heading": "Verification Summary",
              "items": [
                {"label": "Core Engine Tests", "value": "892 passed", "tone": "positive"},
                {"label": "Network Dependencies", "value": "Zero external calls", "tone": "positive"},
                {"label": "Signed Archive Size", "value": "24.8 MB", "tone": "neutral"},
                {"label": "Pending Tag Push", "value": "Waiting for approval", "tone": "warning"}
              ]
            },
            {
              "heading": "Target Artifact",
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

        // Scenario 2: Parameter Form (all 5 field types: text, number, bool, enum segmented + pills, multiline)
        let paramFormPayload = """
        {
          "panel_kind": "form",
          "title": "Configure Daily Coffee Budget",
          "summary": "Review and adjust the daily caffeine intake guardrails before updating your personal tracker.",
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

        // Scenario 3: Lowered A2UI Panel (sections + choice + number slider + degraded media chip)
        let a2uiPanelPayload = """
        {
          "panel_kind": "a2ui_panel",
          "title": "Sprint Triage Decision",
          "summary": "Lowered from an assistant card with structured release metrics and interactive confirmation.",
          "sections": [
            {
              "heading": "Candidate Scope",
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

        // Insert real rows into SQLite and read them back via LiveHolmEngineClient -> HolmEngineService!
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

        let scenarios: [(lightName: String, darkName: String, records: [McpPanelRequestRecord], height: CGFloat)] = [
            ("01-approval-light.png", "02-approval-dark.png", [allPending[0], allPending[1]], 670),
            ("03-param-form-light.png", "04-param-form-dark.png", [allPending[1]], 620),
            ("05-a2ui-panel-light.png", "06-a2ui-panel-dark.png", [allPending[2]], 620),
        ]

        for scenario in scenarios {
            let coord = McpDecisionPanelCoordinator(
                engineService: service,
                pollInterval: 10.0,
                nowMsProvider: { nowMs }
            )
            coord.loadSnapshotForDisplay(scenario.records, nowMs: nowMs)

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
        // PNG IHDR width is big-endian UInt32 at byte offset 16..20.
        let b0 = Int(data[16]) << 24
        let b1 = Int(data[17]) << 16
        let b2 = Int(data[18]) << 8
        let b3 = Int(data[19])
        return b0 | b1 | b2 | b3
    }
    #endif
}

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
