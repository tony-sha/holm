import AppKit
import SwiftUI
import XCTest

@testable import HolmKit

/// Generates deterministic bitmap evidence for the semantic agent progress UI.
///
/// This drives the **real** `AgentTalkController` + `HolmAgentSession` event pipeline with
/// scripted transports/engines (no database, no network — so the user's real
/// `~/Library/Application Support/Holm/holm.sqlite` is never touched) and renders the
/// production `AgentTalkBarView.processCard` through SwiftUI `ImageRenderer`. The card is
/// rendered in isolation because the full talk bar's AppKit-backed `TextField` does not
/// rasterize faithfully in a headless test host; the process card is the feature under test
/// and contains only pure-SwiftUI controls (including the custom `SemanticProgressSpinner`).
/// PNGs are written to `evidence/v100-progress-semantics/shots/` only when
/// `HOLM_WRITE_PROGRESS_SHOTS=1` is set, so a normal `swift test` stays fast and artifact-free.
///
/// Note: launching the raw `HolmMacApp` binary with `HOME=<temp>` does NOT isolate the DB on
/// this host — Foundation resolves Application Support from the account database and ignores
/// the overridden `HOME` — so a real-binary launch would open the user's real database and is
/// intentionally avoided. These in-process captures are the safe, deterministic equivalent.
@MainActor
final class AgentProgressScreenshotTests: XCTestCase {

    private func setLanguage(_ code: String) {
        UserDefaults.standard.set(code, forKey: AppLanguage.userDefaultsKey)
    }

