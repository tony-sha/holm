import AppKit
import SwiftUI
import Testing
@testable import HolmKit

#if os(macOS)

/// Item 101 — node-level AI modify entry coverage for every `FlatNodeKind`.
///
/// Three layers:
/// 1. Pure exhaustive policy: all 39 IR kinds are locked to 13 self-attached / 12 module-header /
///    14 inherited-from-parent buckets. The production `switch` is compiler-exhaustive; this test
///    locks the *mapping* so a silent reclassification fails CI.
/// 2. Deterministic gate: normal edit / selection / locked preview / point-to-edit preview /
///    missing handler / nil context.
/// 3. Real hosted SwiftUI triggers: the actual module views (liquid-cup vector mandatory,
///    diorama, heatmap + trailing Picker, timeline, media gallery, kanban, form, layout frame)
///    are mounted in borderless `NSWindow`s and the real AI button proxy is clicked with
///    synthesized events. Every callback must carry the exact `irNodeId` (never a render id).
///    Geometry assertions prove the heatmap AI entry stays disjoint from the trailing range Picker.
///
/// Evidence frames are opt-in via `HOLM_WRITE_ITEM101_SHOTS=1`.
@Suite("Item101 — AI entry coverage across all visual modules", .serialized)
@MainActor
struct Item101AiEntryCoverageTests {
    typealias H94 = Item94AiModifyCapsuleTests

    // MARK: - 1. Exhaustive 39-kind policy

