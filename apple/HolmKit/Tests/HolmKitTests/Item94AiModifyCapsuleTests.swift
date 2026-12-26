import AppKit
import SwiftUI
import Testing
@testable import HolmKit

#if os(macOS)

/// Item 94 regression suite.
///
/// The macOS defect had two independent causes:
/// 1. The hover tracker was attached *before* the hover capsule overlay, so crossing from the
///    content onto the capsule (a separate hosting layer) emitted hover-exit → capsule removed →
///    hover-enter → capsule re-inserted: the visible flicker/ghost loop.
/// 2. Every titled `aiEditable` section resolves to `.headerOnly`, and the old header-only path
///    rendered BOTH the persistent inline "AI 修改" button and the hover capsule — two overlapping
///    "AI 修改" entries (the duplicate text/残影 the Owner saw on 「快捷打卡」).
///
/// Live `NSEvent`/tracking-area synthesis is not reliable in a headless hosted window (SwiftUI
/// `.onHover` never receives programmatically posted mouse moves), so hover stability is covered by
/// (a) a pure coalescing reducer, (b) a pure geometry-union invariant plus a source-order
/// sentinel, and (c) a forced-hover real proxy-tree assertion. Real click callbacks are driven
/// through a borderless hosted window, which does activate SwiftUI buttons end-to-end.
@Suite("Item 94 — macOS AI-modify single entry & stable hover", .serialized)
@MainActor
struct Item94AiModifyCapsuleTests {

    // MARK: - Deterministic entry policy (mutual exclusion)

    @Test func sectionHeaderEntry_isSingleMutuallyExclusiveChoice() {
        // Normal edit mode: persistent inline button is the unique entry, capsule suppressed.
        #expect(HolmGestureIsolationPolicy.sectionHeaderAiEntry(aiEditable: true, isPreviewMode: false, allowPointToEditInPreview: false, hasHandler: true) == .inlineButton)
        #expect(HolmGestureIsolationPolicy.sectionHeaderAiEntry(aiEditable: true, isPreviewMode: false, allowPointToEditInPreview: true, hasHandler: true) == .inlineButton)
        // Preview point-to-edit: inline button hidden, capsule is the sole entry.
        #expect(HolmGestureIsolationPolicy.sectionHeaderAiEntry(aiEditable: true, isPreviewMode: true, allowPointToEditInPreview: true, hasHandler: true) == .hoverCapsule)
        // Locked preview / no handler / not AI-editable: no entry at all.
        #expect(HolmGestureIsolationPolicy.sectionHeaderAiEntry(aiEditable: true, isPreviewMode: true, allowPointToEditInPreview: false, hasHandler: true) == .none)
        #expect(HolmGestureIsolationPolicy.sectionHeaderAiEntry(aiEditable: true, isPreviewMode: false, allowPointToEditInPreview: false, hasHandler: false) == .none)
        #expect(HolmGestureIsolationPolicy.sectionHeaderAiEntry(aiEditable: false, isPreviewMode: false, allowPointToEditInPreview: false, hasHandler: true) == .none)
        #expect(HolmGestureIsolationPolicy.sectionHeaderAiEntry(aiEditable: false, isPreviewMode: true, allowPointToEditInPreview: true, hasHandler: false) == .none)
    }

    @Test func aiModifyAvailable_gatesSelectionAndLockedPreview() {
        #expect(HolmGestureIsolationPolicy.aiModifyAvailable(enabled: true, isPreviewMode: false, allowPointToEditInPreview: false, isSelectionMode: false, hasHandler: true) == true)
        #expect(HolmGestureIsolationPolicy.aiModifyAvailable(enabled: true, isPreviewMode: true, allowPointToEditInPreview: true, isSelectionMode: false, hasHandler: true) == true)
        // Selection mode disables every entry even in normal edit mode.
        #expect(HolmGestureIsolationPolicy.aiModifyAvailable(enabled: true, isPreviewMode: false, allowPointToEditInPreview: false, isSelectionMode: true, hasHandler: true) == false)
        // Locked preview disables it.
        #expect(HolmGestureIsolationPolicy.aiModifyAvailable(enabled: true, isPreviewMode: true, allowPointToEditInPreview: false, isSelectionMode: false, hasHandler: true) == false)
        // Missing handler / disabled flag.
        #expect(HolmGestureIsolationPolicy.aiModifyAvailable(enabled: true, isPreviewMode: false, allowPointToEditInPreview: false, isSelectionMode: false, hasHandler: false) == false)
        #expect(HolmGestureIsolationPolicy.aiModifyAvailable(enabled: false, isPreviewMode: false, allowPointToEditInPreview: false, isSelectionMode: false, hasHandler: true) == false)
    }

