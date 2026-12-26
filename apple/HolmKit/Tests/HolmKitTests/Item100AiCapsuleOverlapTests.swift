import AppKit
import SwiftUI
import Testing
@testable import HolmKit

#if os(macOS)

/// Item 100 regression suite — the macOS hover "AI 修改" capsule vs the native trailing controls
/// and data that share the header's top-trailing corner.
///
/// Coverage:
/// 1. Pure deterministic planner `AiCapsuleAvoidance.plan`: placement left of the *measured*
///    trailing cluster, historical 6pt inset with no cluster, explicit extra clearance, dynamic
///    CN/EN capsule widths, and `nil` (hide) when the target is too narrow or the leading title
///    collides.
/// 2. Real hosted `NSHostingView` geometry read from `_FocusRingView` frames (the same bounds
///    AppKit hit-tests) plus synthesized `NSEvent` clicks: PebbleJar (overflow badge + 摇一摇),
///    TactileDial (value editor + −/+ steppers), HolmCompareSliderView (export), HolmSectionView
///    (collapse chevron). Capsule and control frames are disjoint and every control routes to its
///    own action; the capsule routes to AI modify.
/// 3. Narrow-width hide branch: the capsule ring is absent while the steppers remain and fire.
/// 4. Retention: the right-click context menu and the VoiceOver action stay attached outside the
///    `plan == nil` hide gate (hosted AX trees are empty for NSHostingView in this toolchain, so
///    this is a source-wiring assertion — the same precedent as Item 94).
/// 5. Source audit: every audited trailing accessory cluster carries a geometry marker.
@Suite("Item100 — AI capsule trailing avoidance", .serialized)
@MainActor
struct Item100AiCapsuleOverlapTests {

    // MARK: - Hosted geometry / event harness

    struct Ring {
        let view: NSView
        let frame: CGRect
    }

    static func collectRings(_ view: NSView) -> [Ring] {
        var out: [Ring] = []
        func walk(_ v: NSView) {
            if String(describing: type(of: v)) == "_FocusRingView" {
                out.append(Ring(view: v, frame: v.convert(v.bounds, to: nil)))
            }
            for sub in v.subviews { walk(sub) }
        }
        walk(view)
        return out
    }

    static func xSorted(_ rings: [Ring]) -> [Ring] {
        rings.sorted { $0.frame.minX < $1.frame.minX }
    }

    /// Polls the real view tree until `match` holds (or the timeout elapses), returning the latest
    /// snapshot. Measurement/preference propagation lands one or more layout passes after mount.
    static func pollRings(
        _ hosting: NSView,
        timeout: TimeInterval = 4,
        match: ([Ring]) -> Bool
    ) async -> [Ring] {
        let deadline = Date().addingTimeInterval(timeout)
        var snapshot = collectRings(hosting)
        while !match(snapshot), Date() < deadline {
            await Item94AiModifyCapsuleTests.pump(0.12)
            snapshot = collectRings(hosting)
        }
        return snapshot
    }

    static func tap(_ ring: Ring, in window: NSWindow) throws {
        try Item94AiModifyCapsuleTests.tap(ring.view, in: window)
    }

