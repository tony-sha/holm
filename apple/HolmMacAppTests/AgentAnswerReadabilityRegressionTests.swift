#if os(macOS)
import AppKit
import HolmKit
import SwiftUI
import Testing
@testable import HolmMacApp

/// Item 77: long agent answer must stay fully readable in the DEFAULT
/// 1226x994 window. The f4c8694 fix stopped the window-growth white screen,
/// but an 816-character reply was still vertically compressed and SwiftUI
/// tail-truncated it with an ellipsis (last ~2 paragraphs unreachable), and
/// raw `**bold**` markers were shown. This suite pins:
///   * window / content-min / host geometry stays bounded at 1226x994;
///   * the answer body is a bounded scroll region whose document is taller
///     than its viewport and can scroll the final paragraph into view;
///   * the rendered answer contains no raw `**` markers (bold is rendered);
///   * an expand/collapse entry grows the body to its tall cap and back;
///   * the X collapse entry flips the controller to the collapsed capsule;
///   * sidebar selection and the island canvas remain interactive;
///   * the answer is persisted.
@Suite("Agent long-answer readability (Item 77)", .serialized)
@MainActor
struct AgentAnswerReadabilityRegressionTests {

    /// Synthetic replay fixture shaped like the captured 2026-12-23
    /// incident. Every amount, caffeine value, date, note and island
    /// name below is fictional placeholder data; it is NOT copied from
    /// any real session, message id or ledger record. The text keeps
    /// the original paragraph / heading / bold / list shape so the
    /// readability and geometry regression still exercises the same
    /// layout. Character count is pinned to exactly 816 by the test.
    static let answer816 = """
    这一两周的合成演练记录集中在 4 个演示小岛上，其余 5 个演示小岛也一并说明（以下全部为虚构占位数据，不对应任何真实记录）：

    **合成日常记账（最近最活跃，8 条演示动态）**
    - 本周只造了 4 笔占位餐饮：周一合成早餐 10.0、周二演示咖啡 10.0、周三示例午餐 20.0；另有一笔凌晨补录的「示例午餐」1.0。还有一笔交通类「演示通勤」50.0。
    - 这些金额都是刻意取整的占位数字，单笔多为十来块；交通这笔通勤是演示里最大的一笔支出，仅用于版式回归。
    - 另外预置了 1 笔下一周的 66.0 元「合成晚餐」，被归到了下周分组，便于验证跨周分组哦。
    - 结构也演练过：周二把预算水位调到 3000（仍处于预览待确认），演示小岛升级到新版结构。

    **合成咖啡因雷达（6 条，动得最频繁）**
    - 时间线是：周一示例拿铁 80mg → 周二占位咖啡 25mg → 周三 15mg → 周四拿铁 35mg → 周五又一杯示例拿铁 80mg → 周六合成美式 50mg。
    - 整体每天一杯、摄入量偏温和，大多在 15–50mg；只有示例拿铁那天到 80mg，周五那天是两杯（35+80）。

    **合成习惯与健身打卡（3 条动态，内容偏少）**
    - 只有周一一次「合成力量训练」30 分钟打卡，之后这一周没有新打卡——这里像是演练中断了，是忘了记还是停练了？

    **合成个人说明书（2 条）**
    - 你在周二连续调整了几次页面布局（双列 → 单列来回切），看起来在反复调整排版，还没有记下内容性条目。

    **其它 5 个演示小岛**：合成日志、演示试验台、合成规则试行、交接岛、物品余生、合成说明书这些目前都还是空的，没有记录也没有待办；全部演示小岛的待办清单目前是空的，也没有设提醒。

    最后说明：记账和咖啡因的条目备注都写着「合成测试数据」，包括下周那笔 66.0。如果只是演练用的，要不要我帮你清掉，只保留正式的记录？
    """

    static let prompt = "我最近在做什么？请根据我最近的小岛和记录，详细说说我最近在忙什么、进展如何。"
    static let islandId = "temp_rule_lab"
    static let lastParagraph = "要不要我帮你清掉，只保留正式的记录？"
    static let defaultWidth: CGFloat = 1226
    static let defaultHeight: CGFloat = 994