    // MARK: - Hover state dedup (the oscillation contract)

    @Test func hoverTracker_coalescesRepeatedEventsAndNeverOscillates() {
        var tracker = AiHoverTracker()
        #expect(tracker.isHovered == false)
        // First enter publishes true.
        #expect(tracker.update(true) == true)
        // Duplicate enter events (as SwiftUI can emit) must NOT re-publish / re-insert.
        #expect(tracker.update(true) == nil)
        #expect(tracker.update(true) == nil)
        #expect(tracker.isHovered == true)
        // Leave publishes false once; repeated leaves are coalesced.
        #expect(tracker.update(false) == false)
        #expect(tracker.update(false) == nil)
        #expect(tracker.isHovered == false)
    }

    @Test func hoverTracker_resetOnAvailabilityLoss_emitsLeaveExactlyOnce() {
        var hovering = AiHoverTracker(isHovered: true)
        // Availability revoked while hovered: clear + emit false once.
        #expect(hovering.didBecomeUnavailable() == false)
        #expect(hovering.isHovered == false)
        #expect(hovering.didBecomeUnavailable() == nil)
        // Not hovered: nothing to clear.
        var idle = AiHoverTracker()
        #expect(idle.didBecomeUnavailable() == nil)
    }

    @Test func capsuleVisibility_requiresFlagAvailabilityAndHover() {
        #expect(AiCapsuleVisibility.shouldShow(showsHoverCapsule: true, available: true, hovered: true) == true)
        // Mutual-exclusion switch: a header with its own inline button passes false, so the
        // capsule can never render even when hovered and available.
        #expect(AiCapsuleVisibility.shouldShow(showsHoverCapsule: false, available: true, hovered: true) == false)
        #expect(AiCapsuleVisibility.shouldShow(showsHoverCapsule: true, available: false, hovered: true) == false)
        #expect(AiCapsuleVisibility.shouldShow(showsHoverCapsule: true, available: true, hovered: false) == false)
        #expect(AiCapsuleVisibility.shouldShow(showsHoverCapsule: false, available: false, hovered: false) == false)
    }

    // MARK: - Structural hover-region guarantee

    @Test func hoverRegion_unionOfContentAndCapsuleAlwaysCoversCapsule() {
        // A top-trailing capsule inside the content card (the production `.padding(6)` layout).
        let content = CGRect(x: 0, y: 0, width: 420, height: 220)
        let capsule = CGRect(x: 340, y: 196, width: 74, height: 24)
        let region = AiHoverRegionGeometry.hoverRegion(content: content, capsule: capsule)
        #expect(region == content) // capsule is within content here
        #expect(AiHoverRegionGeometry.capsuleIsCovered(content: content, capsule: capsule) == true)
        // General case: a capsule that extends beyond the content edge expands the union, and the
        // outermost (post-overlay) tracker still contains it.
        let protruding = CGRect(x: 400, y: 210, width: 90, height: 30)
        let union = AiHoverRegionGeometry.hoverRegion(content: content, capsule: protruding)
        #expect(union.maxX == 490)
        #expect(union.maxY == 240)
        #expect(AiHoverRegionGeometry.capsuleIsCovered(content: content, capsule: protruding) == true)
        // No capsule: region is just the content.
        #expect(AiHoverRegionGeometry.hoverRegion(content: content, capsule: nil) == content)
    }

    @Test func sourceOrdersOverlayBeforeOnHover_andWiresSingleEntryPolicy() throws {
        let packageRoot = try Self.packageRoot()
        let renderContext = packageRoot
            .appendingPathComponent("HolmKit/Sources/HolmKit/Primitives/RenderContext.swift")
        let layoutPrimitives = packageRoot
            .appendingPathComponent("HolmKit/Sources/HolmKit/Primitives/LayoutPrimitives.swift")
        let rc = try String(contentsOf: renderContext, encoding: .utf8)
        let lp = try String(contentsOf: layoutPrimitives, encoding: .utf8)

        guard let modifierStart = rc.range(of: "struct AiModifyContextModifier")?.lowerBound,
              let overlayRange = rc.range(of: ".overlay(alignment: .topTrailing)", range: modifierStart..<rc.endIndex),
              let hoverRange = rc.range(of: ".onHover { hovering in", range: modifierStart..<rc.endIndex) else {
            Issue.record("AiModifyContextModifier topology markers not found")
            return
        }
        // The overlay must be installed BEFORE .onHover so the tracker is the outermost region.
        #expect(overlayRange.lowerBound < hoverRange.lowerBound)
        // The header-only path must suppress the capsule whenever the inline entry is selected.
        #expect(lp.contains("showsHoverCapsule: headerCapsuleAllowed"))
        #expect(lp.contains("sectionHeaderAiEntry("))
    }