    @Test func policy_all39Kinds_areExhaustivelyClassified13_12_14() {
        let action = ActionInvocation(actionId: "act")
        let cases: [(FlatNodeKind, HolmAiEntryCoverage.EntryKind)] = [
            // 14 inherited-from-parent: root page + pure layout / micro controls.
            (.page(PageProps(title: "首页")), .inheritedFromParent),
            (.vStack(StackProps()), .inheritedFromParent),
            (.hStack(StackProps()), .inheritedFromParent),
            (.metricGrid(MetricGridProps(columns: 3)), .inheritedFromParent),
            (.list(ListProps()), .inheritedFromParent),
            (.emptyState(EmptyStateProps(title: "空", message: "暂无数据")), .inheritedFromParent),
            (.text(TextProps(content: "正文")), .inheritedFromParent),
            (.actionChips(ActionChipsProps()), .inheritedFromParent),
            (.chipItem(ChipItemProps(label: "标签", action: action)), .inheritedFromParent),
            (.button(ButtonProps(label: "按钮", action: action)), .inheritedFromParent),
            (.iconButton(IconButtonProps(icon: "star", accessibilityLabel: "收藏", action: action)), .inheritedFromParent),
            (.searchBar(SearchBarProps(stateKey: "q", placeholder: "搜索")), .inheritedFromParent),
            (.fieldInput(FieldInputProps(field: "f", label: "字段", fieldType: .text)), .inheritedFromParent),
            (.segmentedControl(SegmentedControlProps(
                stateKey: "seg", currentValue: "a",
                options: [SegmentedOption(value: "a", label: "A")])), .inheritedFromParent),

            // 13 self-attached primitives (Item 94/100 and earlier).
            (.section(SectionProps(title: "分区")), .selfAttached),
            (.metricCard(MetricCardProps(label: "指标", value: "12")), .selfAttached),
            (.chart(ChartProps(chartType: .bar, points: [ChartPoint(x: "一", y: 1)])), .selfAttached),
            (.recordRow(RecordRowProps(recordKey: "r1", title: "记录")), .selfAttached),
            (.errorPlaceholder(ErrorPlaceholderProps(code: "E1", message: "出错", suggestedFixPrompt: "修复")), .selfAttached),
            (.progressBar(ProgressBarProps(current: 1, target: 2, ratio: 0.5)), .selfAttached),
            (.stampGrid(StampGridProps(cells: []), onStamp: nil), .selfAttached),
            (.imagePinboard(ImagePinboardProps(pins: [])), .selfAttached),
            (.compareSlider(CompareSliderProps(pairs: [])), .selfAttached),
            (.tactileDial(TactileDialProps(label: "刻度", value: 5, min: 0, max: 10, step: 1), onChange: nil), .selfAttached),
            (.visualPlot(VisualPlotProps(mark: "bar"), onSelect: nil), .selfAttached),
            (.pebbleJar(PebbleJarProps(title: nil, jarShape: "jar", shakeEnabled: false, overflowCount: 0), onPebbleTap: nil), .selfAttached),
            (.creativeCanvas(CreativeCanvasProps(canvasKind: "sketch", title: nil, baseAttachmentId: nil),
                             onSaveSketch: nil, onMoveItem: nil), .selfAttached),

            // 15 Item 101 + v1.2.0 module-header kinds.
            (.livingScene(LivingSceneProps(sceneKind: "live_vector", title: "动态场景", caption: nil, tone: nil)), .moduleHeader),
            (.heatmapGrid(HeatmapGridProps(cells: []), onDayTap: nil), .moduleHeader),
            (.liveTimer(LiveTimerProps(), onComplete: nil), .moduleHeader),
            (.timeline(TimelineProps(dateField: "date", entries: [])), .moduleHeader),
            (.randomPicker(RandomPickerProps(candidates: []), onPick: nil), .moduleHeader),
            (.mediaGallery(MediaGalleryProps(items: []), onAdd: nil), .moduleHeader),
            (.filmstrip(FilmstripProps(items: [])), .moduleHeader),
            (.coverShelf(CoverShelfProps(items: [])), .moduleHeader),
            (.kanbanBoard(KanbanBoardProps(groupField: "status", columns: [], items: [], onMove: action)), .moduleHeader),
            (.quadrantBoard(QuadrantBoardProps(label: "象限", quadrantLabels: ["Q1", "Q2", "Q3", "Q4"], points: [])), .moduleHeader),
            (.form(FormProps(entity: "task", mode: .create, submitActionId: "submit")), .moduleHeader),
            (.layoutFrame(LayoutFrameProps(frameKind: "bentoGrid")), .moduleHeader),
            (.codeDiff(CodeDiffProps(title: "Patch Diff")), .moduleHeader),
            (.logStream(LogStreamProps(title: "Run Log")), .moduleHeader),
            (.jsonTree(JsonTreeProps(title: "Payload JSON")), .moduleHeader),
            (.artifactCanvas(ArtifactCanvasProps(title: "Visual QA")), .moduleHeader),
            (.nodeGraph(NodeGraphProps(title: "Topology")), .moduleHeader),
            (.intervalTrack(IntervalTrackProps(title: "Trace")), .moduleHeader),
        ]

        #expect(cases.count == 45, "FlatNodeKind must stay at 45 cases; update this lock when the IR grows")
        var counts: [HolmAiEntryCoverage.EntryKind: Int] = [:]
        for (kind, expected) in cases {
            let actual = HolmAiEntryCoverage.entryKind(for: kind)
            #expect(actual == expected, "classification drifted for \(String(describing: kind)): \(actual) != \(expected)")
            counts[actual, default: 0] += 1
        }
        #expect(counts[.selfAttached] == 13)
        #expect(counts[.moduleHeader] == 18)
        #expect(counts[.inheritedFromParent] == 14)

        // Convenience predicate.
        #expect(HolmAiEntryCoverage.isModuleHeader(.layoutFrame(LayoutFrameProps(frameKind: "tabs"))) == true)
        #expect(HolmAiEntryCoverage.isModuleHeader(.button(ButtonProps(label: "x", action: action))) == false)
    }

    @Test func policy_livingScene_coversBothVectorAndDioramaScenarios() {
        // One IR kind, two scene renderers: both are module-header and both wired below.
        let vector = LivingSceneProps(sceneKind: "live_vector", title: "液体杯", caption: nil, tone: nil)
        let diorama = LivingSceneProps(sceneKind: "living_diorama", title: "山景", caption: nil, tone: nil)
        #expect(HolmAiEntryCoverage.entryKind(for: .livingScene(vector)) == .moduleHeader)
        #expect(HolmAiEntryCoverage.entryKind(for: .livingScene(diorama)) == .moduleHeader)
    }

