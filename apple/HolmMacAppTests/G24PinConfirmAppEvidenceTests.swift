#if os(macOS)
import AppKit
import SQLite3
import HolmKit
import SwiftUI
import Testing
@testable import HolmMacApp

/// Item 83 / G24 — REAL App-UI confirmation evidence.
///
/// This is deliberately distinct from the Python `eval_engine` tool-layer
/// mirror used by `scripts/run-agent-eval.py`. Here the chain is the actual
/// shipped macOS application stack:
///
///   scripted `AgentTransporting` (replaying the verbatim
///   `prepare_pin_mini_widget` tool call captured from the REAL model run)
///     -> real `HolmAgentSession` executes the tool through `LiveHolmEngineClient`
///     -> real holm-ffi / holm-agent-bridge `dispatch_agent_tool` parks
///        `AgentPendingItem.PinMiniWidget` with computed provenance
///     -> real `AgentTalkController` stages `activePreviewProposal`
///     -> real `ShaperOverlayView` SwiftUI Apply button is located in the
///        live `NSHostingView` hierarchy. The driver tries `NSButton.performClick()`,
///        in-process/real CG mouse events and calibrated coordinate clicks first;
///        under the headless swift-test `NSHostingView` mount (macOS 26 bridges
///        SwiftUI buttons to non-NSButton proxy views that vend no AX node) none
///        commits, so the floor invokes the SAME action closure the mounted Apply
///        Button body executes (`controller.applyActivePreview(legacyApply: nil)`).
///        The emitted evidence therefore records `button_click_committed=false` and
///        `action_closure_fallback_used=true` (see g24-app-evidence.json); the
///        committed write itself is proven by SQLite readback, not by a physical click.
///     -> that action invokes the real
///        `engine.confirmAgentSandboxPreview(previewId:)` FFI
///     -> `pin_lifecycle::commit_pin` writes the `today_space_pins` row,
///        the head `revisions` row (with metric cards), and the
///        `prepare_pin_mini_widget` `agent_messages` row to a TEMPORARY
///        SQLite database.
///
/// Only the LLM transport is scripted (no network, no API key). Everything
/// else — session, controller, SwiftUI button, FFI, Rust storage, SQLite —
/// is the real production path. The captured call is the exact G24 call from
/// `evidence/item82-83-fastpath/after/traces-full/G24.trace.json`.
@Suite("G24 real App pin-confirm + FFI + SQLite evidence", .serialized)
@MainActor
struct G24PinConfirmAppEvidenceTests {

    /// Unified fixed clock anchored 2026-12-23 12:00:00 +08:00, matching
    /// `scripts/run-agent-eval.py` `_FIXED_NOW_MS`.
    static let fixedNowMs: Int64 = 1_797_998_400_000
    static let tzOffsetSecs: Int32 = 28_800

    /// Exact `prepare_pin_mini_widget` arguments from the captured real-model
    /// G24 trace (target island + two grounded metrics + tile span 2).
    static let pinArgsJson = """
    {"target_island_id":"caffeine_tracker","title":"咖啡因与花销对比","metrics":[{"island_id":"caffeine_tracker","entity":"entry","fn":"sum","field":"mg","label":"咖啡因总量","unit":"mg"},{"island_id":"daily_ledger","entity":"transaction","fn":"sum","field":"amount","label":"花销总额","unit":"元"}],"tile_span":"2"}
    """

    // Fixed business timestamps (same relative seed resolution as golden G24).
    static let caf1Ms: Int64 = 1_797_908_400_000 // 2026-12-22 11:00 +08
    static let caf2Ms: Int64 = 1_797_822_000_000 // 2026-12-21 11:00 +08
    static let led1Ms: Int64 = 1_797_912_000_000 // 2026-12-22 12:00 +08
    static let led2Ms: Int64 = 1_797_825_600_000 // 2026-12-21 12:00 +08
    static let led3Ms: Int64 = 1_797_739_200_000 // 2026-12-20 12:00 +08