    // MARK: - Hosted real-section click callbacks

    @Test func quickAddSection_singleAiEntryFiresExactCallback() async throws {
        let fixture = Self.quickAddArena()
        let spy = CallSpy()
        let context = Self.makeContext(arena: fixture.arena, spy: spy)
        let section = HolmSectionView(node: fixture.section, props: SectionProps(title: "快捷打卡", aiEditable: true), context: context)
        let window = try await Self.tapTopRightAiProxy(rootView: section, width: 440, height: 240)
        defer { window.orderOut(nil) }
        #expect(spy.calls == [AiCall(id: "sec_quick_add", prompt: nil)])
    }

    @Test func stampGridSection_headerOnlyAiEntryFiresExactCallback() async throws {
        let arena = Self.stampArena()
        let spy = CallSpy()
        let context = Self.makeContext(arena: arena, spy: spy)
        let node = arena.nodes[0]
        // The interactive StampGrid descendant forces the header-only A7 target.
        let target = HolmGestureIsolationPolicy.sectionAiModifyTarget(
            hasHeader: true,
            containsInteractiveChild: HolmGestureIsolationPolicy.subtreeContainsInteractivePrimitive(node: node, in: arena)
        )
        #expect(target == .headerOnly)
        let section = HolmSectionView(node: node, props: SectionProps(title: "习惯打卡", aiEditable: true), context: context)
        let window = try await Self.tapTopRightAiProxy(rootView: section, width: 440, height: 220)
        defer { window.orderOut(nil) }
        #expect(spy.calls == [AiCall(id: "sec_stamp", prompt: nil)])
    }

    @Test func plainTitledSection_singleAiEntryFiresExactCallback() async throws {
        let arena = Self.plainArena()
        let spy = CallSpy()
        let context = Self.makeContext(arena: arena, spy: spy)
        let section = HolmSectionView(node: arena.nodes[0], props: SectionProps(title: "今日概览", aiEditable: true), context: context)
        let window = try await Self.tapTopRightAiProxy(rootView: section, width: 440, height: 180)
        defer { window.orderOut(nil) }
        #expect(spy.calls == [AiCall(id: "sec_plain", prompt: nil)])
    }

    // MARK: - Forced-hover capsule presence (real proxy tree)

    @Test func forcedHover_capsulePresentOnlyWhenAllowedAndClickable() async throws {
        let spy = CallSpy()
        let context = Self.makeContext(arena: Self.plainArena(), spy: spy)

        let allowed = Color.clear
            .frame(width: 300, height: 160)
            .modifier(AiModifyContextModifier(
                irNodeId: "capsule_only", enabled: true, context: context,
                showsHoverCapsule: true, initialHovered: true
            ))
        let (window, hosting) = Self.mountBorderless(allowed, width: 300, height: 160)
        defer { window.orderOut(nil) }
        await Self.pump(0.25)
        let proxies = Self.keyViewProxies(hosting)
        #expect(proxies.count >= 1)
        try Self.tap(proxies[0], in: window)
        await Self.pump(0.15)
        #expect(spy.calls == [AiCall(id: "capsule_only", prompt: nil)])
    }

    @Test func forcedHover_capsuleAbsentWhenSuppressed() async throws {
        let spy = CallSpy()
        let context = Self.makeContext(arena: Self.plainArena(), spy: spy)
        let suppressed = Color.clear
            .frame(width: 300, height: 160)
            .modifier(AiModifyContextModifier(
                irNodeId: "inline_only", enabled: true, context: context,
                showsHoverCapsule: false, initialHovered: true
            ))
        let (window, hosting) = Self.mountBorderless(suppressed, width: 300, height: 160)
        defer { window.orderOut(nil) }
        await Self.pump(0.25)
        // No button is rendered for the capsule; a bare Color hosts no KeyViewProxy.
        #expect(Self.keyViewProxies(hosting).isEmpty)
        #expect(spy.calls.isEmpty)
    }

