#if os(macOS)
import AppKit
import HolmKit
import SwiftUI
import Testing
@testable import HolmMacApp

/// App-level regression for the agent answer "white screen" (v100).
///
/// Root cause: the long answer `Text` in `AgentTalkBarView.answerCard` used
/// `.fixedSize(horizontal: false, vertical: true)`. During `NSHostingView`'s
/// window content-size-extrema pass SwiftUI measures the wrapping text at its
    /// per-glyph minimum width (~12–18 pt), where a 334-character reply demands
/// several thousand points of height. Vertical `fixedSize` turns that ideal
/// height into a hard, non-compressible `contentMinSize.height`, so AppKit
/// grows the window (observed > 5400 pt, and ~9280 pt in the live app). The
/// extreme geometry pushes the layer tree into the white/displaced render and
/// the process eventually dies. Removing the vertical `fixedSize` keeps the
/// text fully wrapped at a sane width while letting its minimum stay one line.
///
/// These tests drive the REAL `HolmMacRootView` + real `LiveHolmEngineClient`
/// + real SQLite (isolated temp directory) with a deterministic streaming
/// transport replaying the captured "我最近在做什么" reply. They assert, for
/// both a normal island and a new-island draft:
///   1. the answer completes and its text is present;
///   2. window/host/content-min geometry stays bounded (the regression guard);
///   3. the sidebar `NSOutlineView` is populated, selected and interactive;
///   4. the canvas/answer region paints real ink (no white screen);
///   5. user + assistant messages and the island are durable in SQLite.
@Suite("Agent blank-screen E2E regression", .serialized)
@MainActor
struct AgentBlankScreenRegressionTests {

    // MARK: - Synthetic replay fixture (shaped like the captured incident)
    // Fictional placeholder ledger / caffeine / exercise data only; no
    // real session, amount, note, date or message is reproduced. The
    // body is pinned to exactly 334 Swift graphemes to preserve the
    // original geometry-driven layout shape.
    static let canonicalAnswer = """
    我再帮你看了一遍（包括你当前所在的「合成规则试行」岛和待办），答案基本一样，但补充两点：

    **近 7 天你实际在做的事**
    - ☕ 记咖啡因：两杯示例拿铁，各 80mg
    - 💰 记账：交通 50 元、餐饮 10 元（占位）
    - 🏋️ 健身：合成力量训练 30 分钟打卡 1 次
    - 🛠 折腾结构：几个演示岛升级到新版结构，来回切换了单列/双列布局

    **两个「空的」地方**
    - 「合成规则试行」岛：一条 rule_check 都还没有，14 天印章是空白的
    - 待办列表：空的，没有未完成事项

    所以整体看，你最近更像是在**搭台子、调布局**，而不是在持续记录内容。要不要我把这 14 天试行从今天第 1 天开起来？或者告诉我你今天的情况，我直接帮你落一条新记录。
    """

    static let prompt = "我最近在做什么"
    static let islandId = "temp_rule_lab"

    // Geometry ceilings. The pre-fix run produced contentMin height ≈ 5434 pt
    // and a window ≈ 5486 pt (live app ≈ 9280 pt). Post-fix values are ~107 pt
    // and ~804 pt. The ceilings sit far between the two.
    static let maxContentMinHeight: CGFloat = 600
    static let maxWindowHeight: CGFloat = 2000
    static let maxHostHeight: CGFloat = 1400

    // MARK: - Tests