    // MARK: - 2. Gate semantics

    @Test func gate_normalEdit_showsPersistentInlineButtonOnly() {
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: H94.CallSpy())
        #expect(HolmAiModuleHeaderGate.entry(ctx) == .inlineButton)
        #expect(HolmAiModuleHeaderGate.showsInlineButton(ctx) == true)
        #expect(HolmAiModuleHeaderGate.showsHoverCapsule(ctx) == false)
    }

    @Test func gate_selectionMode_hidesInlineButton() {
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: H94.CallSpy(), isSelectionMode: true)
        #expect(HolmAiModuleHeaderGate.showsInlineButton(ctx) == false)
        #expect(HolmAiModuleHeaderGate.showsHoverCapsule(ctx) == false)
    }

    @Test func gate_lockedPreview_hidesEverything() {
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: H94.CallSpy(),
                                  isPreviewMode: true, allowPointToEditInPreview: false)
        #expect(HolmAiModuleHeaderGate.entry(ctx) == .none)
        #expect(HolmAiModuleHeaderGate.showsInlineButton(ctx) == false)
        #expect(HolmAiModuleHeaderGate.showsHoverCapsule(ctx) == false)
    }

    @Test func gate_previewPointToEdit_showsCapsuleOnly() {
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: H94.CallSpy(),
                                  isPreviewMode: true, allowPointToEditInPreview: true)
        #expect(HolmAiModuleHeaderGate.entry(ctx) == .hoverCapsule)
        #expect(HolmAiModuleHeaderGate.showsInlineButton(ctx) == false)
        #expect(HolmAiModuleHeaderGate.showsHoverCapsule(ctx) == true)
    }

    @Test func gate_missingHandlerAndNilContext_hideEntry() {
        let store = IslandStore(engine: HolmEngineService(client: SpyEngineClient()))
        let noHandler = RenderContext(arena: H94.plainArena(), store: store, viewId: "home")
        #expect(HolmAiModuleHeaderGate.showsInlineButton(noHandler) == false)
        #expect(HolmAiModuleHeaderGate.showsHoverCapsule(noHandler) == false)
        #expect(HolmAiModuleHeaderGate.showsInlineButton(nil) == false)
        #expect(HolmAiModuleHeaderGate.showsHoverCapsule(nil) == false)
    }

    // MARK: - 3. Real hosted triggers per module

    @Test func liquidCup_realHeaderButton_firesExactIrNodeId() async throws {
        let spy = H94.CallSpy()
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: spy)
        let root = LiveVectorView(
            preset: .liquidCup, value: 64, title: "夜炉煮雪",
            irNodeId: "n_liquid_cup", renderContext: ctx)
        let (window, hosting) = await mount(root, width: 380, height: 360)
        defer { window.orderOut(nil) }

        let band = await waitForTopBand(hosting, expected: 1)
        #expect(band.count == 1, "liquid-cup header should expose exactly the AI proxy: \(describe(hosting))")
        guard let ai = band.first else { return }
        try H94.tap(ai.view, in: window)
        await H94.pump(0.25)
        #expect(spy.calls == [H94.AiCall(id: "n_liquid_cup", prompt: nil)])
    }

    @Test func livingDiorama_realHeaderButton_firesExactIrNodeId() async throws {
        let spy = H94.CallSpy()
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: spy)
        let root = LivingDioramaView(
            state: LivingDioramaState(), title: "山窗晨雾",
            irNodeId: "n_diorama", renderContext: ctx)
        let (window, hosting) = await mount(root, width: 380, height: 380)
        defer { window.orderOut(nil) }

        let band = await waitForTopBand(hosting, expected: 1)
        #expect(band.count == 1, "diorama header should expose exactly the AI proxy: \(describe(hosting))")
        guard let ai = band.first else { return }
        try H94.tap(ai.view, in: window)
        await H94.pump(0.25)
        #expect(spy.calls == [H94.AiCall(id: "n_diorama", prompt: nil)])
    }

    @Test func heatmap_aiButtonDisjointFromTrailingPicker_andFiresExactId() async throws {
        let spy = H94.CallSpy()
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: spy)
        let cells: [HeatmapCellModel] = (0..<63).map { i -> HeatmapCellModel in
            HeatmapCellModel(dateIso: "2026-10-\(String(format: "%02d", (i % 28) + 1))",
                             count: UInt32(i % 8), value: Double(i % 5) / 4.0, level: UInt8(i % 5))
        }
        let props = HeatmapGridProps(title: "习惯热力", days: 90, cells: cells)
        let root = HolmHeatmapGridView(props: props, irNodeId: "n_heatmap", renderContext: ctx)
        let (window, hosting) = await mount(root, width: 480, height: 440)
        defer { window.orderOut(nil) }

        // The header row holds the AI button proxy; the range Picker is an AppKit segmented
        // control (not a SwiftUI KeyViewProxy), so read its frame from the view tree.
        let band = await waitForTopBand(hosting, expected: 1)
        #expect(band.count == 1, "expected exactly the AI proxy in the header band: \(describe(hosting))")
        guard let ai = band.first else { return }
        let pickerFrame = segmentedControlFrame(hosting)
        guard let picker = pickerFrame else {
            #expect(Bool(false), "missing trailing range segmented Picker: \(describe(hosting))")
            return
        }
        #expect(ai.frame.maxX < picker.minX + 0.5,
                "AI entry overlaps trailing Picker: ai=\(ai.frame) picker=\(picker)")
        #expect(picker.minX - ai.frame.maxX >= 3,
                "AI entry must keep a visible gap from the Picker: \(ai.frame) vs \(picker)")

        try H94.tap(ai.view, in: window)
        await H94.pump(0.25)
        #expect(spy.calls == [H94.AiCall(id: "n_heatmap", prompt: nil)])
    }

    @Test func timeline_newHeaderRow_realButtonFiresExactIrNodeId() async throws {
        let spy = H94.CallSpy()
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: spy)
        let props = TimelineProps(
            title: "项目时间线", dateField: "occurred_at",
            entries: [TimelineEntryModel(recordId: "e1", dateLabel: "12-01", title: "方案评审", subtitle: "合成节点")])
        let root = HolmTimelineView(props: props, irNodeId: "n_timeline", renderContext: ctx)
        let (window, hosting) = await mount(root, width: 420, height: 380)
        defer { window.orderOut(nil) }

        let band = await waitForTopBand(hosting, expected: 1)
        #expect(band.count == 1, "timeline header row should expose exactly the AI proxy: \(describe(hosting))")
        guard let ai = band.first else { return }
        try H94.tap(ai.view, in: window)
        await H94.pump(0.25)
        #expect(spy.calls == [H94.AiCall(id: "n_timeline", prompt: nil)])
    }

    @Test func mediaGallery_newHeaderRow_realButtonFiresExactIrNodeId() async throws {
        let spy = H94.CallSpy()
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: spy)
        let props = MediaGalleryProps(items: [
            MediaGalleryItemModel(recordId: "m1", attachmentId: "att_synthetic_1", caption: "合成图片一"),
            MediaGalleryItemModel(recordId: "m2", attachmentId: "att_synthetic_2", caption: "合成图片二"),
        ])
        let root = HolmMediaGalleryView(props: props, irNodeId: "n_gallery", renderContext: ctx)
        let (window, hosting) = await mount(root, width: 420, height: 420)
        defer { window.orderOut(nil) }

        let band = await waitForTopBand(hosting, expected: 1)
        #expect(band.count == 1, "gallery header row should expose exactly the AI proxy: \(describe(hosting))")
        guard let ai = band.first else { return }
        try H94.tap(ai.view, in: window)
        await H94.pump(0.25)
        #expect(spy.calls == [H94.AiCall(id: "n_gallery", prompt: nil)])
    }

    @Test func kanban_newEntryOnlyHeaderRow_realButtonFiresExactIrNodeId() async throws {
        let spy = H94.CallSpy()
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: spy)
        let columns = [KanbanColumnModel(key: "todo", label: "待办", count: 1)]
        let items = [KanbanItemModel(columnKey: "todo", recordId: "k1", title: "合成卡片", subtitle: "Item101")]
        let root = HolmKanbanBoardView(
            columns: columns, items: items, tone: .neutral,
            onMove: ActionInvocation(actionId: "move_card"),
            groupField: "status", context: ctx, irNodeId: "n_kanban")
        let (window, hosting) = await mount(root, width: 500, height: 320)
        defer { window.orderOut(nil) }

        let band = await waitForTopBand(hosting, expected: 1)
        #expect(band.count == 1, "kanban header row should expose exactly the AI proxy: \(describe(hosting))")
        guard let ai = band.first else { return }
        try H94.tap(ai.view, in: window)
        await H94.pump(0.25)
        #expect(spy.calls == [H94.AiCall(id: "n_kanban", prompt: nil)])
    }

    @Test func form_topHeaderOnly_realButtonFiresExactIrNodeId_andInputsAreNotWrapped() async throws {
        let spy = H94.CallSpy()
        let props = FormProps(entity: "task", mode: .create, submitActionId: "submit_task")
        let node = FlatResolvedNode(irNodeId: "n_form", renderId: "r_form", kind: .form(props))
        let arena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [node])
        let ctx = H94.makeContext(arena: arena, spy: spy)
        let root = HolmFormView(node: node, props: props, context: ctx)
        let (window, hosting) = await mount(root, width: 420, height: 440)
        defer { window.orderOut(nil) }

        let band = await waitForTopBand(hosting, expected: 1)
        #expect(band.count == 1, "form top header should expose exactly the AI proxy: \(describe(hosting))")
        guard let ai = band.first else { return }
        try H94.tap(ai.view, in: window)
        await H94.pump(0.25)
        #expect(spy.calls == [H94.AiCall(id: "n_form", prompt: nil)])
    }

    @Test func layoutFrame_topHeaderRowAboveFrameSwitcher_realButtonFiresExactIrNodeId() async throws {
        let spy = H94.CallSpy()
        let props = LayoutFrameProps(frameKind: "bentoGrid")
        let node = FlatResolvedNode(irNodeId: "n_layout", renderId: "r_layout", kind: .layoutFrame(props))
        let arena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [node])
        let ctx = H94.makeContext(arena: arena, spy: spy)
        let root = HolmLayoutFrameView(node: node, props: props, context: ctx)
        let (window, hosting) = await mount(root, width: 420, height: 300)
        defer { window.orderOut(nil) }

        let band = await waitForTopBand(hosting, expected: 1)
        #expect(band.count == 1, "layout frame header should expose exactly the AI proxy: \(describe(hosting))")
        guard let ai = band.first else { return }
        try H94.tap(ai.view, in: window)
        await H94.pump(0.25)
        #expect(spy.calls == [H94.AiCall(id: "n_layout", prompt: nil)])
    }

    @Test func timeline_previewPointToEdit_forcedHoverCapsuleFiresExactIrNodeId() async throws {
        let spy = H94.CallSpy()
        let ctx = H94.makeContext(arena: H94.plainArena(), spy: spy,
                                 isPreviewMode: true, allowPointToEditInPreview: true)
        let props = TimelineProps(title: "预览时间线", dateField: "date", entries: [])
        let root = HolmTimelineView(props: props, irNodeId: "n_timeline_preview", renderContext: ctx)
            .holmAiCapsuleForceHover()
        let (window, hosting) = await mount(root, width: 420, height: 300)
        defer { window.orderOut(nil) }

        // In preview the persistent button is gone; the forced-hover capsule is the sole header proxy.
        let band = await waitForTopBand(hosting, expected: 1)
        #expect(band.count == 1, "preview capsule should be the sole top-band proxy: \(describe(hosting))")
        guard let capsule = band.first else { return }
        #expect(capsule.frame.width >= 50)
        try H94.tap(capsule.view, in: window)
        await H94.pump(0.25)
        #expect(spy.calls == [H94.AiCall(id: "n_timeline_preview", prompt: nil)])
    }

    @Test func liquidCup_selectionAndLockedPreview_renderNoAiTarget() async throws {
        // Selection mode.
        let selSpy = H94.CallSpy()
        let selCtx = H94.makeContext(arena: H94.plainArena(), spy: selSpy, isSelectionMode: true)
        let selRoot = LiveVectorView(preset: .liquidCup, value: 40, title: "选中态",
                                     irNodeId: "n_sel", renderContext: selCtx)
        let (selWindow, selHosting) = await mount(selRoot, width: 360, height: 340)
        defer { selWindow.orderOut(nil) }
        await H94.pump(0.3)
        #expect(topBand(controls(selHosting)).isEmpty, "selection mode must remove the AI target")
        #expect(selSpy.calls.isEmpty)

        // Locked preview.
        let prevSpy = H94.CallSpy()
        let prevCtx = H94.makeContext(arena: H94.plainArena(), spy: prevSpy,
                                      isPreviewMode: true, allowPointToEditInPreview: false)
        let prevRoot = LiveVectorView(preset: .liquidCup, value: 40, title: "锁定预览",
                                      irNodeId: "n_prev", renderContext: prevCtx)
        let (prevWindow, prevHosting) = await mount(prevRoot, width: 360, height: 340)
        defer { prevWindow.orderOut(nil) }
        await H94.pump(0.3)
        #expect(topBand(controls(prevHosting)).isEmpty, "locked preview must remove the AI target")
        #expect(prevSpy.calls.isEmpty)
    }

    // MARK: - 4. Evidence frames (opt-in)

    @Test func writeItem101EvidenceShots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_ITEM101_SHOTS"] == "1" else { return }
        let dir = try evidenceDirectory()
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

        // Shot 1 — mandatory liquid-cup synthetic entry.
        let vectorSpy = H94.CallSpy()
        let vectorCtx = H94.makeContext(arena: H94.plainArena(), spy: vectorSpy)
        let vector = LiveVectorView(preset: .liquidCup, value: 64, title: "夜炉煮雪 · 液体杯",
                                    irNodeId: "shot_vector", renderContext: vectorCtx)
        try H94.writeHostedPNG(
            shotWrap { vector }, width: 400, height: 400,
            name: "item101-01-liquid-vector-inline-entry.png", directory: dir)

        // Shot 2 — heatmap AI entry left of the trailing range Picker (non-overlap).
        let heatSpy = H94.CallSpy()
        let heatCtx = H94.makeContext(arena: H94.plainArena(), spy: heatSpy)
        let cells: [HeatmapCellModel] = (0..<63).map { i -> HeatmapCellModel in
            HeatmapCellModel(dateIso: "2026-10-\(String(format: "%02d", (i % 28) + 1))",
                             count: UInt32(i % 8), value: Double(i % 5) / 4.0, level: UInt8(i % 5))
        }
        let heat = HolmHeatmapGridView(props: HeatmapGridProps(title: "习惯热力 · 合成数据", days: 90, cells: cells),
                                       irNodeId: "shot_heat", renderContext: heatCtx)
        try H94.writeHostedPNG(
            shotWrap { heat }, width: 500, height: 470,
            name: "item101-02-heatmap-trailing-picker-nonoverlap.png", directory: dir)

        // Shot 3 — headerless module's new compact header row (kanban, entry-only).
        let kanbanSpy = H94.CallSpy()
        let kanbanCtx = H94.makeContext(arena: H94.plainArena(), spy: kanbanSpy)
        let columns = [KanbanColumnModel(key: "todo", label: "待办", count: 2),
                       KanbanColumnModel(key: "doing", label: "进行中", count: 1)]
        let items = [
            KanbanItemModel(columnKey: "todo", recordId: "k1", title: "合成任务 A", subtitle: "Item101 证据"),
            KanbanItemModel(columnKey: "todo", recordId: "k2", title: "合成任务 B"),
            KanbanItemModel(columnKey: "doing", recordId: "k3", title: "合成任务 C"),
        ]
        let kanban = HolmKanbanBoardView(
            columns: columns, items: items, tone: .accent,
            onMove: ActionInvocation(actionId: "move"), groupField: "status",
            context: kanbanCtx, irNodeId: "shot_kanban")
        try H94.writeHostedPNG(
            shotWrap { kanban }, width: 600, height: 380,
            name: "item101-03-headerless-kanban-new-header-row.png", directory: dir)

        // Shot 4 (bonus) — timeline titled new header row.
        let tlSpy = H94.CallSpy()
        let tlCtx = H94.makeContext(arena: H94.plainArena(), spy: tlSpy)
        let timeline = HolmTimelineView(props: TimelineProps(
            title: "项目时间线 · 合成数据", dateField: "date",
            entries: [TimelineEntryModel(recordId: "e1", dateLabel: "12-01", title: "方案评审"),
                     TimelineEntryModel(recordId: "e2", dateLabel: "12-08", title: "联调完成")]),
            irNodeId: "shot_timeline", renderContext: tlCtx)
        try H94.writeHostedPNG(
            shotWrap { timeline }, width: 460, height: 380,
            name: "item101-04-timeline-new-header-row.png", directory: dir)
    }

    // MARK: - Hosted harness helpers

    struct Ctrl {
        let view: NSView
        let frame: CGRect
    }

    func mount<V: View>(_ root: V, width: CGFloat, height: CGFloat)
    async -> (NSWindow, NSHostingView<AnyView>) {
        let bundle = H94.mountBorderless(root, width: width, height: height)
        await H94.pump(0.3)
        return bundle
    }

    func controls(_ hosting: NSView) -> [Ctrl] {
        H94.keyViewProxies(hosting).map { proxy in
            Ctrl(view: proxy, frame: proxy.convert(proxy.bounds, to: nil))
        }
    }

    /// The topmost control cluster (the module header band). All Item 101 headers are the
    /// topmost interactive row; anything below is a canvas/input/card control.
    func topBand(_ ctrls: [Ctrl], gap: CGFloat = 20) -> [Ctrl] {
        guard let top = ctrls.map(\.frame.maxY).max() else { return [] }
        return ctrls
            .filter { $0.frame.maxY >= top - gap }
            .sorted { $0.frame.minX < $1.frame.minX }
    }

    /// Frame of the heatmap's AppKit segmented range Picker (SwiftUI KeyViewProxy does not
    /// enumerate platform controls).
    func segmentedControlFrame(_ hosting: NSView) -> CGRect? {
        var found: CGRect?
        func walk(_ v: NSView) {
            if found == nil, v is NSSegmentedControl {
                found = v.convert(v.bounds, to: nil)
            }
            for s in v.subviews { walk(s) }
        }
        walk(hosting)
        return found
    }

    func waitForTopBand(_ hosting: NSView, expected: Int, timeout: TimeInterval = 3)
    async -> [Ctrl] {
        let deadline = Date().addingTimeInterval(timeout)
        var band = topBand(controls(hosting))
        while band.count != expected, Date() < deadline {
            await H94.pump(0.12)
            band = topBand(controls(hosting))
        }
        return band
    }

    func describe(_ hosting: NSView) -> String {
        controls(hosting).map { "(\(Int($0.frame.minX)),\(Int($0.frame.minY)) \(Int($0.frame.width))x\(Int($0.frame.height)))" }
            .joined(separator: " ")
    }

    func shotWrap<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(spacing: 0) {
            content()
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color(red: 0.965, green: 0.965, blue: 0.975))
        .environment(\.colorScheme, .light)
    }

    func evidenceDirectory() throws -> URL {
        let package = try H94.packageRoot()
        return package.deletingLastPathComponent()
            .appendingPathComponent("evidence/item101-ai-entry-coverage/shots", isDirectory: true)
    }
}

#endif