    // MARK: - Evidence frames (opt-in: HOLM_WRITE_ITEM94_SHOTS=1)

    @Test func writeItem94EvidenceShots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_ITEM94_SHOTS"] == "1" else { return }
        let dir = try Self.evidenceDirectory()
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

        let quick = Self.quickAddArena()
        let chipsNode = quick.arena.children(of: quick.section).first!
        let editContext = Self.makeContext(arena: quick.arena, spy: CallSpy())

        // AFTER: the real production section in edit mode — exactly one inline header entry,
        // chips rendered below (hosted capture lays out the horizontal ScrollView correctly).
        let editSection = HolmSectionView(
            node: quick.section,
            props: SectionProps(title: "快捷打卡", aiEditable: true),
            context: editContext
        )
        let after = Self.shotCanvas(
            caption: "AFTER · 编辑模式：唯一「AI 修改」入口在标题行（hover 胶囊已互斥抑制）",
            captionColor: .init(red: 0.10, green: 0.45, blue: 0.20),
            content: editSection
        )
        try Self.writeHostedPNG(after, width: 500, height: 176,
                                name: "item94-after-edit-single-entry.png", directory: dir)

        // BEFORE reconstruction: the old headerOnly topology rendered the persistent inline
        // button AND the hover capsule at the same header corner. The real modifier is forced
        // hovered via its test-only initialHovered seam; the two entries' ~14pt offset overlap is
        // the duplicate text/ghost the Owner reported.
        let before = Self.shotCanvas(
            caption: "BEFORE（按旧拓扑重建）：行内按钮 + hover 胶囊同时存在 → 重复文字/残影/闪烁",
            captionColor: .init(red: 0.65, green: 0.12, blue: 0.12),
            content: Item94HeaderCard(
                context: editContext, chipsNode: chipsNode,
                showsInlineButton: true, forcesHoverCapsule: true
            )
        )
        try Self.writeHostedPNG(before, width: 500, height: 176,
                                name: "item94-before-double-entry-reconstructed.png", directory: dir)