    @Test("Normal island: long answer keeps sidebar/canvas alive and persists")
    func normalIslandAnswerDoesNotBlankScreen() async throws {
        let result = try await runScenario(precondition: .normalIsland)

        // 1. Answer completed.
        #expect(result.answer != nil, "answer should finish with text")
        #expect(result.answer?.contains("近 7 天") == true)
        #expect(result.transportCalls == 1)
        #expect(result.isRunning == false)

        // 2. Bounded geometry — the precise root-cause invariant.
        #expect(result.maxContentMinHeight < Self.maxContentMinHeight,
                "contentMin height ballooned to \(result.maxContentMinHeight)")
        #expect(result.maxWindowHeight < Self.maxWindowHeight,
                "window height ballooned to \(result.maxWindowHeight)")
        #expect(result.maxHostHeight < Self.maxHostHeight,
                "host height ballooned to \(result.maxHostHeight)")

        // 3. Sidebar populated + selected + interactive.
        try assertSidebarInteractive(result, draft: false)

        // 4. Canvas/answer paints ink (not a white screen).
        #expect(result.detailInkRatio > 0.004,
                "detail column ink ratio too low: \(result.detailInkRatio)")
        #expect(result.wholeInkRatio > 0.01,
                "whole window ink ratio too low: \(result.wholeInkRatio)")

        // 5. Durable persistence in a freshly reopened DB connection.
        try await assertPersisted(dbPath: result.dbPath, expectDraftSession: false)
    }

    @Test("New-island draft: long answer keeps sidebar/canvas alive and persists")
    func newIslandDraftAnswerDoesNotBlankScreen() async throws {
        let result = try await runScenario(precondition: .newIslandDraft)

        // 1. Answer completed (rendered via the still-mounted island topBar and
        // the shaper transcript in the inspector).
        #expect(result.answer != nil, "answer should finish with text in draft mode")
        #expect(result.answer?.contains("近 7 天") == true)
        #expect(result.transportCalls == 1)
        #expect(result.isRunning == false)

        // Draft precondition state.
        #expect(result.draftId != nil)
        #expect(result.isShaperPresented == true)
        #expect(result.sidebarSelectionIsDraft == true)

        // 2. Bounded geometry.
        #expect(result.maxContentMinHeight < Self.maxContentMinHeight,
                "draft contentMin height ballooned to \(result.maxContentMinHeight)")
        #expect(result.maxWindowHeight < Self.maxWindowHeight,
                "draft window height ballooned to \(result.maxWindowHeight)")
        #expect(result.maxHostHeight < Self.maxHostHeight,
                "draft host height ballooned to \(result.maxHostHeight)")

        // 3. Sidebar shows the draft row, selected and interactive.
        try assertSidebarInteractive(result, draft: true)

        // 4. Canvas/shaper paints ink.
        #expect(result.detailInkRatio > 0.004,
                "draft detail ink ratio too low: \(result.detailInkRatio)")
        #expect(result.wholeInkRatio > 0.01,
                "draft whole ink ratio too low: \(result.wholeInkRatio)")

        // 5. Messages survive; seeded island data intact.
        try await assertPersisted(dbPath: result.dbPath, expectDraftSession: true)

        // Clean up the draft so it cannot leak into later state.
        if let draftId = result.draftId {
            await result.model.discardNewIslandDraft(draftId)
        }
    }

    // MARK: - Scenario driver

    enum Precondition { case normalIsland, newIslandDraft }

    struct ScenarioResult {
        let model: HolmAppModel
        let dbPath: String
        let answer: String?
        let isRunning: Bool
        let transportCalls: Int
        let draftId: String?
        let isShaperPresented: Bool
        let sidebarSelectionIsDraft: Bool
        let restingIslandId: String?
        let maxContentMinHeight: CGFloat
        let maxWindowHeight: CGFloat
        let maxHostHeight: CGFloat
        let detailInkRatio: Double
        let wholeInkRatio: Double
        let sidebarInkRatio: Double
        let outlineRowCount: Int
        let outlineSelectedRows: Int
        let outlineSelectedRowHeight: CGFloat
        let selectionInteractionWorked: Bool
        let selectionAfterProbe: String
        let canvasInputFound: Bool
        let canvasInputEnabled: Bool
        let pngPath: String
        let outlinePngPath: String?
    }

    func runScenario(precondition: Precondition) async throws -> ScenarioResult {
        try? FileManager.default.createDirectory(
            at: URL(fileURLWithPath: "/tmp/holm-img"), withIntermediateDirectories: true)
        let trace = FileLogger(url: URL(fileURLWithPath: "/tmp/holm-img/regress-run.log"))
        trace.log("SCENARIO \(precondition) start")

        let transport = ScriptedAgentTransport(answer: Self.canonicalAnswer)
        let (model, dbPath) = try await makeModel(transport: transport)
        let prevBuiltIn = model.builtInAIFrontStageEnabled
        let prevDismissed = model.mcpQuickstartDismissed
        model.builtInAIFrontStageEnabled = true
        model.mcpQuickstartDismissed = true
        defer {
            model.builtInAIFrontStageEnabled = prevBuiltIn
            model.mcpQuickstartDismissed = prevDismissed
        }
        trace.log("model ready db=\(dbPath)")

        var draftId: String?
        if precondition == .newIslandDraft {
            await model.openShaperForNewIsland()
            draftId = model.activeNewIslandDraftId
            try #require(draftId != nil, "new-island draft should be created")
            trace.log("draft opened id=\(draftId ?? "?") shaper=\(model.isShaperPresented)")
        }

        let (window, host) = makeWindow(root: HolmMacRootView(appModel: model))
        defer { window.orderOut(nil); window.close() }

        pump(0.7)
        host.layoutSubtreeIfNeeded()
        trace.log("initial win=\(Int(window.frame.height)) host=\(Int(host.bounds.height)) minH=\(Int(window.contentMinSize.height))")

        // Submit exactly as the visible macOS topBar does: against the current
        // island (opening a draft does not change store.currentIslandId).
        model.agentController.submit(islandId: model.store.currentIslandId,
                                     explicitPrompt: Self.prompt)

        var maxMinH: CGFloat = window.contentMinSize.height
        var maxWinH: CGFloat = window.frame.height
        var maxHostH: CGFloat = host.bounds.height

        for i in 0..<240 {
            try? await Task.sleep(nanoseconds: 20_000_000)
            pump(0.02)
            let minH = window.contentMinSize.height
            if minH > maxMinH { maxMinH = minH }
            if window.frame.height > maxWinH { maxWinH = window.frame.height }
            if host.bounds.height > maxHostH { maxHostH = host.bounds.height }
            if i % 12 == 0 {
                trace.log("live \(i) run=\(model.agentController.isRunning) ans=\(model.agentController.lastAnswerText?.count ?? -1) minH=\(Int(minH)) winH=\(Int(window.frame.height)) hostH=\(Int(host.bounds.height))")
            }
            if !model.agentController.isRunning, model.agentController.lastAnswerText != nil {
                break
            }
        }

        // Let finalization / expand transition settle and paint.
        pump(1.0)
        host.layoutSubtreeIfNeeded()
        // A couple more extrema reads after settle.
        if window.contentMinSize.height > maxMinH { maxMinH = window.contentMinSize.height }
        if window.frame.height > maxWinH { maxWinH = window.frame.height }
        if host.bounds.height > maxHostH { maxHostH = host.bounds.height }
        trace.log("done maxMinH=\(maxMinH) maxWinH=\(maxWinH) maxHostH=\(maxHostH) ans=\(model.agentController.lastAnswerText?.count ?? -1)")

        // Locate sidebar outline.
        let outline = findOutline(in: host)
        let rowCount = outline?.numberOfRows ?? -1
        let selectedCount = outline?.selectedRowIndexes.count ?? -1
        let selectedRow = outline?.selectedRow ?? -1
        let selectedRect = (outline != nil && selectedRow >= 0) ? outline!.rect(ofRow: selectedRow) : .zero
        trace.log("outline rows=\(rowCount) selected=\(selectedCount) row=\(selectedRow) rect=\(Int(selectedRect.width))x\(Int(selectedRect.height)) in=\(outline?.bounds ?? .zero)")

        // Bitmaps + ink metrics.
        let stem = precondition == .normalIsland ? "normal" : "draft"
        let pngPath = "/tmp/holm-img/regress-\(stem)-final.png"
        var wholeInk = 0.0
        var detailInk = 0.0
        if let rep = bitmapRep(host) {
            writePNG(rep, path: pngPath)
            wholeInk = inkRatio(rep, xMinPoint: 0, xMaxPoint: rep.size.width)
            // Sidebar column is ~250 pt wide; measure the detail/canvas strip.
            let detailX: CGFloat = 250
            if rep.size.width > detailX {
                detailInk = inkRatio(rep, xMinPoint: detailX, xMaxPoint: rep.size.width)
            }
            trace.log("ink whole=\(String(format: "%.4f", wholeInk)) detail=\(String(format: "%.4f", detailInk)) size=\(Int(rep.size.width))x\(Int(rep.size.height))")
        }

        // NOTE: the hosting-view cacheDisplay PNG above is the authoritative
        // ink capture; the layer-backed NSOutlineView is captured separately
        // because superview caching can omit its layer content.

        // Capture the outline view's own bitmap (best-effort sidebar ink).
        var sidebarInk = 0.0
        var outlinePng: String?
        if let outline {
            outline.layoutSubtreeIfNeeded()
            if let orep = bitmapRep(outline), orep.size.width > 0, orep.size.height > 0 {
                sidebarInk = inkRatio(orep, xMinPoint: 0, xMaxPoint: orep.size.width)
                let p = "/tmp/holm-img/regress-\(stem)-sidebar.png"
                writePNG(orep, path: p)
                outlinePng = p
                trace.log("sidebar ink=\(String(format: "%.4f", sidebarInk)) size=\(Int(orep.size.width))x\(Int(orep.size.height))")
            }
        }

        // Capture the settled reply BEFORE the interaction probe switches
        // islands: selectIsland -> agentController.switchIsland can replace
        // the controller's active-answer state.
        let settledAnswer = model.agentController.lastAnswerText
        let settledRunning = model.agentController.isRunning

        // Canvas interactivity: the route's primary prompt composer must still
        // exist and be enabled after the long reply (the white-screen failure
        // left the whole content layer unusable). On a real island this is the
        // arena talk bar; on a merged blank new-island draft (91a791b gate)
        // the arena talk bar is intentionally unmounted and the draft's composer
        // lives in the 塑岛/Shaper inspector (compact placeholder variant).
        let allFields = allTextFields(in: host)
        trace.log("text fields after answer: \(allFields.map { "\($0.placeholder)[enabled=\($0.enabled)]" })")
        let inputField = findPromptField(in: host)
        let canvasInputFound = inputField != nil
        let canvasInputEnabled = inputField?.isEnabled ?? false
        trace.log("canvas input found=\(canvasInputFound) enabled=\(canvasInputEnabled)")

        // Snapshot the settled post-reply selection/precondition state BEFORE the
        // interaction probe drives the outline to another row. The probe routes
        // through the real `List(selection:)` binding, whose setter spawns a
        // fire-and-forget `Task { selectIsland(...) }`; a stale selection write
        // can land after a later programmatic restore, so the post-probe model
        // state is not a stable assertion target. The state immediately after the
        // answer is exactly what the white-screen incident left the user with.
        let restingShaperPresented = model.isShaperPresented
        let restingSelection = model.sidebarSelection
        let restingIsDraft: Bool = {
            if case .newIslandDraft = restingSelection { return true }
            return false
        }()
        let restingIslandId: String? = {
            if case .island(let id) = restingSelection { return id }
            return nil
        }()
        trace.log("resting selection=\(String(describing: restingSelection)) shaper=\(restingShaperPresented)")

        // Real interaction probe: walk outline rows until a selectable island
        // row propagates through the SwiftUI List(selection:) binding into the
        // model. The first rows are disabled overview buttons (Today/Routines)
        // and section headers, so a hard-coded row index is unreliable.
        var interactionWorked = false
        var selectionAfterProbe = "n/a"
        var probeRow = -1
        if let outline, outline.numberOfRows > 1 {
            let baseline = model.sidebarSelection
            let baselineIsland: String? = {
                if case .island(let id) = baseline { return id }
                return nil
            }()
            for row in 0..<outline.numberOfRows {
                if outline.selectedRowIndexes.contains(row) { continue }
                outline.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
                outline.layoutSubtreeIfNeeded()
                try? await Task.sleep(nanoseconds: 50_000_000)
                pump(0.12)
                await Task.yield()
                pump(0.10)
                let sel = model.sidebarSelection
                selectionAfterProbe = String(describing: sel)
                trace.log("probe row=\(row) selectedRow=\(outline.selectedRow) sel=\(selectionAfterProbe)")
                if case .island(let id) = sel, id != baselineIsland {
                    interactionWorked = true
                    probeRow = row
                    break
                }
            }
            trace.log("interaction worked=\(interactionWorked) probeRow=\(probeRow) after=\(selectionAfterProbe)")
            // Let the binding's async selection tasks drain so the local model is
            // quiescent before persistence/cleanup. We deliberately do NOT restore
            // the precondition here: the draft/island assertions use the stable
            // pre-probe snapshot, and this scenario's model + temp DB are discarded.
            pump(0.4)
            host.layoutSubtreeIfNeeded()
        }

        let calls = await transport.callCount()
        let result = ScenarioResult(
            model: model,
            dbPath: dbPath,
            answer: settledAnswer,
            isRunning: settledRunning,
            transportCalls: calls,
            draftId: draftId,
            isShaperPresented: restingShaperPresented,
            sidebarSelectionIsDraft: restingIsDraft,
            restingIslandId: restingIslandId,
            maxContentMinHeight: maxMinH,
            maxWindowHeight: maxWinH,
            maxHostHeight: maxHostH,
            detailInkRatio: detailInk,
            wholeInkRatio: wholeInk,
            sidebarInkRatio: sidebarInk,
            outlineRowCount: rowCount,
            outlineSelectedRows: selectedCount,
            outlineSelectedRowHeight: selectedRect.height,
            selectionInteractionWorked: interactionWorked,
            selectionAfterProbe: selectionAfterProbe,
            canvasInputFound: canvasInputFound,
            canvasInputEnabled: canvasInputEnabled,
            pngPath: pngPath,
            outlinePngPath: outlinePng
        )
        return result
    }

    // MARK: - Sidebar assertions + interaction

    func assertSidebarInteractive(_ r: ScenarioResult, draft: Bool) throws {
        #expect(r.outlineRowCount >= 9, "sidebar should list the 9 seeded islands + actions, got \(r.outlineRowCount)")
        #expect(r.outlineSelectedRows == 1, "exactly one sidebar row selected, got \(r.outlineSelectedRows)")
        #expect(r.outlineSelectedRowHeight > 8, "selected row should have a real laid-out height, got \(r.outlineSelectedRowHeight)")
        // The selected row must be on-screen within the outline (not collapsed/off-grid).
        #expect(r.outlineSelectedRowHeight > 0)
        // The outline must be genuinely interactive: moving the selection to
        // another island row drives the model's sidebar selection binding.
        #expect(r.selectionInteractionWorked,
                "sidebar selection did not follow an outline row change; probe landed on \(r.selectionAfterProbe)")
        // The canvas talk-bar input must remain present and enabled.
        #expect(r.canvasInputFound, "talk-bar prompt field should exist after the answer")
        #expect(r.canvasInputEnabled, "talk-bar prompt field should stay enabled after the answer")

        // The settled post-reply selection must still be the precondition row
        // (captured before the interaction probe navigated away).
        if draft {
            #expect(r.sidebarSelectionIsDraft, "draft row should be the sidebar selection after the reply")
        } else {
            #expect(r.restingIslandId == Self.islandId,
                    "expected normal island \(Self.islandId) selected after the reply, got \(String(describing: r.restingIslandId))")
        }
    }

    // MARK: - Persistence

    func assertPersisted(dbPath: String, expectDraftSession: Bool) async throws {
        // Reopen a brand-new connection to prove durability to disk.
        let reopened = try LiveHolmEngineClient(dbPath: dbPath)
        let islands = try await reopened.listIslands()
        #expect(islands.contains { $0.islandId == Self.islandId },
                "seeded island must survive in SQLite (count=\(islands.count))")
        #expect(islands.count >= 9, "expected all seeded islands, got \(islands.count)")

        // The FFI session listing is keyed by island; the live UI always lists
        // per-island. Merge the concrete-island result with the nil ("all")
        // result and de-duplicate so the assertion is robust to either filter.
        let byIsland = try await reopened.listAgentSessions(islandId: Self.islandId, limit: 50)
        let allSessions = (try? await reopened.listAgentSessions(islandId: nil, limit: 200)) ?? []
        var seen = Set<String>()
        let sessions = (byIsland + allSessions).filter { seen.insert($0.sessionId).inserted }
        FileLogger(url: URL(fileURLWithPath: "/tmp/holm-img/regress-persist.log")).log(
            "reopened sessions byIsland=\(byIsland.count) all=\(allSessions.count) merged=\(sessions.count)")
        var foundUser = false
        var foundAssistant = false
        for session in sessions {
            let messages = try await reopened.listAgentMessages(sessionId: session.sessionId)
            if messages.contains(where: { $0.role == "user" && $0.contentText.contains(Self.prompt) }) {
                foundUser = true
            }
            if messages.contains(where: { $0.role == "assistant" && $0.contentText.contains("近 7 天") }) {
                foundAssistant = true
            }
        }
        #expect(foundUser, "user prompt should be persisted")
        #expect(foundAssistant, "assistant answer should be persisted")
    }

    // MARK: - Harness helpers

    func makeModel(transport: ScriptedAgentTransport) async throws -> (HolmAppModel, String) {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_blank_regress_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        let dbPath = tmp.appendingPathComponent("holm.sqlite").path
        let engine = try LiveHolmEngineClient(dbPath: dbPath)
        for seedName in HolmSeedLoader.lifeStarterSeedNames + HolmSeedLoader.classicSeedNames {
            _ = try await engine.installSeedIfEmpty(seedJson: HolmSeedLoader.loadSeedJson(named: seedName))
        }
        let model = HolmAppModel(engineClient: engine, agentTransport: transport)
        model.agentController.isModelReadyProvider = { true }
        await model.store.loadIslands()
        await model.selectIsland(Self.islandId)
        return (model, dbPath)
    }

    func makeWindow(root: some View, width: CGFloat = 1080, height: CGFloat = 720)
    -> (NSWindow, NSHostingView<AnyView>) {
        let window = NSWindow(
            contentRect: NSRect(x: 120, y: 120, width: width, height: height),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        let host = NSHostingView(rootView: AnyView(root))
        host.frame = NSRect(x: 0, y: 0, width: width, height: height)
        window.contentView = host
        window.makeKeyAndOrderFront(nil)
        return (window, host)
    }

    func pump(_ seconds: TimeInterval) {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            RunLoop.main.run(until: Date().addingTimeInterval(0.02))
        }
    }

    func findOutline(in view: NSView) -> NSOutlineView? {
        if let outline = view as? NSOutlineView { return outline }
        for child in view.subviews {
            if let outline = findOutline(in: child) { return outline }
        }
        return nil
    }

    /// Finds the primary prompt composer by its localized placeholder text.
    ///
    /// The arena talk bar uses the sample placeholders ("记一笔…" /
    /// "跨岛提问…"), while the compact/floating composer reused by the
    /// blank-draft 塑岛 (Shaper) inspector uses the "记一条，或问点什么…"
    /// variant (and the new-island Shaper prompt uses "描述你想创建的小岛…").
    /// Matching the whole composer family keeps this assertion meaningful on
    /// both routes after the blank-draft canvas gate landed.
    func findPromptField(in view: NSView) -> NSTextField? {
        let composerTokens = [
            "记一笔", "跨岛提问", "记一条", "问点什么", "描述你想创建", "描述你想调整",
            "Log a note", "Log to", "ask anything", "Ask anything", "Describe",
        ]
        if let field = view as? NSTextField,
           let placeholder = field.placeholderString,
           composerTokens.contains(where: { placeholder.contains($0) }) {
            return field
        }
        for child in view.subviews {
            if let field = findPromptField(in: child) { return field }
        }
        return nil
    }

    /// Enumerates every text field in the hierarchy (diagnostic trace only).
    func allTextFields(in view: NSView) -> [(placeholder: String, enabled: Bool)] {
        var out: [(String, Bool)] = []
        if let field = view as? NSTextField {
            out.append((field.placeholderString ?? "<no-placeholder>", field.isEnabled))
        }
        for child in view.subviews {
            out.append(contentsOf: allTextFields(in: child))
        }
        return out
    }

    func bitmapRep(_ view: NSView) -> NSBitmapImageRep? {
        guard view.bounds.width > 1, view.bounds.height > 1 else { return nil }
        guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return nil }
        view.cacheDisplay(in: view.bounds, to: rep)
        return rep
    }

    func writePNG(_ rep: NSBitmapImageRep, path: String) {
        guard let data = rep.representation(using: .png, properties: [:]) else { return }
        try? data.write(to: URL(fileURLWithPath: path))
    }

    /// Fraction of pixels in the vertical strip [xMinPoint, xMaxPoint] that are
    /// "ink": dark luminance or saturated color (as opposed to near-white fill).
    func inkRatio(_ rep: NSBitmapImageRep, xMinPoint: CGFloat, xMaxPoint: CGFloat) -> Double {
        guard let cg = rep.cgImage,
              let data = cg.dataProvider?.data,
              let ptr = CFDataGetBytePtr(data) else { return 0 }
        let bytesPerRow = cg.bytesPerRow
        let bpp = cg.bitsPerPixel / 8
        guard bpp >= 3 else { return 0 }
        let scaleX = CGFloat(cg.width) / max(rep.size.width, 1)
        let x0 = max(0, Int(xMinPoint * scaleX))
        let x1 = min(cg.width, Int(xMaxPoint * scaleX))
        guard x1 > x0 else { return 0 }

        var ink = 0
        var total = 0
        for y in 0..<cg.height {
            let row = ptr.advanced(by: y * bytesPerRow)
            for x in x0..<x1 {
                let i = x * bpp
                // Bitmap is typically RGBA or BGRA; use max channel for a
                // robust luminance independent of channel order.
                let c0 = Int(row[i]); let c1 = Int(row[i + 1]); let c2 = Int(row[i + 2])
                let r: Int, g: Int, b: Int
                if cg.bitmapInfo.byteOrder == .order32Little {
                    // BGRA on little-endian.
                    b = c0; g = c1; r = c2
                } else {
                    r = c0; g = c1; b = c2
                }
                let lum = (0.2126 * Double(r) + 0.7152 * Double(g) + 0.0722 * Double(b)) / 255.0
                let mx = max(r, g, b), mn = min(r, g, b)
                let saturation = Double(mx - mn) / 255.0
                if lum < 0.80 || saturation > 0.18 { ink += 1 }
                total += 1
            }
        }
        return total > 0 ? Double(ink) / Double(total) : 0
    }
}