    static func writeSnapshot(_ hosting: NSView, to url: URL) throws {
        guard let rep = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds) else {
            throw NSError(domain: "Item100Shot", code: 1,
                          userInfo: [NSLocalizedDescriptionKey: "bitmap rep unavailable"])
        }
        hosting.cacheDisplay(in: hosting.bounds, to: rep)
        guard let png = rep.representation(using: .png, properties: [:]) else {
            throw NSError(domain: "Item100Shot", code: 2,
                          userInfo: [NSLocalizedDescriptionKey: "PNG encoding failed"])
        }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        try png.write(to: url, options: .atomic)
        print("ITEM100_SHOT \(url.path) (\(png.count) bytes, \(rep.pixelsWide)x\(rep.pixelsHigh))")
    }

    /// Reference counters for non-AI actions, mirroring `Item94AiModifyCapsuleTests.CallSpy`.
    final class Counter {
        var count = 0
    }

    final class DoubleCollector {
        var values: [Double] = []
    }

    private static func expectClose(_ actual: CGFloat, _ expected: CGFloat,
                                    file: StaticString = #filePath, line: UInt = #line) {
        // Swift Testing's #expect macro takes sourceLocation implicitly; the explicit values are
        // printed in the comment so helper failures remain diagnosable.
        #expect(abs(actual - expected) < 0.01,
                "expected \(expected), got \(actual) @ \(file):\(line)")
    }

    // MARK: - Pure planner

    @Test func plan_placesCapsuleWithClearGapLeftOfMeasuredTrailingCluster() {
        let bounds = CGRect(x: 0, y: 0, width: 460, height: 120)
        // Measured badge + 摇一摇 cluster in the modifier's coordinate space.
        let trailing = CGRect(x: 341, y: 12, width: 105, height: 26)
        let plan = AiCapsuleAvoidance.plan(
            contentBounds: bounds,
            leadingFrame: nil,
            trailingFrame: trailing,
            capsuleSize: CGSize(width: 68, height: 23)
        )
        #expect(plan != nil)
        guard let plan else { return }
        let expectedRight = trailing.minX - AiCapsuleAvoidance.clusterGap
        Self.expectClose(plan.frame.maxX, expectedRight)
        Self.expectClose(trailing.minX - plan.frame.maxX, AiCapsuleAvoidance.clusterGap)
        Self.expectClose(plan.frame.minX, expectedRight - 68)
        Self.expectClose(plan.trailingPadding, bounds.maxX - plan.frame.maxX)
    }

    @Test func plan_withoutTrailingCluster_preservesHistoricalEdgeInset() {
        let bounds = CGRect(x: 0, y: 0, width: 320, height: 80)
        let plan = AiCapsuleAvoidance.plan(
            contentBounds: bounds,
            leadingFrame: nil,
            trailingFrame: nil,
            capsuleSize: AiCapsuleAvoidance.fallbackCapsuleSize
        )
        #expect(plan != nil)
        guard let plan else { return }
        #expect(plan.trailingPadding == AiCapsuleAvoidance.edgeInset)
        Self.expectClose(plan.frame.maxX, bounds.maxX - AiCapsuleAvoidance.edgeInset)
    }

    @Test func plan_extraTrailingClearanceShiftsCapsuleLeftAndClampsNegative() {
        let bounds = CGRect(x: 0, y: 0, width: 400, height: 80)
        let trailing = CGRect(x: 300, y: 10, width: 60, height: 26)
        let base = AiCapsuleAvoidance.plan(
            contentBounds: bounds, leadingFrame: nil, trailingFrame: trailing,
            capsuleSize: CGSize(width: 68, height: 23)
        )
        let extra = AiCapsuleAvoidance.plan(
            contentBounds: bounds, leadingFrame: nil, trailingFrame: trailing,
            capsuleSize: CGSize(width: 68, height: 23), extraTrailingClearance: 12
        )
        #expect(base != nil)
        #expect(extra != nil)
        guard let base, let extra else { return }
        Self.expectClose(extra.frame.maxX, base.frame.maxX - 12)
        Self.expectClose(extra.trailingPadding, base.trailingPadding + 12)
        // Negative explicit clearance is clamped to zero and matches the default plan.
        let clamped = AiCapsuleAvoidance.plan(
            contentBounds: bounds, leadingFrame: nil, trailingFrame: trailing,
            capsuleSize: CGSize(width: 68, height: 23), extraTrailingClearance: -5
        )
        #expect(clamped == base)
    }

    @Test func plan_usesMeasuredCapsuleWidthForDynamicCNAndENLabels() {
        let bounds = CGRect(x: 0, y: 0, width: 460, height: 80)
        let trailing = CGRect(x: 360, y: 10, width: 80, height: 26)
        let cn = AiCapsuleAvoidance.plan(
            contentBounds: bounds, leadingFrame: nil, trailingFrame: trailing,
            capsuleSize: CGSize(width: 68, height: 23)
        )
        let en = AiCapsuleAvoidance.plan(
            contentBounds: bounds, leadingFrame: nil, trailingFrame: trailing,
            capsuleSize: CGSize(width: 84, height: 23)
        )
        #expect(cn != nil)
        #expect(en != nil)
        guard let cn, let en else { return }
        // Right edge is pinned to the same limit; a wider label extends further left.
        Self.expectClose(cn.frame.maxX, en.frame.maxX)
        Self.expectClose(en.frame.minX, cn.frame.minX - 16)
        #expect(en.trailingPadding == cn.trailingPadding)
    }

    @Test func plan_returnsNilWhenTargetIsTooNarrow() {
        // An 88pt fallback capsule cannot clear the leading 6pt inset in a 50pt target.
        let plan = AiCapsuleAvoidance.plan(
            contentBounds: CGRect(x: 0, y: 0, width: 50, height: 60),
            leadingFrame: nil,
            trailingFrame: nil,
            capsuleSize: AiCapsuleAvoidance.fallbackCapsuleSize
        )
        #expect(plan == nil)
    }

    @Test func plan_returnsNilWhenCapsuleCollidesWithLeadingTitle() {
        let bounds = CGRect(x: 0, y: 0, width: 300, height: 80)
        let leadingTitle = CGRect(x: 14, y: 10, width: 220, height: 24)
        let plan = AiCapsuleAvoidance.plan(
            contentBounds: bounds,
            leadingFrame: leadingTitle,
            trailingFrame: nil,
            capsuleSize: CGSize(width: 88, height: 26)
        )
        #expect(plan == nil)
    }

    @Test func plan_returnsNilForInvalidMeasurements() {
        let bounds = CGRect(x: 0, y: 0, width: 300, height: 80)
        #expect(AiCapsuleAvoidance.plan(
            contentBounds: .zero, leadingFrame: nil, trailingFrame: nil,
            capsuleSize: CGSize(width: 88, height: 26)) == nil)
        #expect(AiCapsuleAvoidance.plan(
            contentBounds: bounds, leadingFrame: nil, trailingFrame: nil,
            capsuleSize: .zero) == nil)
        #expect(AiCapsuleAvoidance.plan(
            contentBounds: CGRect(x: 0, y: 0, width: CGFloat.nan, height: 80),
            leadingFrame: nil, trailingFrame: nil,
            capsuleSize: CGSize(width: 88, height: 26)) == nil)
    }

    // MARK: - PebbleJar: badge + 摇一摇

    @Test func pebbleJar_capsuleAndShakeAreDisjointAndIndependentlyClickable() async throws {
        let spy = Item94AiModifyCapsuleTests.CallSpy()
        let context = Item94AiModifyCapsuleTests.makeContext(
            arena: Item94AiModifyCapsuleTests.plainArena(), spy: spy)
        let shakes = Counter()
        let items = (0..<64).map {
            PebbleItemModel(recordId: "p\($0)", label: "项\($0)", value: Double($0),
                            tone: .accent, dateLabel: "12-24")
        }
        // reduceMotion(false) keeps the 摇一摇 button mounted (static mode hides it); the 64 items
        // against capacity 60 also produce the +4 overflow badge to the left of the button.
        let root = PebbleJarView(
            title: "心情石", items: items, capacity: 60,
            irNodeId: "pb_1", renderContext: context,
            onShake: { shakes.count += 1 }
        )
        .holmAiCapsuleForceHover()
        .holmPebbleJarReduceMotion(false)

        let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
            root.frame(width: 460, height: 520), width: 460, height: 520)
        defer { window.orderOut(nil) }

        let headerRings = await Self.pollRings(hosting) { snapshot in
            snapshot.filter { $0.frame.minY > 400 }.count == 2
        }
        let header = Self.xSorted(headerRings.filter { $0.frame.minY > 400 })
        #expect(header.count == 2, "expected capsule + shake rings, got \(header.map(\.frame))")
        guard header.count == 2 else { return }
        let capsule = header[0]
        let shake = header[1]
        #expect(capsule.frame.width >= 56)
        #expect(capsule.frame.maxX < shake.frame.minX)
        // The planner guarantees an 8pt gap to the measured cluster (badge + button); the actual
        // shake button starts after the badge, so the capsule→button gap is even larger.
        #expect(shake.frame.minX - capsule.frame.maxX >= 7)

        try Self.tap(capsule, in: window)
        await Item94AiModifyCapsuleTests.pump(0.3)
        #expect(spy.calls.count == 1)
        #expect(spy.calls.first?.id == "pb_1")
        #expect(shakes.count == 0)

        // Re-enumerate after the first click; tap the shake button itself.
        let fresh = Self.xSorted(Self.collectRings(hosting).filter { $0.frame.minY > 400 })
        #expect(fresh.count == 2)
        guard fresh.count == 2 else { return }
        try Self.tap(fresh[1], in: window)
        await Item94AiModifyCapsuleTests.pump(0.5)
        #expect(shakes.count == 1)
        #expect(spy.calls.count == 1, "shake tap must not route to AI modify")
    }

    // MARK: - TactileDial: value editor + −/+ steppers

    @Test func tactileDial_capsuleValueAndSteppersAreDisjointAndPlusFires() async throws {
        let spy = Item94AiModifyCapsuleTests.CallSpy()
        let context = Item94AiModifyCapsuleTests.makeContext(
            arena: Item94AiModifyCapsuleTests.plainArena(), spy: spy)
        let changes = DoubleCollector()
        let props = TactileDialProps(label: "专注时长", value: 5, min: 0, max: 10,
                                      step: 1, unit: "分")
        let root = HolmTactileDialView(
            props: props, irNodeId: "dial_1", renderContext: context
        ) { value in
            changes.values.append(value)
        }
        .holmAiCapsuleForceHover()

        let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
            root.frame(width: 420, height: 260), width: 420, height: 260)
        defer { window.orderOut(nil) }

        // The large drag surface is itself focusable; exclude it by minY (surface starts ~62) and
        // width. The header band holds capsule + value + minus + plus.
        let isHeader: (Ring) -> Bool = { $0.frame.minY > 110 && $0.frame.width < 120 }
        let rings = await Self.pollRings(hosting) { snapshot in
            snapshot.filter(isHeader).count == 4
        }
        let header = Self.xSorted(rings.filter(isHeader))
        #expect(header.count == 4, "expected capsule/value/minus/plus, got \(header.map(\.frame))")
        guard header.count == 4 else { return }
        let capsule = header[0]
        let valueEditor = header[1]
        let minus = header[2]
        let plus = header[3]
        #expect(capsule.frame.width >= 56)
        for (left, right) in zip(header, header.dropFirst()) {
            #expect(left.frame.maxX <= right.frame.minX + 0.5,
                    "header rings overlap: \(left.frame) vs \(right.frame)")
        }
        #expect(valueEditor.frame.minX - capsule.frame.maxX >= 7)
        #expect(minus.frame.minX > valueEditor.frame.maxX)
        #expect(plus.frame.minX > minus.frame.maxX)

        try Self.tap(capsule, in: window)
        await Item94AiModifyCapsuleTests.pump(0.3)
        #expect(spy.calls.map(\.id) == ["dial_1"])
        #expect(changes.values.isEmpty)

        let fresh = Self.xSorted(Self.collectRings(hosting).filter(isHeader))
        guard fresh.count == 4 else {
            #expect(Bool(false), "stepper rings disappeared after capsule tap")
            return
        }
        try Self.tap(fresh[3], in: window) // plus (rightmost)
        await Item94AiModifyCapsuleTests.pump(0.3)
        #expect(changes.values == [6.0])
        #expect(spy.calls.count == 1)
    }

    // MARK: - CompareSlider: export

    @Test func compareSlider_capsuleAndExportAreDisjointAndEachFires() async throws {
        let spy = Item94AiModifyCapsuleTests.CallSpy()
        let context = Item94AiModifyCapsuleTests.makeContext(
            arena: Item94AiModifyCapsuleTests.plainArena(), spy: spy)
        let exports = Counter()
        let pair = ComparePairItemModel(
            recordId: "p1", beforeAttachmentId: "b1", afterAttachmentId: "a1",
            beforeText: "旧", afterText: "新")
        let props = CompareSliderProps(title: "修复前后", allowExportCard: true, pairs: [pair])
        let root = HolmCompareSliderView(
            props: props, irNodeId: "cmp_1", renderContext: context,
            imageLoader: { _ in nil },
            onExportPng: { _ in exports.count += 1 }
        )
        .holmAiCapsuleForceHover()

        let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
            root.frame(width: 460, height: 420), width: 460, height: 420)
        defer { window.orderOut(nil) }

        let rings = await Self.pollRings(hosting) { snapshot in
            snapshot.filter { $0.frame.minY > 330 }.count == 2
        }
        let header = Self.xSorted(rings.filter { $0.frame.minY > 330 })
        #expect(header.count == 2, "expected capsule + export, got \(header.map(\.frame))")
        guard header.count == 2 else { return }
        let capsule = header[0]
        let exportButton = header[1]
        #expect(capsule.frame.width >= 56)
        #expect(exportButton.frame.width >= 60)
        #expect(capsule.frame.maxX < exportButton.frame.minX)
        #expect(exportButton.frame.minX - capsule.frame.maxX >= 7)

        // Capsule first: AI fires, export must not.
        try Self.tap(capsule, in: window)
        await Item94AiModifyCapsuleTests.pump(0.3)
        #expect(spy.calls.map(\.id) == ["cmp_1"])
        #expect(exports.count == 0)

        // Export next: export callback fires exactly once.
        let fresh = Self.xSorted(Self.collectRings(hosting).filter { $0.frame.minY > 330 })
        #expect(fresh.count == 2)
        guard fresh.count == 2 else { return }
        try Self.tap(fresh[1], in: window)
        await Item94AiModifyCapsuleTests.pump(0.6)
        #expect(exports.count == 1)
        #expect(spy.calls.count == 1)
    }

    // MARK: - Section: collapse chevron

    @Test func section_capsuleAndChevronDisjointAndChevronCollapses() async throws {
        let spy = Item94AiModifyCapsuleTests.CallSpy()
        let arenaBundle = Item94AiModifyCapsuleTests.quickAddArena()
        // Preview + point-to-edit: inline AI button is hidden; hover capsule is the sole entry.
        let context = Item94AiModifyCapsuleTests.makeContext(
            arena: arenaBundle.arena, spy: spy,
            isPreviewMode: true, allowPointToEditInPreview: true)
        let props = SectionProps(title: "快捷打卡", collapsible: true, aiEditable: true)
        let root = HolmSectionView(node: arenaBundle.section, props: props, context: context)
            .holmAiCapsuleForceHover()

        // Top-aligned fixed frame: collapsing the content must not re-center the header.
        let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
            root.frame(width: 440, height: 220, alignment: .top), width: 440, height: 220)
        defer { window.orderOut(nil) }

        // Three chips (left content) + capsule + chevron (right header).
        let rings = await Self.pollRings(hosting) { snapshot in
            snapshot.count == 5
        }
        let rightHeader = rings.filter { $0.frame.minX > 320 }
        let leftChips = rings.filter { $0.frame.maxX <= 310 }
        #expect(rightHeader.count == 2, "expected capsule + chevron, got \(rightHeader.map(\.frame))")
        #expect(leftChips.count == 3, "expected three chips, got \(leftChips.map(\.frame))")
        guard rightHeader.count == 2 else { return }
        let header = Self.xSorted(rightHeader)
        let capsule = header[0]
        let chevron = header[1]
        #expect(capsule.frame.width >= 56)
        #expect(capsule.frame.maxX < chevron.frame.minX)
        #expect(chevron.frame.minX - capsule.frame.maxX >= 7)

        try Self.tap(capsule, in: window)
        await Item94AiModifyCapsuleTests.pump(0.3)
        #expect(spy.calls.map(\.id) == [arenaBundle.section.irNodeId])

        // Re-enumerate, tap the chevron, wait for the snappy collapse to remove the chips.
        let chevronRing = Self.xSorted(
            Self.collectRings(hosting).filter { $0.frame.minX > 320 }
        ).last
        guard let chevronRing else {
            #expect(Bool(false), "chevron ring missing")
            return
        }
        try Self.tap(chevronRing, in: window)
        let after = await Self.pollRings(hosting, timeout: 4) { snapshot in
            !snapshot.contains { $0.frame.maxX <= 310 }
        }
        let remainingLeft = after.filter { $0.frame.maxX <= 310 }
        #expect(remainingLeft.isEmpty, "chips should be removed after collapse")
        let remainingHeader = after.filter { $0.frame.minX > 320 }
        #expect(remainingHeader.count == 2, "capsule + chevron must survive collapse")
        #expect(spy.calls.count == 1, "chevron tap must not route to AI modify")
    }

    // MARK: - Narrow width: hide capsule, keep controls

    @Test func tactileDial_narrowWidthHidesCapsuleButSteppersRemainClickable() async throws {
        let spy = Item94AiModifyCapsuleTests.CallSpy()
        let context = Item94AiModifyCapsuleTests.makeContext(
            arena: Item94AiModifyCapsuleTests.plainArena(), spy: spy)
        let changes = DoubleCollector()
        let props = TactileDialProps(label: "专注时长", value: 5, min: 0, max: 10,
                                      step: 1, unit: "分")
        let root = HolmTactileDialView(
            props: props, irNodeId: "dial_narrow", renderContext: context
        ) { value in
            changes.values.append(value)
        }
        .holmAiCapsuleForceHover()

        // Measured threshold on this SDK: at 240pt the planner returns nil (leading title +
        // trailing cluster cannot both fit); value/minus/plus remain laid out.
        let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
            root.frame(width: 240, height: 260), width: 240, height: 260)
        defer { window.orderOut(nil) }

        let isHeader: (Ring) -> Bool = { $0.frame.minY > 110 && $0.frame.width < 120 }
        let rings = await Self.pollRings(hosting) { snapshot in
            snapshot.filter(isHeader).count == 3
        }
        let header = Self.xSorted(rings.filter(isHeader))
        #expect(header.count == 3, "expected value/minus/plus, got \(header.map(\.frame))")
        #expect(header.allSatisfy { $0.frame.width < 56 },
                "no capsule-sized ring may remain in the narrow header: \(header.map(\.frame))")

        // The rightmost control is the plus stepper and must still be hittable.
        guard let plus = header.last else { return }
        try Self.tap(plus, in: window)
        await Item94AiModifyCapsuleTests.pump(0.3)
        #expect(changes.values == [6.0])
        #expect(spy.calls.isEmpty, "hidden capsule must not leave an AI tap target")
    }

    // MARK: - Retention: context menu + VoiceOver action survive the hide gate

    @Test func contextMenuAndVoiceOverActionAreWiredOutsideThePlanGate() throws {
        let root = try Item94AiModifyCapsuleTests.packageRoot()
        let sourceURL = root.appendingPathComponent(
            "HolmKit/Sources/HolmKit/Primitives/RenderContext.swift")
        let source = try String(contentsOf: sourceURL, encoding: .utf8)

        // The context menu is a sibling modifier applied to `content` BEFORE the top-trailing
        // overlay that contains the `let plan = placement` hide gate, so it is always attached.
        guard let contextMenuRange = source.range(of: ".contextMenu {") else {
            Issue.record("RenderContext.swift is missing the .contextMenu modifier")
            return
        }
        guard let overlayRange = source.range(of: ".overlay(alignment: .topTrailing)") else {
            Issue.record("RenderContext.swift is missing the topTrailing capsule overlay")
            return
        }
        guard let planGateRange = source.range(of: "let plan = placement") else {
            Issue.record("RenderContext.swift is missing the plan placement gate")
            return
        }
        #expect(contextMenuRange.lowerBound < overlayRange.lowerBound)
        #expect(overlayRange.lowerBound < planGateRange.lowerBound)
        #expect(source.contains("Label(\"AI 修改此模块\""))

        // The VoiceOver action is attached by holmAiModifiableHeaderOnly independently of placement.
        #expect(source.contains(".accessibilityAction("))
        #expect(source.contains("用 AI 修改此区块"))
    }

    // MARK: - Audit inventory: every trailing accessory is marked for avoidance

    @Test func everyAuditedTrailingAccessoryClusterCarriesMarker() throws {
        let root = try Item94AiModifyCapsuleTests.packageRoot()
        let primitives = root.appendingPathComponent("HolmKit/Sources/HolmKit/Primitives")
        let expectations: [(file: String, tokens: [String])] = [
            ("PebbleJarView.swift", ["holm.pebbleJar.shake", "holm.pebbleJar.overflowBadge",
                                     "holmAiHeaderTrailingCluster()", "holmAiModifiableHeaderOnly("]),
            ("TactileDialView.swift", ["holm.tactileDial.value", "holm.tactileDial.stepMinus",
                                       "holm.tactileDial.stepPlus", "holmAiHeaderTrailingCluster()"]),
            ("MediaV5Primitives.swift", ["holm.compareSlider.export",
                                         "holmAiHeaderTrailingCluster()"]),
            ("LayoutPrimitives.swift", ["holm.section.collapse",
                                        "holmAiHeaderTrailingCluster()",
                                        "holmAiModifiableHeaderOnly("]),
            ("DataDisplayPrimitives.swift", ["holmAiHeaderTrailingCluster()",
                                             "holmAiHeaderLeadingCluster()"]),
            ("GamifyMediaPrimitives.swift", ["holmAiHeaderTrailingCluster()",
                                             "holmAiModifiable"]),
            ("MoodboardView.swift", ["holmAiHeaderTrailingCluster()", "holmAiModifiable"]),
            ("NativeSketchView.swift", ["holmAiHeaderTrailingCluster()", "holmAiModifiable"]),
            ("VisualPlotView.swift", ["holmAiHeaderTrailingCluster()", "holmAiModifiable"]),
        ]
        for expectation in expectations {
            let url = primitives.appendingPathComponent(expectation.file)
            let source = try String(contentsOf: url, encoding: .utf8)
            for token in expectation.tokens {
                #expect(source.contains(token),
                        "\(expectation.file) should contain \(token) for Item100 avoidance")
            }
        }
    }

    // MARK: - Evidence screenshots (opt-in: HOLM_WRITE_ITEM100_SHOTS=1)

    @Test func writeItem100EvidenceShots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_ITEM100_SHOTS"] == "1" else { return }
        let appleRoot = try Item94AiModifyCapsuleTests.packageRoot()
        let shotsDir = appleRoot.deletingLastPathComponent()
            .appendingPathComponent("evidence/item100-ai-capsule-overlap/shots", isDirectory: true)
        try FileManager.default.createDirectory(at: shotsDir, withIntermediateDirectories: true)

        // 1) PebbleJar — primary required evidence: capsule + badge + 摇一摇 side by side.
        do {
            let spy = Item94AiModifyCapsuleTests.CallSpy()
            let context = Item94AiModifyCapsuleTests.makeContext(
                arena: Item94AiModifyCapsuleTests.plainArena(), spy: spy)
            let items = (0..<64).map {
                PebbleItemModel(recordId: "p\($0)", label: "项\($0)", value: Double($0),
                                tone: .accent, dateLabel: "12-24")
            }
            let root = PebbleJarView(
                title: "心情石", items: items, capacity: 60,
                irNodeId: "pb_1", renderContext: context, onShake: {})
                .holmAiCapsuleForceHover()
                .holmPebbleJarReduceMotion(false)
            let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
                root.frame(width: 460, height: 520), width: 460, height: 520)
            defer { window.orderOut(nil) }
            _ = await Self.pollRings(hosting) { $0.filter { $0.frame.minY > 400 }.count == 2 }
            try Self.writeSnapshot(hosting, to: shotsDir.appendingPathComponent(
                "item100-pebblejar-shake-capsule.png"))
        }

        // 2) TactileDial — capsule left of value editor and steppers.
        do {
            let spy = Item94AiModifyCapsuleTests.CallSpy()
            let context = Item94AiModifyCapsuleTests.makeContext(
                arena: Item94AiModifyCapsuleTests.plainArena(), spy: spy)
            let props = TactileDialProps(label: "专注时长", value: 5, min: 0, max: 10,
                                          step: 1, unit: "分")
            let root = HolmTactileDialView(props: props, irNodeId: "dial_1",
                                            renderContext: context, onChange: { _ in })
                .holmAiCapsuleForceHover()
            let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
                root.frame(width: 420, height: 260), width: 420, height: 260)
            defer { window.orderOut(nil) }
            let isHeader: (Ring) -> Bool = { $0.frame.minY > 110 && $0.frame.width < 120 }
            _ = await Self.pollRings(hosting) { $0.filter(isHeader).count == 4 }
            try Self.writeSnapshot(hosting, to: shotsDir.appendingPathComponent(
                "item100-tactiledial-capsule-steppers.png"))
        }

        // 3) CompareSlider — capsule left of export.
        do {
            let spy = Item94AiModifyCapsuleTests.CallSpy()
            let context = Item94AiModifyCapsuleTests.makeContext(
                arena: Item94AiModifyCapsuleTests.plainArena(), spy: spy)
            let pair = ComparePairItemModel(recordId: "p1", beforeAttachmentId: "b1",
                                             afterAttachmentId: "a1",
                                             beforeText: "旧", afterText: "新")
            let props = CompareSliderProps(title: "修复前后", allowExportCard: true, pairs: [pair])
            let root = HolmCompareSliderView(
                props: props, irNodeId: "cmp_1", renderContext: context,
                imageLoader: { _ in nil }, onExportPng: { _ in })
                .holmAiCapsuleForceHover()
            let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
                root.frame(width: 460, height: 420), width: 460, height: 420)
            defer { window.orderOut(nil) }
            _ = await Self.pollRings(hosting) { $0.filter { $0.frame.minY > 330 }.count == 2 }
            try Self.writeSnapshot(hosting, to: shotsDir.appendingPathComponent(
                "item100-compareslider-capsule-export.png"))
        }

        // 4) Section — capsule left of collapse chevron (preview point-to-edit).
        do {
            let spy = Item94AiModifyCapsuleTests.CallSpy()
            let bundle = Item94AiModifyCapsuleTests.quickAddArena()
            let context = Item94AiModifyCapsuleTests.makeContext(
                arena: bundle.arena, spy: spy,
                isPreviewMode: true, allowPointToEditInPreview: true)
            let props = SectionProps(title: "快捷打卡", collapsible: true, aiEditable: true)
            let root = HolmSectionView(node: bundle.section, props: props, context: context)
                .holmAiCapsuleForceHover()
            let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
                root.frame(width: 440, height: 220, alignment: .top), width: 440, height: 220)
            defer { window.orderOut(nil) }
            _ = await Self.pollRings(hosting) { $0.count == 5 }
            try Self.writeSnapshot(hosting, to: shotsDir.appendingPathComponent(
                "item100-section-capsule-chevron.png"))
        }

        // 5) Narrow Dial — capsule hidden, steppers remain.
        do {
            let spy = Item94AiModifyCapsuleTests.CallSpy()
            let context = Item94AiModifyCapsuleTests.makeContext(
                arena: Item94AiModifyCapsuleTests.plainArena(), spy: spy)
            let props = TactileDialProps(label: "专注时长", value: 5, min: 0, max: 10,
                                          step: 1, unit: "分")
            let root = HolmTactileDialView(props: props, irNodeId: "dial_narrow",
                                            renderContext: context, onChange: { _ in })
                .holmAiCapsuleForceHover()
            let (window, hosting) = Item94AiModifyCapsuleTests.mountBorderless(
                root.frame(width: 240, height: 260), width: 240, height: 260)
            defer { window.orderOut(nil) }
            let isHeader: (Ring) -> Bool = { $0.frame.minY > 110 && $0.frame.width < 120 }
            _ = await Self.pollRings(hosting) { $0.filter(isHeader).count == 3 }
            try Self.writeSnapshot(hosting, to: shotsDir.appendingPathComponent(
                "item100-dial-narrow-capsule-hidden.png"))
        }
    }
}

#endif