        // PREVIEW point-to-edit: inline button absent; the real modifier's capsule forced
        // visible is the sole entry at its exact header-anchored position inside the padding.
        let previewContext = Self.makeContext(arena: quick.arena, spy: CallSpy(),
                                              isPreviewMode: true, allowPointToEditInPreview: true)
        let preview = Self.shotCanvas(
            caption: "PREVIEW · 点选编辑：行内按钮隐藏，hover 胶囊为唯一入口（位于右上内边距内）",
            captionColor: .init(red: 0.12, green: 0.30, blue: 0.65),
            content: Item94HeaderCard(
                context: previewContext, chipsNode: chipsNode,
                showsInlineButton: false, forcesHoverCapsule: true
            )
        )
        try Self.writeHostedPNG(preview, width: 500, height: 176,
                                name: "item94-preview-capsule-only.png", directory: dir)
    }

    // MARK: - Fixtures

    static func makeContext(
        arena: ResolvedArena,
        spy: CallSpy,
        isPreviewMode: Bool = false,
        allowPointToEditInPreview: Bool = false,
        isSelectionMode: Bool = false
    ) -> RenderContext {
        let store = IslandStore(engine: HolmEngineService(client: SpyEngineClient()))
        return RenderContext(
            arena: arena,
            store: store,
            viewId: "home",
            isPreviewMode: isPreviewMode,
            allowPointToEditInPreview: allowPointToEditInPreview,
            onRequestAiModify: { id, prompt in spy.handle(id, prompt) },
            isSelectionMode: isSelectionMode
        )
    }

    /// Synthetic analogue of the Owner's 「快捷打卡」 card: an action-chips row with three pills.
    static func quickAddArena() -> (arena: ResolvedArena, section: FlatResolvedNode) {
        let action = ActionInvocation(actionId: "quick_checkin")
        let chips = [
            FlatResolvedNode(irNodeId: "chip_espresso", renderId: "chip_espresso",
                             kind: .chipItem(ChipItemProps(label: "浓缩 +65mg", action: action))),
            FlatResolvedNode(irNodeId: "chip_americano", renderId: "chip_americano",
                             kind: .chipItem(ChipItemProps(label: "冰美式 +120mg", action: action))),
            FlatResolvedNode(irNodeId: "chip_latte", renderId: "chip_latte",
                             kind: .chipItem(ChipItemProps(label: "热拿铁 +85mg", action: action))),
        ]
        let chipsNode = FlatResolvedNode(
            irNodeId: "quick_chips", renderId: "quick_chips",
            kind: .actionChips(ActionChipsProps(scrollable: true)),
            childrenIndices: [2, 3, 4]
        )
        let section = FlatResolvedNode(
            irNodeId: "sec_quick_add", renderId: "sec_quick_add",
            kind: .section(SectionProps(title: "快捷打卡", aiEditable: true)),
            childrenIndices: [1]
        )
        let arena = ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0,
                                  nodes: [section, chipsNode] + chips)
        return (arena, section)
    }

    static func stampArena() -> ResolvedArena {
        let stamp = FlatResolvedNode(
            irNodeId: "stamp_habit", renderId: "stamp_habit",
            kind: .stampGrid(StampGridProps(title: "习惯打卡", cells: []), onStamp: nil)
        )
        let section = FlatResolvedNode(
            irNodeId: "sec_stamp", renderId: "sec_stamp",
            kind: .section(SectionProps(title: "习惯打卡", aiEditable: true)),
            childrenIndices: [1]
        )
        return ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0,
                             nodes: [section, stamp])
    }

    static func plainArena() -> ResolvedArena {
        let section = FlatResolvedNode(
            irNodeId: "sec_plain", renderId: "sec_plain",
            kind: .section(SectionProps(title: "今日概览", aiEditable: true))
        )
        return ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0,
                             nodes: [section])
    }

    // MARK: - Hosted AppKit harness (in-process synthesis only; no global input)

    struct AiCall: Equatable {
        let id: String
        let prompt: String?
    }

    final class CallSpy {
        var calls: [AiCall] = []
        func handle(_ id: String, _ prompt: String?) { calls.append(AiCall(id: id, prompt: prompt)) }
    }

    static func mountBorderless<V: View>(_ root: V, width: CGFloat, height: CGFloat)
    -> (NSWindow, NSHostingView<AnyView>) {
        // Pin the root to the window size: an unconstrained section lets NSHostingView shrink the
        // window to its fitting height and clip the header (the AI proxy then maps outside).
        let framed = AnyView(root.frame(width: width, height: height))
        let hosting = NSHostingView(rootView: framed)
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: width, height: height),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = hosting
        window.setFrame(NSRect(x: 120, y: 120, width: width, height: height), display: true)
        window.orderFrontRegardless()
        hosting.layoutSubtreeIfNeeded()
        spin(0.2)
        return (window, hosting)
    }

    static func tapTopRightAiProxy<V: View>(rootView: V, width: CGFloat, height: CGFloat) async throws -> NSWindow {
        let (window, hosting) = mountBorderless(rootView, width: width, height: height)
        await pump(0.25)
        let proxies = keyViewProxies(hosting)
        // The inline header entry is the rightmost control in the top header band; the pill chips
        // sit below and never reach its trailing x.
        guard let proxy = proxies.max(by: { windowX($0, in: window) < windowX($1, in: window) }) else {
            throw Item94TestError.noAiProxy
        }
        try tap(proxy, in: window)
        await pump(0.2)
        return window
    }

    static func windowX(_ view: NSView, in window: NSWindow) -> CGFloat {
        view.convert(NSPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil).x
    }

    static func tap(_ proxy: NSView, in window: NSWindow) throws {
        let point = proxy.convert(NSPoint(x: proxy.bounds.midX, y: proxy.bounds.midY), to: nil)
        let now = ProcessInfo.processInfo.systemUptime
        guard let down = NSEvent.mouseEvent(with: .leftMouseDown, location: point, modifierFlags: [],
                                            timestamp: now, windowNumber: window.windowNumber,
                                            context: nil, eventNumber: 0, clickCount: 1, pressure: 1),
              let up = NSEvent.mouseEvent(with: .leftMouseUp, location: point, modifierFlags: [],
                                          timestamp: now, windowNumber: window.windowNumber,
                                          context: nil, eventNumber: 0, clickCount: 1, pressure: 0) else {
            throw Item94TestError.eventCreationFailed
        }
        window.sendEvent(down)
        window.sendEvent(up)
    }

    static func keyViewProxies(_ view: NSView) -> [NSView] {
        var out: [NSView] = []
        if String(describing: type(of: view)) == "KeyViewProxy" { out.append(view) }
        for sub in view.subviews { out.append(contentsOf: keyViewProxies(sub)) }
        return out
    }

    static nonisolated func spin(_ seconds: TimeInterval) {
        RunLoop.main.run(until: Date().addingTimeInterval(seconds))
    }

    static func pump(_ seconds: TimeInterval) async {
        try? await Task.sleep(for: .seconds(seconds))
        spin(0.05)
    }

    // MARK: - Evidence rendering (hosted window snapshot)

    static func shotCanvas<Content: View>(caption: String, captionColor: Color, content: Content) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(caption)
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(captionColor)
            content
            Spacer(minLength: 0)
        }
        .padding(18)
        .frame(width: 500, height: 176, alignment: .topLeading)
        .background(Color(red: 0.965, green: 0.965, blue: 0.975))
        .environment(\.colorScheme, .light)
    }

    /// Captures a real hosted `NSHostingView` after the run loop has laid it out. Unlike
    /// `ImageRenderer`, this paints lazy `ScrollView` content (the three quick-check chips).
    static func writeHostedPNG<Content: View>(_ root: Content, width: CGFloat, height: CGFloat,
                                             name: String, directory: URL) throws {
        let hosting = NSHostingView(rootView: AnyView(root))
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: width, height: height),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.contentView = hosting
        window.setFrame(NSRect(x: 120, y: 120, width: width, height: height), display: true)
        window.orderFrontRegardless()
        hosting.layoutSubtreeIfNeeded()
        spin(0.35)
        hosting.layoutSubtreeIfNeeded()

        guard let rep = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds) else {
            throw Item94TestError.pngEncodingFailed
        }
        hosting.cacheDisplay(in: hosting.bounds, to: rep)
        guard let png = rep.representation(using: .png, properties: [:]) else {
            throw Item94TestError.pngEncodingFailed
        }
        let url = directory.appendingPathComponent(name)
        try png.write(to: url, options: .atomic)
        print("ITEM94_SHOT \(url.path) (\(png.count) bytes, \(rep.pixelsWide)x\(rep.pixelsHigh))")
    }

    static func packageRoot() throws -> URL {
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<10 {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("Package.swift").path) {
                return dir
            }
            dir = dir.deletingLastPathComponent()
        }
        throw Item94TestError.packageRootNotFound
    }

    static func evidenceDirectory() throws -> URL {
        let package = try packageRoot()
        return package.deletingLastPathComponent()
            .appendingPathComponent("evidence/item94-ai-capsule/shots", isDirectory: true)
    }
}