// MARK: - Scripted transport

/// Deterministic streaming `AgentTransporting` replaying one fixed reply.
final actor ScriptedAgentTransport: AgentTransporting {
    let isConfigured: Bool
    let supportsVision: Bool = true
    let forceJsonProtocol: Bool = false

    struct Script: Sendable {
        let response: AgentChatResponse
        let chunkSize: Int
        let chunkDelayNs: UInt64
    }

    private var scripts: [Script]
    private var requests: [AgentChatRequestParams] = []

    init(scripts: [Script], isConfigured: Bool = true) {
        self.scripts = scripts
        self.isConfigured = isConfigured
    }

    init(answer: String, chunkSize: Int = 24, chunkDelayMs: UInt64 = 6) {
        self.scripts = [Script(
            response: AgentChatResponse(text: answer),
            chunkSize: chunkSize,
            chunkDelayNs: chunkDelayMs * 1_000_000
        )]
        self.isConfigured = true
    }

    func callCount() -> Int { requests.count }

    func send(
        request: AgentChatRequestParams,
        onTextDelta: @escaping @Sendable (String) async -> Void
    ) async throws -> AgentChatResponse {
        requests.append(request)
        let script = scripts.isEmpty
            ? Script(response: AgentChatResponse(text: ""), chunkSize: 1, chunkDelayNs: 0)
            : scripts.removeFirst()

        let text = script.response.text
        if !text.isEmpty {
            let chars = Array(text)
            var idx = 0
            while idx < chars.count {
                let end = min(idx + max(1, script.chunkSize), chars.count)
                await onTextDelta(String(chars[idx..<end]))
                idx = end
                if script.chunkDelayNs > 0 {
                    try? await Task.sleep(nanoseconds: script.chunkDelayNs)
                }
            }
        }
        return script.response
    }
}

// MARK: - Tiny file logger (survives a SIGTRAP that truncates stdout)

struct FileLogger {
    let url: URL
    func log(_ s: String) {
        let line = "\(Date().timeIntervalSince1970) \(s)\n"
        if let h = try? FileHandle(forWritingTo: url) {
            h.seekToEndOfFile()
            h.write(Data(line.utf8))
            try? h.close()
        } else {
            try? line.data(using: .utf8)?.write(to: url)
        }
    }
}
#endif