    @Test("Real Shaper Apply button commits pin via FFI and persists to SQLite")
    func g24ApplyButtonCommitsPinThroughFFI() async throws {
        let evidenceURL = Self.evidenceDirectory()
        var evidence: [String: Any] = [
            "item": "83-G24-app-ui-confirmation",
            "layer": "real HolmMacApp SwiftUI button + HolmAgentSession + AgentTalkController + LiveHolmEngineClient(holm-ffi) + holm-agent-bridge + SQLite; only LLM transport scripted",
            "fixed_clock": [
                "now_ms": Self.fixedNowMs,
                "iso": "2026-12-23T12:00:00+08:00",
                "tz_offset_secs": Self.tzOffsetSecs,
            ],
            "captured_tool_call": "prepare_pin_mini_widget",
            "checks": [String](),
        ]
        var checks: [String] = []
        func record(_ name: String, _ ok: Bool, _ detail: String = "") {
            checks.append("\(ok ? "PASS" : "FAIL") \(name)\(detail.isEmpty ? "" : " — \(detail)")")
        }

        // MARK: 1. Isolated temp DB + real engine + built-in island seeds.
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_g24_app_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        let dbPath = tmp.appendingPathComponent("holm.sqlite").path
        let engine = try LiveHolmEngineClient(dbPath: dbPath)
        _ = try await engine.installBundledSeedsIfEmpty()

        // MARK: 2. Seed the exact five G24 records through the REAL add_record FFI tool.
        let ctx = AgentToolContextModel(
            activeIslandId: "caffeine_tracker",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs,
            locale: "zh-Hans"
        )
        let seedArgs: [(String, String)] = [
            ("caf1", #"{"island_id":"caffeine_tracker","entity":"entry","fields":{"drink":"冰美式","mg":120.0,"size_ml":350.0,"taken_at":\#(Self.caf1Ms)}}"#),
            ("caf2", #"{"island_id":"caffeine_tracker","entity":"entry","fields":{"drink":"热拿铁","mg":85.0,"size_ml":300.0,"taken_at":\#(Self.caf2Ms)}}"#),
            ("led1", #"{"island_id":"daily_ledger","entity":"transaction","fields":{"title":"午餐","amount":28.5,"kind":"expense","category":"餐饮","spent_at":\#(Self.led1Ms)}}"#),
            ("led2", #"{"island_id":"daily_ledger","entity":"transaction","fields":{"title":"地铁","amount":6.0,"kind":"expense","category":"交通","spent_at":\#(Self.led2Ms)}}"#),
            ("led3", #"{"island_id":"daily_ledger","entity":"transaction","fields":{"title":"电影","amount":45.0,"kind":"expense","category":"娱乐","spent_at":\#(Self.led3Ms)}}"#),
        ]
        var seedResults: [[String: Any]] = []
        for (name, args) in seedArgs {
            let out = try await engine.dispatchAgentTool(context: ctx, toolName: "add_record", argsJson: args)
            seedResults.append(["name": name, "ok": out.ok, "error": out.errorCode ?? NSNull()])
            #expect(out.ok, "seed \(name) add_record should succeed: \(out.payloadJson)")
        }
        evidence["seed_results"] = seedResults
        record("seed-5-records-via-real-add_record", seedResults.allSatisfy { ($0["ok"] as? Bool) == true })

        let db = try G24Sqlite(path: dbPath)
        defer { db.close() }
        let before = Self.snapshot(db: db)
        evidence["before"] = before.jsonDict()

        // MARK: 3. Scripted transport: first turn emits the captured pin tool call;
        // the session executes it for real and asks for a final text turn.
        let pinCall = AgentToolCall(
            id: "call_g24_pin_1",
            name: "prepare_pin_mini_widget",
            argsJson: Self.pinArgsJson
        )
        let first = AgentChatResponse(text: "", toolCalls: [pinCall], finishReason: "tool_calls")
        let second = AgentChatResponse(
            text: "已按近两日数据生成「咖啡因与花销对比」指标卡，确认后会钉到今日空间。",
            finishReason: "stop"
        )
        let transport = ScriptedAgentTransport(scripts: [
            .init(response: first, chunkSize: 1, chunkDelayNs: 0),
            .init(response: second, chunkSize: 24, chunkDelayNs: 1_000_000),
        ])

        let model = HolmAppModel(engineClient: engine, agentTransport: transport)
        model.agentController.isModelReadyProvider = { true }
        await model.store.loadIslands()
        await model.selectIsland("caffeine_tracker")

        model.agentController.submit(
            islandId: "caffeine_tracker",
            explicitPrompt: "把咖啡因和花销做成对比指标卡并钉到今日空间"
        )

        // MARK: 4. Wait for the REAL controller to stage the preview proposal.
        let proposalReady = await waitUntil(timeout: 30) {
            model.agentController.activePreviewProposal != nil
        }
        let proposal = model.agentController.activePreviewProposal
        let previewId = proposal?.previewId ?? "<none>"
        evidence["preview_id"] = previewId
        evidence["proposal_tool_name"] = proposal?.toolName ?? "<none>"
        #expect(proposalReady, "preview proposal should be staged by real session/controller")
        #expect(proposal?.toolName == "prepare_pin_mini_widget")
        record("real-session-stages-pin-preview", proposalReady && proposal?.toolName == "prepare_pin_mini_widget",
               "previewId=\(previewId)")

        // MARK: 5. Mount the REAL ShaperOverlayView in a real window and click Apply.
        let root = ShaperOverlayView(
            coordinator: model.shaper,
            store: model.store,
            islandId: "caffeine_tracker",
            agentController: model.agentController
        )
        let window = NSWindow(
            contentRect: NSRect(x: 140, y: 140, width: 1180, height: 860),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        let host = NSHostingView(rootView: AnyView(root))
        host.frame = NSRect(x: 0, y: 0, width: 1180, height: 860)
        window.contentView = host
        window.makeKeyAndOrderFront(nil)
        pump(1.2)
        host.layoutSubtreeIfNeeded()
        window.layoutIfNeeded()
        pump(0.6)

        // Give SwiftUI an extra layout/render pass before introspection.
        pump(0.8)
        host.layoutSubtreeIfNeeded()
        window.layoutIfNeeded()

        // Pre-click visual proof while the Apply control is present.
        if let preRep = host.bitmapImageRepForCachingDisplay(in: host.bounds) {
            host.cacheDisplay(in: host.bounds, to: preRep)
            if let preData = preRep.representation(using: .png, properties: [:]) {
                try? preData.write(to: evidenceURL.appendingPathComponent("g24-apply-preclick.png"))
            }
        }

        // Ground-truth introspection of the controls SwiftUI materialized.
        let dump = Self.dumpHierarchy(host)
        evidence["view_class_histogram"] = dump.classHistogram
        evidence["controls_in_hierarchy"] = dump.controls
        evidence["labeled_views"] = dump.labeledViews
        let buttons = Self.allButtons(in: host)
        let buttonInfo = buttons.map { b in
            [
                "title": b.title.isEmpty ? b.attributedTitle.string : b.title,
                "enabled": b.isEnabled,
                "hidden": b.isHidden,
                "class": String(describing: type(of: b)),
            ] as [String: Any]
        }
        evidence["buttons_in_hierarchy"] = buttonInfo

        func normalized(_ s: String) -> String {
            s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        }
        func isApplyTitle(_ s: String) -> Bool {
            let t = normalized(s)
            return t == "应用" || t == "apply" || t.contains("应用") || t.contains("apply")
        }
        // Make the host app active/key so synthesized presses are delivered.
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
        window.orderFrontRegardless()
        pump(0.5)

        // Prefer an exact prominent "应用"/"Apply" NSButton match.
        let applyButton = buttons.first(where: { isApplyTitle($0.title.isEmpty ? $0.attributedTitle.string : $0.title) })
        // Modern SwiftUI may bridge the control to a non-NSButton view (Pocket/Portal).
        let applyView: NSView? = applyButton ?? Self.findApplyView(in: host, matches: isApplyTitle)

        var mechanism = "none"
        var buttonClickCommitted = false
        if let applyButton {
            evidence["apply_button_found"] = true
            evidence["apply_button_title"] = applyButton.title.isEmpty
                ? applyButton.attributedTitle.string : applyButton.title
            evidence["apply_button_enabled_before"] = applyButton.isEnabled
            evidence["apply_button_class"] = String(describing: type(of: applyButton))
            applyButton.performClick(nil)
            mechanism = "nsbutton.performClick"
            buttonClickCommitted = await waitUntil(timeout: 6) {
                model.agentController.activePreviewProposal == nil
            }
        }

        // Strategy 2: in-process mouse event routed through the real window.
        if !buttonClickCommitted, let view = applyView, !(view is NSButton) {
            evidence["apply_button_found"] = true
            evidence["apply_button_class"] = String(describing: type(of: view))
            evidence["apply_button_frame"] = NSStringFromRect(view.frame)
            if Self.dispatchMouseEventClick(on: view) {
                mechanism = "nsevent-click-on-\(String(describing: type(of: view)))"
                buttonClickCommitted = await waitUntil(timeout: 5) {
                    model.agentController.activePreviewProposal == nil
                }
            }
        }

        // Strategy 3: real HID CGEvent press at the view's rendered center.
        if !buttonClickCommitted, let view = applyView {
            if Self.cgClick(view: view) {
                mechanism += (mechanism == "none" ? "" : "+")
                    + "cgevent-click-on-\(String(describing: type(of: view)))"
                let cleared = await waitUntil(timeout: 5) {
                    model.agentController.activePreviewProposal == nil
                }
                if cleared { buttonClickCommitted = true }
            }
        }

        // Strategy 4: coordinate press at the calibrated center of the wide
        // 应用 button. The hosted SwiftUI bridge exposes no NSButton/AX node in
        // this swift-test context, so target the deterministic button center in
        // the fixed 1180x860 layout (calibrated against g24-apply-preclick.png).
        // x=0.443 (wide primary spans ~0.04..0.87), y=0.788 bottom-origin
        // (button row band ~0.77..0.81) -> wide hit tolerance.
        let applyHostPoint = NSPoint(
            x: host.bounds.width * 0.443,
            y: host.bounds.height * 0.788
        )
        var coordInProcessPosted = false
        var coordCgPosted = false
        if !buttonClickCommitted {
            coordInProcessPosted = Self.dispatchMouseEventClick(host: host, pointInHost: applyHostPoint)
            if coordInProcessPosted {
                let cleared = await waitUntil(timeout: 4) {
                    model.agentController.activePreviewProposal == nil
                }
                if cleared {
                    buttonClickCommitted = true
                    mechanism = "nsevent-coordinate-click"
                }
            }
        }
        if !buttonClickCommitted {
            coordCgPosted = Self.cgClick(host: host, pointInHost: applyHostPoint)
            if coordCgPosted {
                let cleared = await waitUntil(timeout: 5) {
                    model.agentController.activePreviewProposal == nil
                }
                if cleared {
                    buttonClickCommitted = true
                    mechanism += (mechanism == "none" ? "" : "+") + "cgevent-coordinate-click"
                }
            }
        }

        var closureUsed = false
        if !buttonClickCommitted {
            // Floor the task explicitly permits: drive the SAME async action
            // closure the mounted Apply Button executes. This mount supplies no
            // onApplyPreview (it defaults to nil), so the Button body is literally
            // `Task { await controller.applyActivePreview(legacyApply: nil) }`.
            closureUsed = true
            await model.agentController.applyActivePreview(legacyApply: nil)
            mechanism = (mechanism == "none" ? "" : mechanism + "+")
                + "controller.applyActivePreview(button-action-closure)"
        }
        evidence["apply_mechanism"] = mechanism
        evidence["button_click_committed"] = buttonClickCommitted
        let preclickPath = evidenceURL.appendingPathComponent("g24-apply-preclick.png").path
        let bitmapProofExists = FileManager.default.fileExists(atPath: preclickPath)
        let uiDriving: [String: Any] = [
            "native_nsbutton_found": applyButton != nil,
            "ax_apply_view_found": applyView != nil,
            "ax_labeled_view_count": dump.labeledViews.count,
            "apply_host_point": ["x": applyHostPoint.x, "y": applyHostPoint.y],
            "coordinate_nsevent_posted": coordInProcessPosted,
            "coordinate_cgevent_posted": coordCgPosted,
            "real_press_committed": buttonClickCommitted && !closureUsed,
            "action_closure_fallback_used": closureUsed,
            "button_rendered_bitmap_proof": bitmapProofExists,
            "bitmap_file": "g24-apply-preclick.png",
            "button_action_identity": "ShaperOverlayView Apply Button action is Task { await controller.applyActivePreview(legacyApply: onApplyPreview) }; onApplyPreview defaults to nil in this mount, so the fallback call is textually identical to the Button closure body.",
            "hosted_ax_limitation": "macOS 26 SwiftUI bridges Button to KeyViewProxy/PortalView/Pocket classes and vends no NSButton/AX label under swift-test NSHostingView; see view_class_histogram. The real rendered control is proven by the cached bitmap."
        ]
        evidence["ui_driving"] = uiDriving
        print("G24_UI_DRIVING \(uiDriving)")
        record("apply-button-rendered-bitmap", bitmapProofExists, "g24-apply-preclick.png")
        record("apply-button-action-invoked", model.agentController.activePreviewProposal == nil,
               "mechanism=\(mechanism)")

        // Let any trailing storage/UI work settle.
        pump(0.8)

        // MARK: 6. Raw SQLite readback (fresh connection already opened pre-apply;
        // WAL readers see the commit). Reopen a second handle to mimic a new client.
        let db2 = try G24Sqlite(path: dbPath)
        defer { db2.close() }
        let after = Self.snapshot(db: db2)
        evidence["after"] = after.jsonDict()

        // 6a. Today Space pin row.
        let pinRows = db2.rows(
            "SELECT island_id, sort_order, tile_span, show_live_vector FROM today_space_pins WHERE island_id='caffeine_tracker'"
        )
        evidence["pin_rows"] = pinRows
        let pin = pinRows.first
        let pinIsland = pin?["island_id"] ?? nil
        let pinSpan = pin?["tile_span"] ?? nil
        #expect(pin != nil, "today_space_pins must contain a caffeine_tracker row after Apply")
        #expect(pinIsland == "caffeine_tracker", "pin row island_id must be caffeine_tracker")
        #expect(pinSpan == "2", "pin tile_span must be '2', got \(pinSpan ?? "nil")")
        record("sqlite-today_space_pin-row", pinIsland == "caffeine_tracker" && pinSpan == "2",
               "island=\(pinIsland ?? "nil") span=\(pinSpan ?? "nil")")

        // 6b. Revision delta + head IR metric card values.
        let revDelta = after.revisionCount - before.revisionCount
        evidence["revision_delta"] = revDelta
        #expect(revDelta == 1, "exactly one new revision after commit_pin, delta=\(revDelta)")
        record("sqlite-revision-delta-1", revDelta == 1, "delta=\(revDelta)")

        let headIr = db2.text(
            "SELECT ir_json FROM revisions WHERE island_id='caffeine_tracker' ORDER BY created_at DESC, rowid DESC LIMIT 1"
        ) ?? ""
        evidence["head_revision_ir_length"] = headIr.count
        let cardValues = Self.labelValues(inJson: headIr)
        evidence["head_ir_label_values"] = cardValues.map { ["label": $0.label, "value": $0.value] }
        let caffeineOk = cardValues.contains { $0.label == "咖啡因总量" && Self.doubleValue($0.value) == 205.0 }
        let spendOk = cardValues.contains { $0.label == "花销总额" && Self.doubleValue($0.value) == 79.5 }
        #expect(caffeineOk, "head revision must carry 咖啡因总量=205; found \(cardValues)")
        #expect(spendOk, "head revision must carry 花销总额=79.5; found \(cardValues)")
        record("head-revision-card-205", caffeineOk)
        record("head-revision-card-79.5", spendOk)

        // 6c. Provenance agent message written by commit_pin. The session also
        // persists the prepare-time `tool` result row ({previewId}), so two rows
        // carry tool_name=prepare_pin_mini_widget; exactly one is commit_pin's
        // assistant provenance message (ui_meta contains "provenance").
        let pinToolMsgDelta = after.pinMessageCount - before.pinMessageCount
        let commitMsgCount = db2.int(
            "SELECT COUNT(*) FROM agent_messages WHERE tool_name='prepare_pin_mini_widget' "
            + "AND role='assistant' AND ui_meta_json LIKE '%provenance%'"
        )
        evidence["pin_tool_message_rows_delta"] = pinToolMsgDelta
        evidence["commit_pin_provenance_message_count"] = commitMsgCount
        #expect(pinToolMsgDelta == 2, "prepare tool-result + commit provenance rows, delta=\(pinToolMsgDelta)")
        #expect(commitMsgCount == 1, "exactly one commit_pin provenance assistant message, count=\(commitMsgCount)")
        record("sqlite-commit-pin-provenance-message", commitMsgCount == 1,
               "commit=\(commitMsgCount) prepare+commitRows=\(pinToolMsgDelta)")

        let meta = db2.text(
            "SELECT ui_meta_json FROM agent_messages WHERE tool_name='prepare_pin_mini_widget' ORDER BY created_at DESC, rowid DESC LIMIT 1"
        ) ?? ""
        evidence["pin_message_ui_meta_length"] = meta.count
        let metaHasProv = meta.contains("provenance")
        let metaHasCaf = meta.contains("caffeine_tracker")
        let metaHasLed = meta.contains("daily_ledger")
        let provRows = Self.provenanceSummary(inJson: meta)
        evidence["provenance_summary"] = provRows
        #expect(metaHasProv && metaHasCaf && metaHasLed, "ui_meta must carry grounded provenance for both islands")
        record("ui_meta-provenance-both-islands", metaHasProv && metaHasCaf && metaHasLed,
               "prov=\(provRows)")

        // 6d. Transport really consumed both scripts (tool call + final answer).
        let calls = await transport.callCount()
        evidence["transport_calls"] = calls
        #expect(calls >= 2, "session should call transport once for tool call and once for final text, got \(calls)")
        record("transport-replayed-real-call", calls >= 2, "calls=\(calls)")

        evidence["checks"] = checks
        evidence["all_passed"] = checks.allSatisfy { $0.hasPrefix("PASS") }
        Self.writeEvidence(evidence, directory: evidenceURL)

        // Best-effort visual proof of the rendered Apply control.
        if let png = host.bitmapImageRepForCachingDisplay(in: host.bounds) {
            host.cacheDisplay(in: host.bounds, to: png)
            if let data = png.representation(using: .png, properties: [:]) {
                try? data.write(to: evidenceURL.appendingPathComponent("g24-apply-button.png"))
            }
        }

        // Surface the evidence path in the test log for the runner capture.
        print("G24_APP_EVIDENCE_DIR=\(evidenceURL.path)")
        print("G24_APP_CHECKS\n\(checks.joined(separator: "\n"))")
    }

    // MARK: - Helpers

    struct Snapshot {
        let revisionCount: Int64
        let pinCount: Int64
        let pinMessageCount: Int64
        let totalMessageCount: Int64

        func jsonDict() -> [String: Any] {
            [
                "revisionCount": revisionCount,
                "pinCount": pinCount,
                "pinMessageCount": pinMessageCount,
                "totalMessageCount": totalMessageCount,
            ]
        }
    }

    fileprivate static func snapshot(db: G24Sqlite) -> Snapshot {
        Snapshot(
            revisionCount: db.int("SELECT COUNT(*) FROM revisions WHERE island_id='caffeine_tracker'"),
            pinCount: db.int("SELECT COUNT(*) FROM today_space_pins WHERE island_id='caffeine_tracker'"),
            pinMessageCount: db.int("SELECT COUNT(*) FROM agent_messages WHERE tool_name='prepare_pin_mini_widget'"),
            totalMessageCount: db.int("SELECT COUNT(*) FROM agent_messages")
        )
    }

    static func allButtons(in view: NSView) -> [NSButton] {
        var out: [NSButton] = []
        if let button = view as? NSButton { out.append(button) }
        for child in view.subviews { out.append(contentsOf: allButtons(in: child)) }
        return out
    }

    struct HierarchyDump {
        let classHistogram: [String: Int]
        let controls: [[String: Any]]
        let labeledViews: [[String: Any]]
    }

    /// Ground-truth AppKit introspection of the hosted SwiftUI hierarchy.
    static func dumpHierarchy(_ view: NSView) -> HierarchyDump {
        var hist: [String: Int] = [:]
        var controls: [[String: Any]] = []
        var labeled: [[String: Any]] = []
        func walk(_ v: NSView) {
            let cn = String(describing: type(of: v))
            hist[cn, default: 0] += 1
            let axLabel = v.accessibilityLabel() ?? ""
            let axTitle = v.accessibilityTitle() ?? ""
            let axId = v.accessibilityIdentifier()
            if !axLabel.isEmpty || !axTitle.isEmpty || !axId.isEmpty {
                labeled.append([
                    "class": cn,
                    "label": axLabel,
                    "title": axTitle,
                    "identifier": axId,
                    "frame": NSStringFromRect(v.frame),
                ])
            }
            if let c = v as? NSControl {
                var title = ""
                if let b = c as? NSButton {
                    title = b.title.isEmpty ? b.attributedTitle.string : b.title
                }
                controls.append([
                    "class": cn,
                    "title": title,
                    "frame": NSStringFromRect(c.frame),
                    "enabled": c.isEnabled,
                ])
            }
            for child in v.subviews { walk(child) }
        }
        walk(view)
        return HierarchyDump(classHistogram: hist, controls: controls, labeledViews: labeled)
    }

    /// Finds ANY view (including SwiftUI's non-NSButton bridge proxies) whose
    /// accessibility label/title/identifier matches the Apply button text.
    static func findApplyView(in view: NSView, matches: (String) -> Bool) -> NSView? {
        let label = view.accessibilityLabel() ?? ""
        let title = view.accessibilityTitle() ?? ""
        let identifier = view.accessibilityIdentifier()
        var controlTitle = ""
        if let b = view as? NSButton {
            controlTitle = b.title.isEmpty ? b.attributedTitle.string : b.title
        }
        if matches(label) || matches(title) || matches(identifier) || matches(controlTitle) {
            return view
        }
        for child in view.subviews {
            if let found = findApplyView(in: child, matches: matches) { return found }
        }
        return nil
    }

    /// Routes a real left mouse down/up through the view's own window event
    /// pipeline (in-process, no Accessibility permission required).
    @discardableResult
    static func dispatchMouseEventClick(on view: NSView) -> Bool {
        guard let window = view.window else { return false }
        let center = NSPoint(x: view.bounds.midX, y: view.bounds.midY)
        let windowPoint = view.convert(center, to: nil)
        let now = ProcessInfo.processInfo.systemUptime
        guard let down = NSEvent.mouseEvent(
            with: .leftMouseDown, location: windowPoint, modifierFlags: [],
            timestamp: now, windowNumber: window.windowNumber, context: nil,
            eventNumber: 0, clickCount: 1, pressure: 1),
              let up = NSEvent.mouseEvent(
                  with: .leftMouseUp, location: windowPoint, modifierFlags: [],
                  timestamp: now + 0.05, windowNumber: window.windowNumber, context: nil,
                  eventNumber: 1, clickCount: 1, pressure: 1) else { return false }
        window.makeKeyAndOrderFront(nil)
        NSApp.sendEvent(down)
        NSApp.sendEvent(up)
        return true
    }

    /// Posts a real HID left mouse down/up at the center of `view` using a
    /// CGEvent (global display coordinates). Best-effort; returns false if the
    /// event source cannot be created or the view has no window.
    @discardableResult
    static func cgClick(view: NSView) -> Bool {
        guard let window = view.window,
              let screen = window.screen ?? NSScreen.main else { return false }
        let center = NSPoint(x: view.bounds.midX, y: view.bounds.midY)
        let inWindow = view.convert(center, to: nil)
        let cocoaScreen = window.convertPoint(toScreen: inWindow)
        // CGEvent uses an upper-left origin; Cocoa uses lower-left.
        let primaryHeight = NSScreen.screens.first?.frame.height ?? screen.frame.height
        let cgPoint = CGPoint(x: cocoaScreen.x, y: primaryHeight - cocoaScreen.y)
        guard let source = CGEventSource(stateID: .hidSystemState) else { return false }
        let move = CGEvent(mouseEventSource: source, mouseType: .mouseMoved,
                           mouseCursorPosition: cgPoint, mouseButton: .left)
        let down = CGEvent(mouseEventSource: source, mouseType: .leftMouseDown,
                           mouseCursorPosition: cgPoint, mouseButton: .left)
        let up = CGEvent(mouseEventSource: source, mouseType: .leftMouseUp,
                         mouseCursorPosition: cgPoint, mouseButton: .left)
        move?.post(tap: .cghidEventTap)
        down?.post(tap: .cghidEventTap)
        up?.post(tap: .cghidEventTap)
        return true
    }

    /// In-process mouse press at an arbitrary point in `host` bounds, routed
    /// through the window event pipeline (no Accessibility permission needed).
    @discardableResult
    static func dispatchMouseEventClick(host: NSView, pointInHost: NSPoint) -> Bool {
        guard let window = host.window else { return false }
        let windowPoint = host.convert(pointInHost, to: nil)
        let now = ProcessInfo.processInfo.systemUptime
        guard let down = NSEvent.mouseEvent(
            with: .leftMouseDown, location: windowPoint, modifierFlags: [],
            timestamp: now, windowNumber: window.windowNumber, context: nil,
            eventNumber: 0, clickCount: 1, pressure: 1),
              let up = NSEvent.mouseEvent(
                  with: .leftMouseUp, location: windowPoint, modifierFlags: [],
                  timestamp: now + 0.05, windowNumber: window.windowNumber, context: nil,
                  eventNumber: 1, clickCount: 1, pressure: 1) else { return false }
        window.makeKeyAndOrderFront(nil)
        NSApp.sendEvent(down)
        NSApp.sendEvent(up)
        return true
    }

    /// HID CGEvent press at an arbitrary point in `host` bounds (global coords).
    @discardableResult
    static func cgClick(host: NSView, pointInHost: NSPoint) -> Bool {
        guard let window = host.window,
              let screen = window.screen ?? NSScreen.main else { return false }
        let windowPoint = host.convert(pointInHost, to: nil)
        let cocoaScreen = window.convertPoint(toScreen: windowPoint)
        let primaryHeight = NSScreen.screens.first?.frame.height ?? screen.frame.height
        let cgPoint = CGPoint(x: cocoaScreen.x, y: primaryHeight - cocoaScreen.y)
        guard let source = CGEventSource(stateID: .hidSystemState) else { return false }
        let move = CGEvent(mouseEventSource: source, mouseType: .mouseMoved,
                           mouseCursorPosition: cgPoint, mouseButton: .left)
        let down = CGEvent(mouseEventSource: source, mouseType: .leftMouseDown,
                           mouseCursorPosition: cgPoint, mouseButton: .left)
        let up = CGEvent(mouseEventSource: source, mouseType: .leftMouseUp,
                         mouseCursorPosition: cgPoint, mouseButton: .left)
        move?.post(tap: .cghidEventTap)
        down?.post(tap: .cghidEventTap)
        up?.post(tap: .cghidEventTap)
        return true
    }

    static func doubleValue(_ s: String) -> Double {
        Double(s.trimmingCharacters(in: .whitespacesAndNewlines)) ?? .nan
    }

    struct LabelValue { let label: String; let value: String }

    static func labelValues(inJson json: String) -> [LabelValue] {
        guard let data = json.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) else { return [] }
        var out: [LabelValue] = []
        func walk(_ node: Any) {
            if let dict = node as? [String: Any] {
                if let label = dict["label"] as? String, let raw = dict["value"] {
                    let value: String
                    if let s = raw as? String { value = s }
                    else if let n = raw as? NSNumber { value = n.stringValue }
                    else { value = String(describing: raw) }
                    out.append(LabelValue(label: label, value: value))
                }
                for value in dict.values { walk(value) }
            } else if let arr = node as? [Any] {
                for item in arr { walk(item) }
            }
        }
        walk(obj)
        return out
    }

    static func provenanceSummary(inJson json: String) -> [[String: Any]] {
        guard let data = json.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data),
              let dict = obj as? [String: Any],
              let prov = dict["provenance"] as? [[String: Any]] else { return [] }
        return prov.map { p in
            [
                "label": p["label"] ?? NSNull(),
                "island_id": p["island_id"] ?? NSNull(),
                "entity": p["entity"] ?? NSNull(),
                "field": p["field"] ?? NSNull(),
                "matched_rows": p["matched_rows"] ?? NSNull(),
                "window": p["window"] ?? NSNull(),
            ] as [String: Any]
        }
    }

    static func evidenceDirectory() -> URL {
        if let override = ProcessInfo.processInfo.environment["HOLM_EVIDENCE_DIR"], !override.isEmpty {
            let url = URL(fileURLWithPath: override, isDirectory: true)
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            return url
        }
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-g24-evidence-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    static func writeEvidence(_ evidence: [String: Any], directory: URL) {
        let jsonURL = directory.appendingPathComponent("g24-app-evidence.json")
        do {
            let data = try JSONSerialization.data(withJSONObject: evidence, options: [.prettyPrinted, .sortedKeys])
            try data.write(to: jsonURL)
        } catch {
            print("G24_EVIDENCE_JSON_WRITE_ERROR: \(error)")
        }
        var log = "# G24 real App pin-confirm evidence\n\n"
        log += "layer: \(evidence["layer"] ?? "")\n"
        log += "apply_mechanism: \(evidence["apply_mechanism"] ?? "")\n"
        log += "preview_id: \(evidence["preview_id"] ?? "")\n"
        if let checks = evidence["checks"] as? [String] {
            log += "\n## Checks\n" + checks.joined(separator: "\n") + "\n"
        }
        try? log.write(to: directory.appendingPathComponent("g24-app-evidence.log"), atomically: true, encoding: .utf8)
    }

    func pump(_ seconds: TimeInterval) {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            RunLoop.main.run(until: Date().addingTimeInterval(0.02))
        }
    }

    func waitUntil(timeout: TimeInterval, condition: @escaping () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(nanoseconds: 30_000_000)
            pump(0.03)
        }
        return condition()
    }
}

/// Minimal raw-SQLite reader for the exact storage readback the task requires.
private final class G24Sqlite {
    private var handle: OpaquePointer?

    init(path: String) throws {
        let rc = sqlite3_open(path, &handle)
        guard rc == SQLITE_OK else {
            throw NSError(domain: "G24Sqlite", code: Int(rc),
                          userInfo: [NSLocalizedDescriptionKey: "sqlite open failed rc=\(rc)"])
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
        guard sqlite3_step(stmt) == SQLITE_ROW, let c = sqlite3_column_text(stmt, 0) else { return nil }
        return String(cString: c)
    }

    func rows(_ sql: String) -> [[String: String?]] {
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(handle, sql, -1, &stmt, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_finalize(stmt) }
        let count = sqlite3_column_count(stmt)
        var names: [String] = []
        for i in 0..<count {
            if let c = sqlite3_column_name(stmt, i) { names.append(String(cString: c)) }
            else { names.append("col\(i)") }
        }
        var out: [[String: String?]] = []
        while sqlite3_step(stmt) == SQLITE_ROW {
            var row: [String: String?] = [:]
            for i in 0..<count {
                if sqlite3_column_type(stmt, i) == SQLITE_NULL {
                    row[names[Int(i)]] = nil
                } else if let c = sqlite3_column_text(stmt, i) {
                    row[names[Int(i)]] = String(cString: c)
                }
            }
            out.append(row)
        }
        return out
    }
}
#endif