    @Test("816-char answer is bounded, scrollable to the last paragraph, markdown-clean")
    func longAnswerReadableAtDefaultWindow() async throws {
        let diag = FileLogger(url: URL(fileURLWithPath: "/tmp/item77/diag2.log"))
        diag.log("=== item77 diag2 start ===")

        let transport = ScriptedAgentTransport(answer: Self.answer816, chunkSize: 32, chunkDelayMs: 2)
        let (model, dbPath) = try await makeModel(transport: transport)
        let prevBuiltIn = model.builtInAIFrontStageEnabled
        let prevDismissed = model.mcpQuickstartDismissed
        model.builtInAIFrontStageEnabled = true
        model.mcpQuickstartDismissed = true
        defer {
            model.builtInAIFrontStageEnabled = prevBuiltIn
            model.mcpQuickstartDismissed = prevDismissed
        }
        diag.log("model ready db=\(dbPath) answerChars=\(Self.answer816.count)")

        let (window, host) = makeWindow(root: HolmMacRootView(appModel: model),
                                        width: Self.defaultWidth, height: Self.defaultHeight)
        defer { window.orderOut(nil); window.close() }
        pump(0.8)
        host.layoutSubtreeIfNeeded()
        diag.log("initial win=\(Int(window.frame.width))x\(Int(window.frame.height)) host=\(Int(host.bounds.width))x\(Int(host.bounds.height)) min=\(Int(window.contentMinSize.width))x\(Int(window.contentMinSize.height))")

        model.agentController.submit(islandId: model.store.currentIslandId, explicitPrompt: Self.prompt)

        var maxMinH: CGFloat = window.contentMinSize.height
        var maxWinH: CGFloat = window.frame.height
        var maxHostH: CGFloat = host.bounds.height
        for _ in 0..<240 {
            try? await Task.sleep(nanoseconds: 20_000_000)
            pump(0.02)
            maxMinH = max(maxMinH, window.contentMinSize.height)
            maxWinH = max(maxWinH, window.frame.height)
            maxHostH = max(maxHostH, host.bounds.height)
            if !model.agentController.isRunning, model.agentController.lastAnswerText != nil { break }
        }
        pump(1.2)
        host.layoutSubtreeIfNeeded()
        maxMinH = max(maxMinH, window.contentMinSize.height)
        maxWinH = max(maxWinH, window.frame.height)
        maxHostH = max(maxHostH, host.bounds.height)
        diag.log("settled win=\(Int(window.frame.width))x\(Int(window.frame.height)) host=\(Int(host.bounds.width))x\(Int(host.bounds.height)) min=\(Int(window.contentMinSize.width))x\(Int(window.contentMinSize.height))")
        diag.log("maxMinH=\(maxMinH) maxWinH=\(maxWinH) maxHostH=\(maxHostH) ans=\(model.agentController.lastAnswerText?.count ?? -1)")

        // ---- Geometry invariants (no window growth / white screen) ----
        #expect(maxMinH < 620, "contentMin height ballooned to \(maxMinH)")
        #expect(maxWinH <= Self.defaultHeight + 4, "window height grew to \(maxWinH)")
        #expect(maxHostH <= Self.defaultHeight + 4, "host height grew to \(maxHostH)")

        // ---- Answer data complete ----
        let answer = model.agentController.lastAnswerText ?? ""
       #expect(Self.answer816.count == 816, "synthetic fixture drifted to \(Self.answer816.count) graphemes")
        #expect(answer.count == Self.answer816.count, "answer length \(answer.count) != \(Self.answer816.count)")
        #expect(answer.contains(Self.lastParagraph))

        // ---- Locate the bounded answer scroll region ----
        let answerScroll = findAnswerScroll(in: host)
        #expect(answerScroll != nil, "agentAnswerScroll not found in view hierarchy")
        guard let answerScroll else {
            dumpHierarchy(host, depth: 0, diag: diag)
            try await assertPersisted(dbPath: dbPath)
            return
        }
        answerScroll.layoutSubtreeIfNeeded()
        let doc = answerScroll.documentView
        let docH = doc?.bounds.height ?? 0
        let visH = answerScroll.contentView.bounds.height
        diag.log("answerScroll frame=\(Int(answerScroll.frame.width))x\(Int(answerScroll.frame.height)) docH=\(Int(docH)) visH=\(Int(visH)) docFlipped=\(doc?.isFlipped ?? false) docVisible=\(answerScroll.documentVisibleRect)")

        // The reply is long enough to overflow the compact cap.
        #expect(docH > visH + 4, "answer document \(docH) should exceed viewport \(visH); truncation may be back")

        // ---- Rendered text: full content + no raw markers + selection backing ----
        let field = findAnswerField(in: answerScroll)
        #expect(field != nil, "selectable answer text field missing inside answer scroll")
        if let field {
            let rendered = field.stringValue
            diag.log("answerField \(type(of: field)) len=\(rendered.count) hasStar=\(rendered.contains("*")) hasDoubleStar=\(rendered.contains("**")) tail=\(String(rendered.suffix(30)).replacingOccurrences(of: "\n", with: "\\n"))")
            #expect(rendered.contains(Self.lastParagraph), "rendered field missing final paragraph")
            #expect(!rendered.contains("**"), "raw ** markers visible in rendered answer")
            #expect(!rendered.contains("*"), "raw * marker visible in rendered answer")
            let boldRuns = countBoldRuns(field.attributedStringValue)
            diag.log("boldRuns=\(boldRuns)")
            #expect(boldRuns > 0, "expected bold runs from **bold** rendering")
        }
        let hasSelectionBacking = viewTreeContainsClass(answerScroll, nameContains: "SelectionTextField")
        diag.log("selectionBacking=\(hasSelectionBacking)")
        #expect(hasSelectionBacking, "text-selection backing (SelectionTextField) missing")

        // Always dump the concrete subview tree so we can locate the SwiftUI
        // expand/close controls by class/frame/title (hosted AX tree is empty
        // under swift-test).
        diag.log("---- concrete hierarchy (host) ----")
        dumpHierarchy(host, depth: 0, diag: diag)
        diag.log("---- end hierarchy ----")

        if let rep = bitmapRep(host) { writePNG(rep, path: "/tmp/item77/fix-1-compact.png") }
        if let srep = bitmapRep(answerScroll) { writePNG(srep, path: "/tmp/item77/fix-1-answer-scroll.png") }

        // ---- Scroll to the very bottom; final paragraph must be reachable + painted ----
        let beforeOffset = answerScroll.contentView.bounds.origin
        scrollToBottom(answerScroll)
        pump(0.5)
        host.layoutSubtreeIfNeeded()
        let docVisible = answerScroll.documentVisibleRect
        diag.log("after bottom scroll origin=\(beforeOffset) -> clipOrigin=\(answerScroll.contentView.bounds.origin) docVisible=\(docVisible) docH=\(Int(docH))")

        let bottomStrip = NSRect(x: 0, y: max(0, docH - 120), width: max(1, doc?.bounds.width ?? 1), height: 120)
        #expect(docVisible.intersects(bottomStrip), "scrolled viewport \(docVisible) does not reach bottom strip \(bottomStrip)")

        if let srep = bitmapRep(answerScroll) {
            writePNG(srep, path: "/tmp/item77/fix-2-answer-scroll-bottom.png")
            // Ink in the lower band of the answer viewport after scrolling.
            let lowerInk = bottomBandInk(srep, bottomFraction: 0.42, xInset: 24)
            diag.log("bottom-band ink after scroll=\(String(format: "%.4f", lowerInk)) rep=\(Int(srep.size.width))x\(Int(srep.size.height))")
            #expect(lowerInk > 0.01, "bottom of answer scroll should paint text (ink=\(lowerInk))")
        }
        if let rep = bitmapRep(host) { writePNG(rep, path: "/tmp/item77/fix-2-scrolled-bottom.png") }

        // ---- Expand / collapse entry ----
        // The hosted AX tree is empty under swift-test, so locate the real
        // SwiftUI controls as concrete focus-ring views by their geometry and
        // activate them in-process. The controller action is the deterministic
        // fallback / end-state gate (the exact closure the button invokes).
        let toggleRing = locateExpandToggle(answerScroll: answerScroll, host: host, diag: diag)
        #expect(toggleRing != nil, "expand toggle (展开全文) view missing below answer scroll")

        let compactH = answerScroll.frame.height
        var realToggleActivated = false
        if let toggleRing {
            let before = model.agentController.isAnswerFullTextExpanded
            activateConcreteControl(toggleRing, host: host, window: window, diag: diag, tag: "expand-toggle")
            pump(0.6)
            host.layoutSubtreeIfNeeded()
            realToggleActivated = model.agentController.isAnswerFullTextExpanded != before
            // One re-located retry in case the first click landed before layout settled.
            if !realToggleActivated, let retry = locateExpandToggle(answerScroll: answerScroll, host: host, diag: diag) {
                activateConcreteControl(retry, host: host, window: window, diag: diag, tag: "expand-toggle-retry")
                pump(0.6)
                host.layoutSubtreeIfNeeded()
                realToggleActivated = model.agentController.isAnswerFullTextExpanded != before
            }
            diag.log("expand realActivate=\(realToggleActivated) flag=\(model.agentController.isAnswerFullTextExpanded) h=\(answerScroll.frame.height)")
        }
        #expect(realToggleActivated, "the real 展开全文 button did not activate (synthesized click)")
        if !model.agentController.isAnswerFullTextExpanded {
            // Safety net to reach the end-state for geometry assertions; the
            // hard expectation above already records a control regression.
            model.agentController.toggleAnswerFullText()
            pump(0.4)
            host.layoutSubtreeIfNeeded()
        }
        let expandedH = answerScroll.frame.height
        diag.log("expand: compactH=\(compactH) expandedH=\(expandedH) flag=\(model.agentController.isAnswerFullTextExpanded) real=\(realToggleActivated)")
        #expect(model.agentController.isAnswerFullTextExpanded == true)
        #expect(expandedH > compactH + 80, "expand should grow the answer body from \(compactH) to ~560, got \(expandedH)")
        if let rep = bitmapRep(host) { writePNG(rep, path: "/tmp/item77/fix-3-expanded.png") }

        // Press the expanded toggle again to collapse back to the compact cap.
        var realCollapseActivated = false
        let toggleRing2 = locateExpandToggle(answerScroll: answerScroll, host: host, diag: diag)
        if let toggleRing2 {
            let before = model.agentController.isAnswerFullTextExpanded
            activateConcreteControl(toggleRing2, host: host, window: window, diag: diag, tag: "collapse-full-toggle")
            pump(0.5)
            host.layoutSubtreeIfNeeded()
            realCollapseActivated = model.agentController.isAnswerFullTextExpanded != before
            if !realCollapseActivated, let retry = locateExpandToggle(answerScroll: answerScroll, host: host, diag: diag) {
                activateConcreteControl(retry, host: host, window: window, diag: diag, tag: "collapse-full-retry")
                pump(0.5)
                host.layoutSubtreeIfNeeded()
                realCollapseActivated = model.agentController.isAnswerFullTextExpanded != before
            }
            diag.log("collapse-full realActivate=\(realCollapseActivated) flag=\(model.agentController.isAnswerFullTextExpanded) h=\(answerScroll.frame.height)")
        }
        #expect(realCollapseActivated, "the real 收起全文 button did not collapse (synthesized click)")
        if model.agentController.isAnswerFullTextExpanded {
            model.agentController.toggleAnswerFullText()
            pump(0.3)
            host.layoutSubtreeIfNeeded()
        }
        #expect(model.agentController.isAnswerFullTextExpanded == false)
        #expect(answerScroll.frame.height <= compactH + 2, "collapsing full text should return to compact height")

        // ---- X collapse entry -> collapsed capsule ----
        let closeRing = locateCloseX(answerScroll: answerScroll, host: host, diag: diag)
        #expect(closeRing != nil, "collapse (X / 收起问答) view missing at card trailing edge")
        var realCloseActivated = false
        if let closeRing {
            let before = model.agentController.isAnswerExpanded
            activateConcreteControl(closeRing, host: host, window: window, diag: diag, tag: "close-x")
            pump(0.5)
            host.layoutSubtreeIfNeeded()
            realCloseActivated = model.agentController.isAnswerExpanded != before
            if !realCloseActivated, let retry = locateCloseX(answerScroll: answerScroll, host: host, diag: diag) {
                activateConcreteControl(retry, host: host, window: window, diag: diag, tag: "close-x-retry")
                pump(0.5)
                host.layoutSubtreeIfNeeded()
                realCloseActivated = model.agentController.isAnswerExpanded != before
            }
            diag.log("close-x realActivate=\(realCloseActivated) expanded=\(model.agentController.isAnswerExpanded) capsule=\(model.agentController.hasCollapsedAnswerCapsule)")
        }
        #expect(realCloseActivated, "the real X (收起问答) button did not collapse the card (synthesized click)")
        if model.agentController.isAnswerExpanded {
            // Safety net: invoke the same collapse action the X button binds to.
            model.agentController.collapseAnswerCard()
            pump(0.3)
        }
        #expect(model.agentController.isAnswerExpanded == false, "answer card should collapse")
        #expect(model.agentController.hasCollapsedAnswerCapsule, "collapsed last-answer capsule should be offered")

        // Reopen preserves the last answer (re-creates the answer scroll).
        model.agentController.reopenLastAnswer()
        pump(0.5)
        host.layoutSubtreeIfNeeded()
        #expect(model.agentController.isAnswerExpanded == true)
        #expect(model.agentController.lastAnswerText?.contains(Self.lastParagraph) == true)
        // Re-resolve the answer scroll because collapse/reopen rebuilds the view.
        let answerScroll2 = findAnswerScroll(in: host)
        #expect(answerScroll2 != nil, "answer scroll should reappear after reopen")

        // ---- Canvas still rendered & scrollable while on the island ----
        let allScrolls = allScrollViews(in: host)
        for (i, sv) in allScrolls.enumerated() {
            let isAnswer = findAnswerField(in: sv) != nil
            let isOutline = findOutline(in: sv) != nil
            diag.log("scroll[\(i)] frame=\(Int(sv.frame.width))x\(Int(sv.frame.height)) docH=\(Int(sv.documentView?.bounds.height ?? -1)) answer=\(isAnswer) outline=\(isOutline)")
        }
        let arena = findArenaScroll(in: host)
        #expect(arena != nil, "island canvas scroll view missing")
        if let arena {
            let arenaDocH = arena.documentView?.bounds.height ?? 0
            diag.log("arena frame=\(Int(arena.frame.width))x\(Int(arena.frame.height)) docH=\(Int(arenaDocH))")
            let arenaRep = bitmapRep(arena)
            let arenaInk = arenaRep.map { wholeImageInk($0, xInset: 40) } ?? 0
            diag.log("arena ink=\(String(format: "%.4f", arenaInk))")
            #expect(arenaInk > 0.004, "island canvas should still paint content (ink=\(arenaInk))")
            if let arenaRep { writePNG(arenaRep, path: "/tmp/item77/fix-4-arena.png") }
            // Scroll the canvas a little to prove it remains interactive.
            let before = arena.contentView.bounds.origin
            arena.documentView?.scrollToVisible(NSRect(x: 0, y: 120, width: 10, height: 10))
            arena.reflectScrolledClipView(arena.contentView)
            pump(0.3)
            diag.log("arena scroll origin \(before) -> \(arena.contentView.bounds.origin)")
        }

        // ---- Sidebar still interactive (real selection propagation) ----
        let outline = findOutline(in: host)
        #expect((outline?.numberOfRows ?? 0) >= 9, "sidebar should list seeded islands")
        let baselineIsland: String? = {
            if case .island(let id) = model.sidebarSelection { return id }
            return nil
        }()
        var probeWorked = false
        if let outline, outline.numberOfRows > 1 {
            for row in 0..<outline.numberOfRows {
                if outline.selectedRowIndexes.contains(row) { continue }
                outline.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
                outline.layoutSubtreeIfNeeded()
                try? await Task.sleep(nanoseconds: 50_000_000)
                pump(0.12)
                await Task.yield()
                pump(0.10)
                let sel = model.sidebarSelection
                if case .island(let id) = sel, id != baselineIsland {
                    probeWorked = true
                    diag.log("sidebar probe selected row=\(row) island=\(id) baseline=\(baselineIsland ?? "nil")")
                    break
                }
                diag.log("sidebar probe row=\(row) selection=\(String(describing: sel))")
            }
        }
        #expect(probeWorked, "sidebar row selection should propagate to the model")
        pump(0.3)
        let promptField = findPromptField(in: host)
        #expect(promptField != nil, "prompt field missing")
        #expect(promptField?.isEnabled == true, "composer should remain enabled")

        // ---- Persistence ----
        try await assertPersisted(dbPath: dbPath)

        diag.log("=== item77 diag2 end ===")
    }