    private func waitFor(_ timeout: TimeInterval = 8, _ condition: () -> Bool) async {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return }
            try? await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertTrue(condition(), "timed out waiting for screenshot scenario state")
    }

    // MARK: - Scenario builders

    private func makeController(
        responses: [AgentChatResponse],
        handler: @escaping @Sendable (AgentToolContextModel, String, String, Int) async throws -> AgentToolOutputModel
    ) -> AgentTalkController {
        let transport = MockAgentTransport(responses: responses)
        let engine = ScriptedToolEngine(toolHandler: handler)
        let session = HolmAgentSession(engine: engine, transport: transport)
        return AgentTalkController(session: session, engine: engine)
    }

    private nonisolated static func readPayload(_ name: String) -> String {
        switch name {
        case "get_island_schema":
            return #"{"ok":true,"island_name":"极简日常记账","schema":{"entities":[{"key":"transaction","label":"记录"}]}}"#
        case "query_records":
            return #"{"ok":true,"island_name":"极简日常记账","count":3,"records":[{"id":"r1"},{"id":"r2"},{"id":"r3"}]}"#
        case "aggregate_records":
            return #"{"ok":true,"island_name":"极简日常记账","metric":"sum","value":1286.5,"count":3}"#
        case "patch_island":
            return #"{"ok":true,"preview":{"title":"极简日常记账"},"patch":{"title":"极简日常记账"}}"#
        default:
            return #"{"ok":true}"#
        }
    }

    private func multiStepResponses() -> [AgentChatResponse] {
        [
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "s1", name: "get_island_schema",
                              argsJson: #"{"island_id":"daily_ledger"}"#)
            ]),
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "s2", name: "query_records",
                              argsJson: #"{"island_id":"daily_ledger","entity":"transaction","limit":10}"#)
            ]),
            AgentChatResponse(text: "", toolCalls: [
                AgentToolCall(id: "s3", name: "aggregate_records",
                              argsJson: #"{"island_id":"daily_ledger","entity":"transaction","metric":"sum"}"#)
            ]),
            AgentChatResponse(text: "已经整理好了。"),
        ]
    }

    // MARK: - Rendering

    private func pngCard(_ bar: AgentTalkBarView, width: CGFloat = 430, scale: CGFloat = 2) -> Data? {
        // Render the real process card in isolation. The full talk bar's AppKit-backed
        // TextField / indeterminate ProgressView do not rasterize faithfully under
        // ImageRenderer in a headless test host, whereas the card (the feature under test)
        // renders pixel-accurately.
        let canvas = bar.processCard
            .frame(width: width, alignment: .leading)
            .padding(14)
            .background(Color(red: 0.955, green: 0.955, blue: 0.972))
            .environment(\.colorScheme, .light)
        let renderer = ImageRenderer(content: canvas)
        renderer.scale = scale
        guard let image = renderer.nsImage else {
            XCTFail("ImageRenderer returned nil NSImage")
            return nil
        }
        guard let tiff = image.tiffRepresentation,
              let bitmap = NSBitmapImageRep(data: tiff),
              let png = bitmap.representation(using: .png, properties: [:]) else {
            XCTFail("PNG encoding failed")
            return nil
        }
        return png
    }

    private func writeShot(_ name: String, _ data: Data?, directory: URL) {
        guard let data else { return }
        let url = directory.appendingPathComponent(name)
        do {
            try data.write(to: url, options: .atomic)
            print("SHOT_WRITTEN \(url.path) (\(data.count) bytes)")
        } catch {
            XCTFail("failed writing \(name): \(error)")
        }
    }

    private func evidenceDirectory() -> URL {
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<8 {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("Package.swift").path) {
                let repoRoot = dir.deletingLastPathComponent()
                return repoRoot.appendingPathComponent("evidence/v100-progress-semantics/shots",
                                                       isDirectory: true)
            }
            dir = dir.deletingLastPathComponent()
        }
        return URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("evidence/v100-progress-semantics/shots", isDirectory: true)
    }

    // MARK: - Generator

    func testGenerateProgressSemanticsShots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_PROGRESS_SHOTS"] == "1" else {
            // Normal `swift test` run: generation is opt-in to avoid artifact writes.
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

        // MARK: Chinese — running (aggregate in flight)
        setLanguage("zh-Hans")
        do {
            let controller = makeController(
                responses: [
                    AgentChatResponse(text: "", toolCalls: [
                        AgentToolCall(id: "run1", name: "aggregate_records", argsJson: "{}")
                    ]),
                    AgentChatResponse(text: "汇总完成。"),
                ]
            ) { _, name, _, _ in
                try? await Task.sleep(for: .seconds(30))
                return AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read,
                                            payloadJson: #"{"ok":true}"#)
            }
            controller.submit(islandId: nil, explicitPrompt: "算一下本月汇总")
            await waitFor { controller.steps.contains { $0.phase == .running } }

            let view = AgentTalkBarView(controller: controller, islandId: nil, islandName: nil)
            writeShot("zh-01-running.png", pngCard(view), directory: directory)

            controller.stop()
        }

        // MARK: Chinese — multi-step success, collapsed
        do {
            let controller = makeController(responses: multiStepResponses()) { _, name, _, _ in
                AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read,
                                     payloadJson: Self.readPayload(name))
            }
            controller.submit(islandId: "daily_ledger", explicitPrompt: "看看小岛结构和最近记录，再算个汇总")
            await waitFor { !controller.isRunning }
            XCTAssertEqual(controller.steps.count, 3)

            controller.isStepsExpanded = false
            let collapsed = AgentTalkBarView(controller: controller, islandId: "daily_ledger",
                                            islandName: "极简日常记账")
            writeShot("zh-02-success-collapsed.png", pngCard(collapsed), directory: directory)

            // Expanded list (all semantic per-step copy visible).
            controller.isStepsExpanded = true
            let expanded = AgentTalkBarView(controller: controller, islandId: "daily_ledger",
                                           islandName: "极简日常记账")
            writeShot("zh-03-success-expanded.png", pngCard(expanded), directory: directory)

            // Deep detail on the first step: params + raw tool name.
            let firstID = try XCTUnwrap(controller.steps.first?.id)
            let detailed = AgentTalkBarView(controller: controller, islandId: "daily_ledger",
                                           islandName: "极简日常记账",
                                           initiallyExpandedStepIDs: [firstID])
            writeShot("zh-04-success-detail.png", pngCard(detailed), directory: directory)
        }

        // MARK: Chinese — failure with preserved error, expanded
        do {
            let controller = makeController(
                responses: [
                    AgentChatResponse(text: "", toolCalls: [
                        AgentToolCall(id: "fail1", name: "query_records", argsJson: "{}")
                    ]),
                    AgentChatResponse(text: "稍后再试。"),
                ]
            ) { _, name, _, _ in
                AgentToolOutputModel(
                    ok: false, toolName: name, sideEffect: .read,
                    payloadJson: #"{"ok":false,"error":"模拟引擎故障：连接被拒绝（ECONNREFUSED 127.0.0.1:3425）"}"#,
                    errorCode: "BOOM"
                )
            }
            controller.submit(islandId: nil, explicitPrompt: "查一下最近记录")
            await waitFor { !controller.isRunning }
            controller.isStepsExpanded = true
            let view = AgentTalkBarView(controller: controller, islandId: nil, islandName: nil)
            writeShot("zh-05-failed-error.png", pngCard(view), directory: directory)
        }

        // MARK: Chinese — cancelled
        do {
            let controller = makeController(
                responses: [
                    AgentChatResponse(text: "", toolCalls: [
                        AgentToolCall(id: "cancel1", name: "query_records", argsJson: "{}")
                    ]),
                    AgentChatResponse(text: "done"),
                ]
            ) { _, name, _, _ in
                try? await Task.sleep(for: .seconds(30))
                return AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read,
                                            payloadJson: #"{"ok":true}"#)
            }
            controller.submit(islandId: nil, explicitPrompt: "慢慢查")
            await waitFor { controller.steps.contains { $0.phase == .running } }
            controller.stop()
            await waitFor { controller.steps.first?.phase == .cancelled }
            controller.isStepsExpanded = true
            let view = AgentTalkBarView(controller: controller, islandId: nil, islandName: nil)
            writeShot("zh-06-cancelled.png", pngCard(view), directory: directory)
        }

        // MARK: Chinese — unknown tool safe fallback (raw name only in detail)
        do {
            let unknownName = "frobnicate_recent_widgets"
            let controller = makeController(
                responses: [
                    AgentChatResponse(text: "", toolCalls: [
                        AgentToolCall(id: "unk1", name: unknownName, argsJson: #"{"widget_id":"w-9"}"#)
                    ]),
                    AgentChatResponse(text: "好了。"),
                ]
            ) { _, name, _, _ in
                AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read,
                                     payloadJson: #"{"ok":true,"widgets":[]}"#)
            }
            controller.submit(islandId: nil, explicitPrompt: "顺便处理一下小组件")
            await waitFor { !controller.isRunning }
            controller.isStepsExpanded = true
            let id = try XCTUnwrap(controller.steps.first?.id)
            let view = AgentTalkBarView(controller: controller, islandId: nil, islandName: nil,
                                        initiallyExpandedStepIDs: [id])
            writeShot("zh-07-unknown-tool.png", pngCard(view), directory: directory)
        }

        // MARK: English — running / success / failure
        setLanguage("en")

        do {
            let controller = makeController(
                responses: [
                    AgentChatResponse(text: "", toolCalls: [
                        AgentToolCall(id: "enrun1", name: "aggregate_records", argsJson: "{}")
                    ]),
                    AgentChatResponse(text: "Done."),
                ]
            ) { _, name, _, _ in
                try? await Task.sleep(for: .seconds(30))
                return AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read,
                                            payloadJson: #"{"ok":true}"#)
            }
            controller.submit(islandId: nil, explicitPrompt: "sum it up")
            await waitFor { controller.steps.contains { $0.phase == .running } }
            let view = AgentTalkBarView(controller: controller, islandId: nil, islandName: nil)
            writeShot("en-01-running.png", pngCard(view), directory: directory)
            controller.stop()
        }

        do {
            let controller = makeController(responses: multiStepResponses()) { _, name, _, _ in
                AgentToolOutputModel(ok: true, toolName: name, sideEffect: .read,
                                     payloadJson: Self.readPayload(name))
            }
            controller.submit(islandId: "daily_ledger", explicitPrompt: "inspect the island and summarize")
            await waitFor { !controller.isRunning }
            controller.isStepsExpanded = true
            let view = AgentTalkBarView(controller: controller, islandId: "daily_ledger",
                                        islandName: "极简日常记账")
            writeShot("en-02-success-expanded.png", pngCard(view), directory: directory)
        }

        do {
            let controller = makeController(
                responses: [
                    AgentChatResponse(text: "", toolCalls: [
                        AgentToolCall(id: "enfail1", name: "query_records", argsJson: "{}")
                    ]),
                    AgentChatResponse(text: "Try again later."),
                ]
            ) { _, name, _, _ in
                AgentToolOutputModel(
                    ok: false, toolName: name, sideEffect: .read,
                    payloadJson: #"{"ok":false,"error":"Engine failure: connection refused (ECONNREFUSED 127.0.0.1:3425)"}"#,
                    errorCode: "BOOM"
                )
            }
            controller.submit(islandId: nil, explicitPrompt: "check records")
            await waitFor { !controller.isRunning }
            controller.isStepsExpanded = true
            let view = AgentTalkBarView(controller: controller, islandId: nil, islandName: nil)
            writeShot("en-03-failed-error.png", pngCard(view), directory: directory)
        }

        print("SHOTS_DONE \(directory.path)")
    }
}
