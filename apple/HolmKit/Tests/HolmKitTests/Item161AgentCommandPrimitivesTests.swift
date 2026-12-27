import AppKit
import Foundation
import SwiftUI
import Testing
@testable import HolmKit

#if os(macOS)

@Suite("Item161 — Universal Command Primitives & Unified MCP Feedback", .serialized)
@MainActor
struct Item161AgentCommandPrimitivesTests {
    private func qaOutputDir() -> URL {
        let env = ProcessInfo.processInfo.environment["HOLM_ITEM161_QA_OUT_DIR"]
        let url: URL
        if let env, !env.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            url = URL(fileURLWithPath: env, isDirectory: true)
        } else {
            url = FileManager.default.temporaryDirectory
                .appendingPathComponent("holm-item161-qa-\(ProcessInfo.processInfo.processIdentifier)", isDirectory: true)
        }
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    private func writeSampleImage(to url: URL, primary: NSColor, accent: NSColor, label: String) throws {
        let size = NSSize(width: 720, height: 400)
        let img = NSImage(size: size)
        img.lockFocus()
        primary.setFill()
        NSBezierPath(rect: NSRect(origin: .zero, size: size)).fill()

        // Crisp fake card layout inside the image so visual pins look realistic
        NSColor.white.withAlphaComponent(0.92).setFill()
        NSBezierPath(roundedRect: NSRect(x: 42, y: 40, width: 636, height: 320), xRadius: 18, yRadius: 18).fill()

        accent.setFill()
        NSBezierPath(roundedRect: NSRect(x: 72, y: 274, width: 240, height: 44), xRadius: 10, yRadius: 10).fill()

        NSColor(calibratedWhite: 0.90, alpha: 1.0).setFill()
        for row in 0..<3 {
            let y = 196 - CGFloat(row) * 58
            NSBezierPath(roundedRect: NSRect(x: 72, y: y, width: 576, height: 42), xRadius: 8, yRadius: 8).fill()
        }

        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 22, weight: .semibold),
            .foregroundColor: NSColor.white,
        ]
        NSString(string: label).draw(at: NSPoint(x: 92, y: 282), withAttributes: attrs)
        img.unlockFocus()

        guard let tiff = img.tiffRepresentation,
              let rep = NSBitmapImageRep(data: tiff),
              let png = rep.representation(using: .png, properties: [:]) else {
            throw NSError(domain: "Item161", code: 1)
        }
        try png.write(to: url)
    }

    private func renderPng<V: View>(_ view: V, width: CGFloat, height: CGFloat, dark: Bool, to url: URL) throws {
        let wrapped = view
            .padding(18)
            .frame(width: width + 36, height: height + 36, alignment: .top)
            .background(dark ? Color(red: 0.067, green: 0.082, blue: 0.075) : Color(red: 0.965, green: 0.969, blue: 0.949))
            .environment(\.colorScheme, dark ? .dark : .light)

        // Render via real NSWindow + NSHostingView so AppKit ScrollView & TextField render authentically at 2x Retina.
        let backingSize = NSSize(width: width + 36, height: height + 36)
        let hosting = NSHostingView(rootView: wrapped)
        hosting.frame = NSRect(origin: .zero, size: backingSize)
        hosting.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)

        let window = NSWindow(
            contentRect: NSRect(origin: .zero, size: backingSize),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
        window.contentView = hosting
        window.layoutIfNeeded()
        hosting.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.08))

        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(backingSize.width * 2),
            pixelsHigh: Int(backingSize.height * 2),
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .calibratedRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ) else {
            throw NSError(domain: "Item161", code: 2)
        }
        rep.size = backingSize
        hosting.cacheDisplay(in: hosting.bounds, to: rep)
        guard let png = rep.representation(using: .png, properties: [:]) else {
            throw NSError(domain: "Item161", code: 3)
        }
        try png.write(to: url)
        #expect(png.count > 2_000)
    }

    // MARK: - 1. Safe Local Image Loader Security Negative Tests

    @Test func safeLocalImageLoader_blocksTraversalSchemesAndOutsideDirs() throws {
        let tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item161-sec-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let goodPng = tempRoot.appendingPathComponent("valid.png")
        try writeSampleImage(to: goodPng, primary: .systemTeal, accent: .darkGray, label: "OK")
        let badTxt = tempRoot.appendingPathComponent("notes.txt")
        try Data("hello".utf8).write(to: badTxt)

        let allowed = [tempRoot]
        #expect(HolmSafeLocalImageLoader.validatedFileURL(for: goodPng.path, allowedRoots: allowed) != nil)
        #expect(HolmSafeLocalImageLoader.validatedFileURL(for: badTxt.path, allowedRoots: allowed) == nil)
        #expect(HolmSafeLocalImageLoader.validatedFileURL(for: tempRoot.path + "/../escape.png", allowedRoots: allowed) == nil)
        #expect(HolmSafeLocalImageLoader.validatedFileURL(for: "https://example.com/a.png", allowedRoots: allowed) == nil)
        #expect(HolmSafeLocalImageLoader.validatedFileURL(for: "file://" + goodPng.path, allowedRoots: allowed) == nil)
        #expect(HolmSafeLocalImageLoader.validatedFileURL(for: "data:image/png;base64,AAA=", allowedRoots: allowed) == nil)
        #expect(HolmSafeLocalImageLoader.validatedFileURL(for: "/etc/hosts.png", allowedRoots: allowed) == nil)

        // Symlink escaping allowed root must be rejected
        let outsidePng = FileManager.default.temporaryDirectory.appendingPathComponent("holm-outside-\(UUID().uuidString).png")
        try writeSampleImage(to: outsidePng, primary: .red, accent: .black, label: "OUT")
        defer { try? FileManager.default.removeItem(at: outsidePng) }
        let symlink = tempRoot.appendingPathComponent("escape_link.png")
        try FileManager.default.createSymbolicLink(at: symlink, withDestinationURL: outsidePng)
        #expect(HolmSafeLocalImageLoader.validatedFileURL(for: symlink.path, allowedRoots: allowed) == nil)
    }

    // MARK: - 2. Real HolmEngine IR v1.2 Island Round-Trip

    @Test func engine_createsAndRendersIRv12CommandPrimitives() async throws {
        guard let holmBin = findHolmCliBinary() else {
            Issue.record("holm CLI binary not found")
            return
        }
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item161-engine-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let dbPath = dir.appendingPathComponent("test.sqlite").path
        let client = try LiveHolmEngineClient(dbPath: dbPath)
        let nowMs: Int64 = 1_735_300_000_000
        let sampleImg = dir.appendingPathComponent("shot.png")
        try writeSampleImage(to: sampleImg, primary: NSColor(calibratedRed: 0.08, green: 0.35, blue: 0.30, alpha: 1), accent: NSColor(calibratedRed: 0.08, green: 0.35, blue: 0.30, alpha: 1), label: "IR 1.2 Shot")

        let irDict: [String: Any] = [
            "ir_version": "1.2",
            "meta": [
                "island_id": "agent_cmd_center",
                "name": "Agent Command Center",
                "icon": "sparkles",
                "accent": "pine",
            ],
            "schema": ["entities": [:]],
            "views": [
                "home": [
                    "id": "home_page",
                    "type": "page",
                    "title": "Command Center",
                    "children": [
                        [
                            "id": "ac_1",
                            "type": "artifact_canvas",
                            "title": "Visual Proof",
                            "mode": "single",
                            "items": [[
                                "id": "shot_1",
                                "label": "Main Layout",
                                "local_image_path": sampleImg.path,
                            ]],
                            "checks": [[
                                "id": "chk_aa",
                                "label": "Contrast AA",
                                "status": "pass",
                                "detail": "7.2:1",
                            ]],
                        ],
                        [
                            "id": "ng_1",
                            "type": "node_graph",
                            "title": "System Map",
                            "layout": "dag",
                            "direction": "lr",
                            "selectable": true,
                            "nodes": [
                                ["id": "cli", "label": "holm-cli", "status": "healthy"],
                                ["id": "app", "label": "HolmKit", "status": "active"],
                            ],
                            "edges": [
                                ["from": "cli", "to": "app", "label": "SQLite"],
                            ],
                        ],
                        [
                            "id": "it_1",
                            "type": "interval_track",
                            "title": "Run Trace",
                            "mode": "waterfall",
                            "intervals": [
                                ["id": "s1", "label": "Validate", "start_ms": 0, "duration_ms": 120, "status": "ok"],
                                ["id": "s2", "parent_id": "s1", "label": "Render", "start_ms": 120, "duration_ms": 380, "status": "running"],
                            ],
                        ],
                    ],
                ],
            ],
        ]

        // Persist through real Rust holm mcp --allow-shape create_island
        let proc = Process()
        proc.executableURL = holmBin
        proc.arguments = ["mcp", "--db", dbPath, "--allow-shape"]
        let stdinPipe = Pipe()
        let stdoutPipe = Pipe()
        proc.standardInput = stdinPipe
        proc.standardOutput = stdoutPipe
        proc.standardError = FileHandle.nullDevice
        try proc.run()
        defer { if proc.isRunning { proc.terminate() } }

        func sendLine(_ obj: [String: Any]) throws {
            var data = try JSONSerialization.data(withJSONObject: obj)
            data.append(0x0A)
            stdinPipe.fileHandleForWriting.write(data)
        }
        try sendLine(["jsonrpc": "2.0", "id": 1, "method": "initialize", "params": ["protocolVersion": "2024-11-05", "capabilities": [:], "clientInfo": ["name": "item161-ir", "version": "1.0"]]])
        _ = readLineFromHandle(stdoutPipe.fileHandleForReading)
        try sendLine(["jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": ["name": "create_island", "arguments": ["ir": irDict, "summary": "init v1.2", "now_ms": nowMs]]])
        let createResp = readLineFromHandle(stdoutPipe.fileHandleForReading)
        let createRpc = try JSONSerialization.jsonObject(with: Data(createResp.utf8)) as? [String: Any]
        let createText = ((createRpc?["result"] as? [String: Any])?["content"] as? [[String: Any]])?.first?["text"] as? String
        let createParsed = try JSONSerialization.jsonObject(with: Data((createText ?? "{}").utf8)) as? [String: Any]
        #expect(createParsed?["island_id"] as? String == "agent_cmd_center", "create_island failed: \(createResp)")
        stdinPipe.fileHandleForWriting.closeFile()
        proc.waitUntilExit()

        let arena = try await client.loadIslandSnapshot(
            islandId: "agent_cmd_center",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: nowMs,
            tzOffsetSecs: 0
        )
        var sawCanvas = false
        var sawGraph = false
        var sawTrack = false
        for node in arena.nodes {
            switch node.kind {
            case .artifactCanvas: sawCanvas = true
            case let .nodeGraph(props):
                sawGraph = true
                #expect(props.layerCount == 2)
            case let .intervalTrack(props):
                sawTrack = true
                #expect(props.totalMs == 500)
            default: break
            }
        }
        #expect(sawCanvas && sawGraph && sawTrack)
    }

    // MARK: - 3. Real Rust holm MCP Subprocess <-> Swift McpDecisionPanelCoordinator Round-Trip

    @Test func realMcpSubprocess_roundTripsUnifiedSelectionsAndAnnotations() async throws {
        guard let holmBin = findHolmCliBinary() else {
            return
        }
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item161-mcp-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let dbPath = dir.appendingPathComponent("mcp.sqlite").path
        let sampleImg = dir.appendingPathComponent("proof.png")
        try writeSampleImage(to: sampleImg, primary: .darkGray, accent: .systemGreen, label: "MCP Proof")

        let client = try LiveHolmEngineClient(dbPath: dbPath)
        let coordinator = McpDecisionPanelCoordinator(engineService: HolmEngineService(client: client), pollInterval: 0.1)

        let proc = Process()
        proc.executableURL = holmBin
        proc.arguments = ["mcp", "--db", dbPath, "--allow-ui"]
        let stdinPipe = Pipe()
        let stdoutPipe = Pipe()
        proc.standardInput = stdinPipe
        proc.standardOutput = stdoutPipe
        proc.standardError = FileHandle.nullDevice
        try proc.run()
        defer {
            if proc.isRunning { proc.terminate() }
        }

        func sendLine(_ obj: [String: Any]) throws {
            var data = try JSONSerialization.data(withJSONObject: obj)
            data.append(0x0A)
            stdinPipe.fileHandleForWriting.write(data)
        }

        try sendLine([
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": [
                "protocolVersion": "2024-11-05",
                "capabilities": [:],
                "clientInfo": ["name": "item161-swift-test", "version": "1.0"],
            ],
        ])
        _ = readLineFromHandle(stdoutPipe.fileHandleForReading)

        try sendLine([
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": [
                "name": "request_human_decision",
                "arguments": [
                    "kind": "decision",
                    "title": "Unified Command Review",
                    "sections": [
                        [
                            "id": "qa_shot",
                            "title": "Visual QA",
                            "kind": "artifact_canvas",
                            "artifact_canvas": [
                                "mode": "single",
                                "items": [["id": "shot_main", "label": "Main", "local_image_path": sampleImg.path]],
                            ],
                        ],
                        [
                            "id": "arch_map",
                            "title": "Architecture",
                            "kind": "node_graph",
                            "node_graph": [
                                "selectable": true,
                                "nodes": [["id": "engine", "label": "Engine", "status": "healthy"]],
                                "edges": [],
                            ],
                        ],
                        [
                            "id": "trace",
                            "title": "Trace",
                            "kind": "interval_track",
                            "interval_track": [
                                "intervals": [["id": "span_1", "label": "Build", "start_ms": 0, "duration_ms": 420]],
                            ],
                        ],
                        [
                            "id": "choices",
                            "title": "Rollout",
                            "kind": "choice_cards",
                            "choice_cards": [
                                "selection_mode": "single",
                                "options": [
                                    ["id": "opt_a", "title": "Safe"],
                                    ["id": "opt_b", "title": "Balanced", "recommended": true, "default_selected": true],
                                ],
                            ],
                        ],
                    ],
                    "actions": [["id": "approve", "label": "Approve", "style": "primary"]],
                    "timeout_sec": 15,
                ],
            ],
        ])

        var found = false
        for _ in 0..<60 {
            await coordinator.refreshPendingRequests()
            if let req = coordinator.activeRequest {
                coordinator.toggleSelection(optionId: "opt_a", sectionId: "choices", multi: false, for: req.requestId)
                coordinator.toggleSelection(optionId: "engine", sectionId: "arch_map", multi: true, for: req.requestId)
                coordinator.addAnnotation(McpPanelAnnotation(sectionId: "qa_shot", targetType: "point", targetId: "shot_main", x: 0.35, y: 0.62, note: "Align badge"), for: req.requestId)
                coordinator.addAnnotation(McpPanelAnnotation(sectionId: "arch_map", targetType: "node", targetId: "engine", note: "Verify lock"), for: req.requestId)
                coordinator.addAnnotation(McpPanelAnnotation(sectionId: "trace", targetType: "span", targetId: "span_1", note: "Cache step"), for: req.requestId)
                let ok = await coordinator.submitAction(McpPanelAction(id: "approve", label: "Approve", style: .primary), isEnglish: true)
                #expect(ok)
                found = true
                break
            }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        #expect(found)

        let respLine = readLineFromHandle(stdoutPipe.fileHandleForReading)
        let respData = Data(respLine.utf8)
        let rpc = try JSONSerialization.jsonObject(with: respData) as? [String: Any]
        let contentText = ((rpc?["result"] as? [String: Any])?["content"] as? [[String: Any]])?.first?["text"] as? String
        let parsed = try JSONSerialization.jsonObject(with: Data((contentText ?? "{}").utf8)) as? [String: Any]
        #expect(parsed?["ok"] as? Bool == true)
        let selections = parsed?["selections"] as? [String: [String]]
        #expect(selections?["choices"] == ["opt_a"])
        #expect(selections?["arch_map"] == ["engine"])
        let annotations = parsed?["annotations"] as? [[String: Any]]
        #expect(annotations?.count == 3)
        let types = annotations?.compactMap { $0["target_type"] as? String } ?? []
        #expect(types == ["point", "node", "span"])
    }

    private func findHolmCliBinary() -> URL? {
        let fm = FileManager.default
        let cwd = URL(fileURLWithPath: fm.currentDirectoryPath)
        for rel in ["target/debug/holm", "target/release/holm", "../target/debug/holm", "../target/release/holm"] {
            let candidate = cwd.appendingPathComponent(rel)
            if fm.isExecutableFile(atPath: candidate.path) {
                return candidate
            }
        }
        return nil
    }

    private func readLineFromHandle(_ handle: FileHandle) -> String {
        var bytes = Data()
        while true {
            let chunk = handle.readData(ofLength: 1)
            if chunk.isEmpty || chunk[0] == 0x0A { break }
            bytes.append(chunk)
        }
        return String(decoding: bytes, as: UTF8.self)
    }

    @Test func choiceCards_allowCustomDefaultsTrueAndUpsertsSingleItemAnnotation() throws {
        // Decoding JSON without allow_custom must default allowCustom to true.
        let rawJson = #"{"selection_mode":"single","options":[{"id":"a","title":"A"},{"id":"b","title":"B"}]}"#;
        let decoded = try JSONDecoder().decode(McpPanelChoiceCardsSpec.self, from: Data(rawJson.utf8))
        #expect(decoded.allowCustom == true)
        #expect(decoded.customLabel == nil)
        #expect(decoded.customPlaceholder == nil)

        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item161-custom-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let engine = try LiveHolmEngineClient(dbPath: dir.appendingPathComponent("c.sqlite").path)
        let coord = McpDecisionPanelCoordinator(engineService: HolmEngineService(client: engine), pollInterval: 1.0)
        coord.loadSnapshotForDisplay([
            McpPanelRequestRecord(
                requestId: "req_custom",
                clientName: "test",
                panelKind: "decision",
                title: "Next Step",
                summary: "",
                islandId: nil,
                payloadJson: #"{"schema_version":1,"kind":"decision","title":"Next Step","summary":"","sections":[{"id":"next_step","title":"Next Step","kind":"choice_cards","choice_cards":{"selection_mode":"single","options":[{"id":"a","title":"A"},{"id":"b","title":"B"}]}}],"fields":[],"actions":[{"id":"confirm","label":"Confirm","style":"primary"}]}"#,
                status: "pending",
                createdAtMs: 1_735_300_000_000,
                expiresAtMs: 1_735_300_180_000
            ),
        ], nowMs: 1_735_300_001_000)

        // Start with preset selection in single mode.
        coord.toggleSelection(optionId: "a", sectionId: "next_step", multi: false, for: "req_custom")
        #expect(coord.selectedIds(for: "req_custom", sectionId: "next_step") == ["a"])

        // Typing custom text replaces preset in single mode and upserts ONE annotation across edits.
        coord.setCustomChoiceText("First", sectionId: "next_step", multi: false, for: "req_custom")
        coord.setCustomChoiceText("Keep option A but add dry-run check", sectionId: "next_step", multi: false, for: "req_custom")
        #expect(coord.selectedIds(for: "req_custom", sectionId: "next_step") == ["__custom__"])
        let singleAnns = coord.annotations(for: "req_custom").filter { $0.sectionId == "next_step" && $0.targetType == "item" && $0.targetId == "__custom__" }
        #expect(singleAnns.count == 1)
        #expect(singleAnns.first?.note == "Keep option A but add dry-run check")

        // Switching back to preset in single mode removes the custom item annotation.
        coord.toggleSelection(optionId: "b", sectionId: "next_step", multi: false, for: "req_custom")
        #expect(coord.selectedIds(for: "req_custom", sectionId: "next_step") == ["b"])
        #expect(coord.annotations(for: "req_custom").isEmpty)

        // In multi mode, typing custom text preserves already checked presets AND adds __custom__.
        coord.setCustomChoiceText("Also add keyboard shortcut", sectionId: "next_step", multi: true, for: "req_custom")
        #expect(coord.selectedIds(for: "req_custom", sectionId: "next_step") == ["b", "__custom__"])
        #expect(coord.annotations(for: "req_custom").count == 1)

        // Clearing custom text removes both __custom__ and its annotation.
        coord.setCustomChoiceText("   ", sectionId: "next_step", multi: true, for: "req_custom")
        #expect(coord.selectedIds(for: "req_custom", sectionId: "next_step") == ["b"])
        #expect(coord.annotations(for: "req_custom").isEmpty)
    }

    // MARK: - 4. 6 Crisp 2x Visual QA Captures

    @Test func renderAll6VisualQaPngs() throws {
        let outDir = qaOutputDir()
        let beforePng = outDir.appendingPathComponent("_sample_before.png")
        let afterPng = outDir.appendingPathComponent("_sample_after.png")
        try writeSampleImage(to: beforePng, primary: NSColor(calibratedRed: 0.87, green: 0.88, blue: 0.85, alpha: 1), accent: NSColor(calibratedRed: 0.45, green: 0.48, blue: 0.46, alpha: 1), label: "Before")
        try writeSampleImage(to: afterPng, primary: NSColor(calibratedRed: 0.08, green: 0.35, blue: 0.30, alpha: 1), accent: NSColor(calibratedRed: 0.08, green: 0.35, blue: 0.30, alpha: 1), label: "After · Pine")
        defer {
            try? FileManager.default.removeItem(at: beforePng)
            try? FileManager.default.removeItem(at: afterPng)
        }

        let canvasProps = ArtifactCanvasProps(
            title: "Visual QA · Header Alignment",
            mode: "compare",
            items: [
                ArtifactCanvasItem(
                    id: "shot_home",
                    label: "Home Header",
                    localImagePath: afterPng.path,
                    beforeLocalImagePath: beforePng.path,
                    beforeLabel: "Before",
                    afterLabel: "After",
                    caption: "Nordic Pine header contrast verified at 2x Retina scale."
                ),
            ],
            checks: [
                ArtifactCheckItem(id: "c1", label: "Contrast AA", status: "pass", detail: "7.4:1"),
                ArtifactCheckItem(id: "c2", label: "No Clipping", status: "pass"),
                ArtifactCheckItem(id: "c3", label: "Dark Mode", status: "warn", detail: "review pin"),
            ],
            allowPinAnnotations: true
        )
        #expect(canvasProps.items[0].beforeLabel == "Before")
        #expect(canvasProps.items[0].afterLabel == "After")
        // Verify collision-free McpPanelAnnotation.id even for identical node/note pairs
        let dupA = McpPanelAnnotation(sectionId: "arch_map", targetType: "node", targetId: "panel", note: "Check lock")
        let dupB = McpPanelAnnotation(sectionId: "arch_map", targetType: "node", targetId: "panel", note: "Check lock")
        #expect(dupA.id != dupB.id)
        #expect(dupA == dupB)
        let samplePins = [
            McpPanelAnnotation(sectionId: "qa_shot", targetType: "point", targetId: "shot_home", x: 0.32, y: 0.28, note: "Title baseline locked to 4pt grid"),
            McpPanelAnnotation(sectionId: "qa_shot", targetType: "point", targetId: "shot_home", x: 0.68, y: 0.62, note: "Check card border weight in dark slate"),
        ]
        try renderPng(
            HolmArtifactCanvasView(
                props: canvasProps,
                sectionId: "qa_shot",
                annotations: samplePins,
                onAddAnnotation: { _ in },
                allowedImageRoots: [outDir],
                initialCompareRatio: 0.56,
                isEnglish: true
            ),
            width: 780,
            height: 490,
            dark: false,
            to: outDir.appendingPathComponent("01-artifact-canvas-pins-light.png")
        )

        let graphProps = NodeGraphProps(
            title: "MCP Feedback Data Flow",
            layout: "dag",
            direction: "lr",
            nodes: [
                NodeGraphNode(id: "cli", label: "holm-cli", subtitle: "stdio MCP", status: "healthy", detail: "Validates 4 rich section kinds & path rules.", badges: ["v1.2", "local"], layer: 0, orderInLayer: 0),
                NodeGraphNode(id: "db", label: "SQLite Queue", subtitle: "mcp_panel_requests", status: "healthy", detail: "Local-only table; never synced or logged to oplog.", badges: ["128 KiB"], layer: 1, orderInLayer: 0),
                NodeGraphNode(id: "panel", label: "Decision Panel", subtitle: "SwiftUI 880×760", status: "active", detail: "Supports pins, node selection & span flags.", badges: ["resizable"], layer: 2, orderInLayer: 0),
                NodeGraphNode(id: "env", label: "Unified Envelope", subtitle: "selections + annotations", status: "warn", detail: "Max 30 annotations, 300-char notes.", badges: ["typed"], layer: 2, orderInLayer: 1),
            ],
            edges: [
                NodeGraphEdge(from: "cli", to: "db", label: "insert"),
                NodeGraphEdge(from: "db", to: "panel", label: "poll"),
                NodeGraphEdge(from: "panel", to: "env", label: "resolve", style: "dashed"),
            ],
            layerCount: 3,
            selectable: true
        )
        try renderPng(
            HolmNodeGraphView(
                props: graphProps,
                sectionId: "arch_map",
                selectedNodeIds: ["panel"],
                onToggleNodeSelection: { _ in },
                onAddAnnotation: { _ in },
                initialInspectedNodeId: "panel",
                isEnglish: true
            ),
            width: 780,
            height: 360,
            dark: false,
            to: outDir.appendingPathComponent("02-node-graph-dag-light.png")
        )

        let trackProps = IntervalTrackProps(
            title: "Verification Pipeline Trace",
            mode: "waterfall",
            totalMs: 1200,
            unitLabel: "ms",
            intervals: [
                IntervalTrackEntry(id: "all", label: "Full Gate", startMs: 0, durationMs: 1200, status: "ok", metricBadge: "1.20s", detail: "All gates verified cleanly.", depth: 0, hasChildren: true),
                IntervalTrackEntry(id: "ir", parentId: "all", label: "IR v1.2 Freeze", startMs: 0, durationMs: 190, status: "ok", metricBadge: "190ms", depth: 1),
                IntervalTrackEntry(id: "html", parentId: "all", label: "Offline HTML", startMs: 190, durationMs: 310, status: "running", metricBadge: "310ms", detail: "Zero /Users/ or file:// leaks confirmed.", depth: 1),
                IntervalTrackEntry(id: "ffi", parentId: "all", label: "XCFramework", startMs: 500, durationMs: 490, status: "warn", metricBadge: "490ms", detail: "Multi-slice release link dominates wall time.", depth: 1),
                IntervalTrackEntry(id: "qa", parentId: "all", label: "2x Visual QA", startMs: 990, durationMs: 210, status: "ok", metricBadge: "210ms", depth: 1),
            ]
        )
        try renderPng(
            HolmIntervalTrackView(
                props: trackProps,
                sectionId: "perf_trace",
                onAddAnnotation: { _ in },
                initialInspectedSpanId: "ffi",
                isEnglish: true
            ),
            width: 780,
            height: 330,
            dark: false,
            to: outDir.appendingPathComponent("03-interval-track-waterfall-light.png")
        )

        let choiceSpec = McpPanelChoiceCardsSpec(
            selectionMode: "single",
            options: [
                McpPanelChoiceCardOption(
                    id: "opt_a",
                    title: "Keep Compact Panel",
                    badge: "Minimal",
                    risk: "low",
                    reversible: true,
                    summary: "Retain fixed 540px width for simple approvals only.",
                    pros: ["Zero layout change"],
                    cons: ["Cramped graphs & timelines"],
                    metrics: [McpPanelChoiceCardMetric(label: "Width", value: "540px", tone: "neutral")]
                ),
                McpPanelChoiceCardOption(
                    id: "opt_b",
                    title: "Resizable Command Panel",
                    recommended: true,
                    risk: "low",
                    reversible: true,
                    summary: "Auto-size rich sections to 880×760 with resizable window.",
                    pros: ["Full DAG & waterfall clarity", "Better side-by-side cards"],
                    cons: ["Slightly larger first frame"],
                    metrics: [
                        McpPanelChoiceCardMetric(label: "Width", value: "880px", tone: "positive"),
                        McpPanelChoiceCardMetric(label: "Max", value: "1120px", tone: "positive"),
                    ]
                ),
            ]
        )
        try renderPng(
            HolmChoiceCardsView(
                title: "Panel Sizing Strategy",
                spec: choiceSpec,
                selectedIds: ["__custom__"],
                customText: "Auto-size to 880×760 on wide screens, remember user resize preference.",
                onToggleOption: { _ in },
                onCustomTextChanged: { _ in },
                isEnglish: true
            ),
            width: 780,
            height: 410,
            dark: false,
            to: outDir.appendingPathComponent("04-choice-cards-light.png")
        )

        // 05: Full unified MCP decision panel (light)
        let combinedPayload = McpPanelPayload(
            schemaVersion: 1,
            panelKind: "decision",
            title: "v1.3 Command Primitives Sign-off",
            summary: "Review topology, verification trace, and sizing choice before approval.",
            islandId: nil,
            sections: [
                McpPanelSection(id: "arch_map", title: "Data Flow", kind: "node_graph", nodeGraph: McpPanelNodeGraphSpec(layout: "dag", direction: "lr", nodes: graphProps.nodes, edges: graphProps.edges, selectable: true)),
                McpPanelSection(id: "perf_trace", title: "Trace", kind: "interval_track", intervalTrack: McpPanelIntervalTrackSpec(mode: "waterfall", totalMs: 1200, unitLabel: "ms", intervals: trackProps.intervals)),
                McpPanelSection(id: "plan_cards", title: "Strategy", kind: "choice_cards", choiceCards: choiceSpec),
            ],
            fields: [],
            actions: [
                McpPanelAction(id: "reject", label: "Request Changes", style: .destructive),
                McpPanelAction(id: "approve", label: "Approve", style: .primary),
            ],
            allowComment: true
        )
        let encodedPayload = String(decoding: try JSONEncoder().encode(combinedPayload), as: UTF8.self)
        let dummyDir = FileManager.default.temporaryDirectory.appendingPathComponent("holm-item161-panel-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dummyDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dummyDir) }
        let dummyEngine = try LiveHolmEngineClient(dbPath: dummyDir.appendingPathComponent("p.sqlite").path)
        let panelCoord = McpDecisionPanelCoordinator(engineService: HolmEngineService(client: dummyEngine), pollInterval: 1.0)
        panelCoord.loadSnapshotForDisplay([
            McpPanelRequestRecord(
                requestId: "req_161",
                clientName: "Claude Code",
                panelKind: "decision",
                title: combinedPayload.title,
                summary: combinedPayload.summary,
                islandId: nil,
                payloadJson: encodedPayload,
                status: "pending",
                createdAtMs: 1_735_300_000_000,
                expiresAtMs: 1_735_300_180_000
            ),
        ], nowMs: 1_735_300_010_000)
        panelCoord.toggleSelection(optionId: "opt_b", sectionId: "plan_cards", multi: false, for: "req_161")
        try renderPng(
            McpDecisionPanelView(coordinator: panelCoord, isEnglish: true),
            width: 840,
            height: 820,
            dark: false,
            to: outDir.appendingPathComponent("05-mcp-command-panel-light.png")
        )

        // 06: Dark Forest Slate showcase
        try renderPng(
            VStack(spacing: 12) {
                HolmNodeGraphView(props: graphProps, sectionId: "arch_map", selectedNodeIds: ["panel"], onToggleNodeSelection: { _ in }, onAddAnnotation: { _ in }, isEnglish: true)
                HolmIntervalTrackView(props: trackProps, sectionId: "perf_trace", onAddAnnotation: { _ in }, isEnglish: true)
                HolmChoiceCardsView(title: "Strategy", spec: choiceSpec, selectedIds: ["opt_b"], onToggleOption: { _ in }, isEnglish: true)
            },
            width: 780,
            height: 820,
            dark: true,
            to: outDir.appendingPathComponent("06-agent-command-dark.png")
        )
    }
}

#endif