/// Static reconstruction of the 「快捷打卡」 header card for evidence frames. Uses the real
/// `AiModifyContextModifier` (with its test-only `initialHovered` seam) and the real chip tree,
/// so the forced capsule sits at the exact production geometry. Used only for the BEFORE /
/// PREVIEW frames that need a hover-visible capsule in a still image.
private struct Item94HeaderCard: View {
    let context: RenderContext
    let chipsNode: FlatResolvedNode
    let showsInlineButton: Bool
    let forcesHoverCapsule: Bool

    var body: some View {
        let childContext = context.entering(chipsNode)
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .firstTextBaseline) {
                Text("快捷打卡")
                    .font(.system(.headline, weight: .semibold))
                    .foregroundStyle(.primary)
                Spacer()
                if showsInlineButton, let handler = context.onRequestAiModify {
                    Button {
                        handler("sec_quick_add", nil)
                    } label: {
                        Label("AI 修改", systemImage: "sparkles")
                            .font(.system(.caption, weight: .medium))
                            .foregroundStyle(context.accentColor)
                    }
                    .buttonStyle(.plain)
                }
            }
            .modifier(
                AiModifyContextModifier(
                    irNodeId: "sec_quick_add",
                    enabled: true,
                    context: context,
                    showsHoverCapsule: forcesHoverCapsule,
                    initialHovered: forcesHoverCapsule
                )
            )

            ArenaNodeView(node: chipsNode, context: childContext)
        }
        .padding(DesignTokens.Spacing.md)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }
}

enum Item94TestError: Error {
    case noAiProxy
    case eventCreationFailed
    case pngEncodingFailed
    case packageRootNotFound
}

#endif