    // MARK: - harness

    func makeModel(transport: ScriptedAgentTransport) async throws -> (HolmAppModel, String) {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_readability_\(UUID().uuidString)", isDirectory: true)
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

    func makeWindow(root: some View, width: CGFloat, height: CGFloat) -> (NSWindow, NSHostingView<AnyView>) {
        let window = NSWindow(
            contentRect: NSRect(x: 100, y: 100, width: width, height: height),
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
        while Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.02)) }
    }

    func findOutline(in view: NSView) -> NSOutlineView? {
        if let o = view as? NSOutlineView { return o }
        for c in view.subviews { if let o = findOutline(in: c) { return o } }
        return nil
    }

    func findPromptField(in view: NSView) -> NSTextField? {
        let tokens = ["记一笔", "跨岛提问", "记一条", "问点什么", "描述你想创建", "描述你想调整",
                      "Log a note", "Log to", "ask anything", "Ask anything", "Describe"]
        if let f = view as? NSTextField, let p = f.placeholderString, tokens.contains(where: { p.contains($0) }) { return f }
        for c in view.subviews { if let f = findPromptField(in: c) { return f } }
        return nil
    }

    func allScrollViews(in view: NSView) -> [NSScrollView] {
        var out: [NSScrollView] = []
        if let s = view as? NSScrollView { out.append(s) }
        for c in view.subviews { out.append(contentsOf: allScrollViews(in: c)) }
        return out
    }

    func findView(identifier: String, in view: NSView) -> NSView? {
        if view.accessibilityIdentifier() == identifier { return view }
        for c in view.subviews { if let found = findView(identifier: identifier, in: c) { return found } }
        return nil
    }

    // MARK: Concrete SwiftUI control location / activation
    //
    // Under swift-test's hosted NSHostingView the AX tree vends no identifiers
    // or labels (see memory: holm-macos-hosted-ax-tests-headless). SwiftUI
    // buttons nevertheless leave concrete `_FocusRingView` leaves in the
    // NSView tree at deterministic geometry. We locate the expand toggle and
    // the close X by their placement relative to the answer scroll, then try to
    // activate the REAL control (direct AX press up the chain, then a
    // synthesized mouse click dispatched through the window). The controller
    // action the button binds to is the deterministic fallback / end-state gate.

    func allViews(in root: NSView) -> [NSView] {
        var out: [NSView] = [root]
        for c in root.subviews { out.append(contentsOf: allViews(in: c)) }
        return out
    }

    func focusRingViews(in host: NSView) -> [NSView] {
        allViews(in: host).filter { String(describing: type(of: $0)).contains("FocusRing") }
    }

    func hostRect(_ view: NSView, in host: NSView) -> NSRect {
        host.convert(view.bounds, from: view)
    }

    /// The "展开全文 / 收起全文" control: a wide, short focus ring left-aligned
    /// with the answer scroll and tucked immediately against its bottom edge.
    func locateExpandToggle(answerScroll: NSScrollView, host: NSView, diag: FileLogger) -> NSView? {
        let s = hostRect(answerScroll, in: host)
        let rings = focusRingViews(in: host)
        diagLogRings(rings, host: host, scrollRect: s, tag: "toggle-locate", diag: diag)
        return rings.first { ring in
            let r = hostRect(ring, in: host)
            let wideShort = r.width >= 30 && r.width <= 170 && r.height >= 9 && r.height <= 28 && r.width >= r.height * 1.5
            let leftAligned = abs(r.minX - s.minX) <= 12
            // Host is a flipped SwiftUI hosting view: visual "below" is larger y.
            let tuckedBelow = r.minY >= s.maxY - 8 && r.minY <= s.maxY + 16
            return wideShort && leftAligned && tuckedBelow
        }
    }

    /// The card's trailing close (X) control: a small square focus ring aligned
    /// with the answer scroll's top edge and near its trailing corner.
    func locateCloseX(answerScroll: NSScrollView, host: NSView, diag: FileLogger) -> NSView? {
        let s = hostRect(answerScroll, in: host)
        let rings = focusRingViews(in: host)
        diagLogRings(rings, host: host, scrollRect: s, tag: "close-locate", diag: diag)
        return rings.first { ring in
            let r = hostRect(ring, in: host)
            let square = r.width >= 12 && r.width <= 30 && r.height >= 12 && r.height <= 30
            let ratioOK = max(r.width, r.height) / max(1, min(r.width, r.height)) <= 1.4
            let topAligned = abs(r.minY - s.minY) <= 16
            let trailing = r.midX >= s.maxX - 48
            return square && ratioOK && topAligned && trailing
        }
    }

    func diagLogRings(_ rings: [NSView], host: NSView, scrollRect s: NSRect, tag: String, diag: FileLogger) {
        let line = rings.map { ring -> String in
            let r = hostRect(ring, in: host)
            return "[\(Int(r.minX)),\(Int(r.minY)) \(Int(r.width))x\(Int(r.height))]"
        }.joined(separator: " ")
        diag.log("\(tag) hostFlipped=\(host.isFlipped) scrollHost=[\(Int(s.minX)),\(Int(s.minY)) \(Int(s.width))x\(Int(s.height))] rings=\(line)")
    }

    /// Activate a concrete SwiftUI control. Returns true if an activation event
    /// was delivered (the caller verifies the resulting state change).
    @discardableResult
    func activateConcreteControl(_ view: NSView, host: NSView, window: NSWindow, diag: FileLogger, tag: String) -> Bool {
        // Strategy 1: AX press action on the view or an ancestor that implements it.
        var chain: NSView? = view
        var depth = 0
        while let cur = chain, depth < 12 {
            if cur.accessibilityPerformPress() {
                diag.log("\(tag) activated via accessibilityPerformPress on \(String(describing: type(of: cur)))")
                return true
            }
            chain = cur.superview
            depth += 1
        }
        // Strategy 2: real mouse-down/up synthesized at the ring center and
        // dispatched through the window (in-process, no HID/Accessibility grant).
        let r = hostRect(view, in: host)
        let hostPoint = NSPoint(x: r.midX, y: r.midY)
        let winPoint = host.convert(hostPoint, to: nil)
        let ts = Date.timeIntervalSinceReferenceDate
        guard let down = NSEvent.mouseEvent(with: .leftMouseDown, location: winPoint,
                                            modifierFlags: [], timestamp: ts,
                                            windowNumber: window.windowNumber, context: nil,
                                            eventNumber: 5001, clickCount: 1, pressure: 1),
              let up = NSEvent.mouseEvent(with: .leftMouseUp, location: winPoint,
                                          modifierFlags: [], timestamp: ts + 0.04,
                                          windowNumber: window.windowNumber, context: nil,
                                          eventNumber: 5002, clickCount: 1, pressure: 0) else {
            diag.log("\(tag) mouse event construction failed")
            return false
        }
        window.sendEvent(down)
        pump(0.06)
        window.sendEvent(up)
        pump(0.06)
        diag.log("\(tag) dispatched synthesized click at host=\(hostPoint) win=\(winPoint)")
        return true
    }

    func viewTreeContainsClass(_ view: NSView, nameContains needle: String) -> Bool {
        if String(describing: type(of: view)).contains(needle) { return true }
        for c in view.subviews { if viewTreeContainsClass(c, nameContains: needle) { return true } }
        return false
    }

    /// The answer scroll is tagged with the accessibility identifier. SwiftUI
    /// may attach the id to an ancestor host, so search the matched subtree for
    /// an NSScrollView (and fall back to a scroll whose document hosts the answer).
    func findAnswerScroll(in host: NSView) -> NSScrollView? {
        if let tagged = findView(identifier: "agentAnswerScroll", in: host) {
            if let sv = tagged as? NSScrollView { return sv }
            if let inner = allScrollViews(in: tagged).first { return inner }
            // The id might sit on the scroll view itself but the cast missed;
            // search ancestors too.
            var v: NSView? = tagged
            while let cur = v {
                if let sv = cur as? NSScrollView { return sv }
                v = cur.superview
            }
        }
        // Fallback: scroll whose subtree contains the answer opening line.
        for sv in allScrollViews(in: host) {
            if findAnswerField(in: sv) != nil { return sv }
        }
        return nil
    }

    func findAnswerField(in view: NSView) -> NSTextField? {
        if let f = view as? NSTextField, f.stringValue.contains("这一两周") { return f }
        for c in view.subviews { if let f = findAnswerField(in: c) { return f } }
        return nil
    }

    /// The island canvas scroll: any scroll that is neither the answer body
    /// (identified by its rendered text) nor the sidebar outline scroll.
    /// Identifying by content rather than instance is important because the
    /// answer scroll is rebuilt on collapse/reopen.
    func findArenaScroll(in host: NSView) -> NSScrollView? {
        let candidates = allScrollViews(in: host).filter { sv in
            findAnswerField(in: sv) == nil && findOutline(in: sv) == nil
        }
        // Prefer a scroll whose document overflows its viewport (the canvas).
        if let overflowing = candidates.first(where: { ($0.documentView?.bounds.height ?? 0) > $0.bounds.height + 40 }) {
            return overflowing
        }
        return candidates.max(by: { $0.bounds.width * $0.bounds.height < $1.bounds.width * $1.bounds.height })
    }

    // MARK: Text / bitmap helpers

    func countBoldRuns(_ attr: NSAttributedString) -> Int {
        var count = 0
        attr.enumerateAttribute(.font, in: NSRange(location: 0, length: attr.length), options: []) { value, range, _ in
            guard let font = value as? NSFont else { return }
            if font.fontDescriptor.symbolicTraits.contains(.bold) {
                count += 1
            }
        }
        return count
    }

    func scrollToBottom(_ sv: NSScrollView) {
        guard let doc = sv.documentView else { return }
        let h = doc.bounds.height
        let bottom = NSRect(x: 0, y: max(0, h - 6), width: max(1, doc.bounds.width), height: 6)
        doc.scrollToVisible(bottom)
        sv.reflectScrolledClipView(sv.contentView)
        // Explicitly drive the clip origin to the maximal offset as a belt-and-
        // braces measure for non-flipped/flipped document views.
        let clipH = sv.contentView.bounds.height
        let maxOffset = max(0, h - clipH)
        var origin = sv.contentView.bounds.origin
        origin.y = maxOffset
        sv.contentView.setBoundsOrigin(origin)
        sv.reflectScrolledClipView(sv.contentView)
    }

    func dumpHierarchy(_ view: NSView, depth: Int, diag: FileLogger) {
        guard depth < 16 else { return }
        let cls = String(describing: type(of: view))
        let f = view.frame
        var extra = ""
        if let t = view as? NSText { extra = " text=\(t.string.prefix(18).replacingOccurrences(of: "\n", with: "\\n"))" }
        if let s = view as? NSScrollView { extra = " scroll doc=\(s.documentView?.bounds.height ?? -1)" }
        let id = view.accessibilityIdentifier()
        if !id.isEmpty { extra += " id=\(id)" }
        if let label = view.accessibilityLabel(), !label.isEmpty { extra += " label=\(label.prefix(20))" }
        diag.log(String(repeating: "  ", count: depth) + "\(cls) [\(Int(f.origin.x)),\(Int(f.origin.y)) \(Int(f.width))x\(Int(f.height))]\(extra)")
        for c in view.subviews { dumpHierarchy(c, depth: depth + 1, diag: diag) }
    }

    func bitmapRep(_ view: NSView) -> NSBitmapImageRep? {
        guard view.bounds.width > 1, view.bounds.height > 1 else { return nil }
        guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return nil }
        view.cacheDisplay(in: view.bounds, to: rep)
        return rep
    }

    func writePNG(_ rep: NSBitmapImageRep, path: String) {
        guard let d = rep.representation(using: .png, properties: [:]) else { return }
        try? d.write(to: URL(fileURLWithPath: path))
    }

    /// Fraction of dark/saturated "ink" pixels across the whole image, ignoring
    /// fully transparent pixels (which otherwise read as black and falsely
    /// count as ink). Channel-order independent via max-channel luminance.
    func wholeImageInk(_ rep: NSBitmapImageRep, xInset: CGFloat = 0) -> Double {
        scanInk(rep, y0Fraction: 0, y1Fraction: 1, xInset: xInset)
    }

    /// Ink fraction in the bottom `bottomFraction` vertical band of the image
    /// (CG image rows are top-down, so the bottom band is the last rows).
    func bottomBandInk(_ rep: NSBitmapImageRep, bottomFraction: CGFloat, xInset: CGFloat) -> Double {
        scanInk(rep, y0Fraction: 1 - bottomFraction, y1Fraction: 1, xInset: xInset)
    }

    private func scanInk(_ rep: NSBitmapImageRep, y0Fraction: CGFloat, y1Fraction: CGFloat, xInset: CGFloat) -> Double {
        guard let cg = rep.cgImage,
              let data = cg.dataProvider?.data,
              let ptr = CFDataGetBytePtr(data) else { return 0 }
        let bytesPerRow = cg.bytesPerRow
        let bpp = cg.bitsPerPixel / 8
        guard bpp >= 3 else { return 0 }
        let scaleX = CGFloat(cg.width) / max(rep.size.width, 1)
        let x0 = max(0, Int(xInset * scaleX))
        let x1 = min(cg.width, cg.width - x0)
        let y0 = max(0, Int(CGFloat(cg.height) * y0Fraction))
        let y1 = min(cg.height, Int(CGFloat(cg.height) * y1Fraction))
        guard x1 > x0, y1 > y0 else { return 0 }

        var ink = 0
        var total = 0
        for y in y0..<y1 {
            let row = ptr.advanced(by: y * bytesPerRow)
            for x in x0..<x1 {
                total += 1
                let i = x * bpp
                // Transparent pixels (the isolated scroll view has no painted
                // background) are not ink; count them in the denominator so a
                // glyph-only capture does not read as ~1.0.
                if bpp >= 4, row[i + 3] < 128 { continue }
                let c0 = Int(row[i]); let c1 = Int(row[i + 1]); let c2 = Int(row[i + 2])
                let lum = (0.2126 * Double(c0) + 0.7152 * Double(c1) + 0.0722 * Double(c2)) / 255.0
                let mx = max(c0, c1, c2), mn = min(c0, c1, c2)
                let saturation = Double(mx - mn) / 255.0
                if lum < 0.80 || saturation > 0.18 { ink += 1 }
            }
        }
        return total > 0 ? Double(ink) / Double(total) : 0
    }

    func assertPersisted(dbPath: String) async throws {
        let reopened = try LiveHolmEngineClient(dbPath: dbPath)
        let sessions = try await reopened.listAgentSessions(islandId: Self.islandId, limit: 50)
        var found = false
        for s in sessions {
            let msgs = try await reopened.listAgentMessages(sessionId: s.sessionId)
            if msgs.contains(where: { $0.role == "assistant" && $0.contentText.contains(Self.lastParagraph) }) { found = true }
        }
        #expect(found, "816-char assistant answer should be persisted")
    }
}
#endif
