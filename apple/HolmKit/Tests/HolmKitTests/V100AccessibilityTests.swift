import CoreGraphics
import Foundation
import SwiftUI
import Testing
@testable import HolmKit

@Suite("Holm v1.0.0 Accessibility, Physics Sleep & Flagship Localization Tests")
@MainActor
struct V100AccessibilityTests {

    // MARK: - 1. VoiceOver Semantic Copy

    @Test("VisualPlot accessibility summary covers empty, points, band range, and reference lines in EN/ZH")
    func testVisualPlotAccessibilitySummary() {
        let emptyProps = VisualPlotProps(mark: "line", title: "Sleep Trend", points: [])
        #expect(HolmVisualPlotView.accessibilitySummary(props: emptyProps, isEnglish: true) == "No chart data available")
        #expect(HolmVisualPlotView.accessibilitySummary(props: emptyProps, isEnglish: false) == "暂无图表数据")

        let richProps = VisualPlotProps(
            mark: "band",
            title: "Screen-Free Minutes",
            points: [
                ChartPoint(x: "Day 1", y: 30, label: "D1"),
                ChartPoint(x: "Day 2", y: 45, label: "D2"),
                ChartPoint(x: "Day 3", y: 60, label: "D3"),
            ],
            bandRanges: [
                PlotBandRange(low: 20, high: 50),
                PlotBandRange(low: 25, high: 55),
                PlotBandRange(low: 30, high: 60),
            ],
            referenceLines: [
                PlotReferenceLine(value: 45, label: "Target", dashed: true),
            ]
        )

        let enSummary = HolmVisualPlotView.accessibilitySummary(props: richProps, isEnglish: true)
        #expect(enSummary.contains("3 data points"))
        #expect(enSummary.contains("safe band 20 to 60"))
        #expect(enSummary.contains("Target 45"))

        let zhSummary = HolmVisualPlotView.accessibilitySummary(props: richProps, isEnglish: false)
        #expect(zhSummary.contains("共 3 个数据点"))
        #expect(zhSummary.contains("警戒带范围 20 至 60"))
        #expect(zhSummary.contains("参考线 Target 45"))

        let ptLabelEn = HolmVisualPlotView.accessibilityPointLabel(
            point: ChartPoint(x: "Day 2", y: 45, label: "D2"),
            isEnglish: true
        )
        #expect(ptLabelEn == "D2, value 45")
    }

    @Test("PebbleJar accessibility summary reports count, overflow, and static reduced-motion state")
    func testPebbleJarAccessibilitySummary() {
        #expect(
            PebbleJarView.accessibilitySummary(count: 1, overflowCount: 0, isStatic: false, isEnglish: true)
                == "1 pebble"
        )
        #expect(
            PebbleJarView.accessibilitySummary(count: 60, overflowCount: 12, isStatic: true, isEnglish: true)
                == "60 pebbles shown, plus 12 more, settled static layout"
        )
        #expect(
            PebbleJarView.accessibilitySummary(count: 60, overflowCount: 8, isStatic: true, isEnglish: false)
                == "显示 60 颗彩珠，另有 8 条，静止排布"
        )
    }

    @Test("LiveVector and LivingDiorama expose clear bilingual semantic hints and values")
    func testLivingScenesAccessibilityCopy() {
        for preset in LiveVectorPreset.allCases {
            let enLive = LiveVectorView.accessibilityHint(for: preset, reduceMotion: false, isEnglish: true)
            let enStill = LiveVectorView.accessibilityHint(for: preset, reduceMotion: true, isEnglish: true)
            let zhStill = LiveVectorView.accessibilityHint(for: preset, reduceMotion: true, isEnglish: false)
            #expect(!enLive.isEmpty)
            #expect(enStill.contains("still display"))
            #expect(zhStill.contains("静止展示"))
        }

        let duskState = LivingDioramaState(dayPhase: .dusk, weather: .breezy, flourishLevel: 3, beaconLit: true)
        let enVal = LivingDioramaView.accessibilityValue(state: duskState, isEnglish: true)
        let zhVal = LivingDioramaView.accessibilityValue(state: duskState, isEnglish: false)
        #expect(enVal.contains("Dusk"))
        #expect(enVal.contains("Breezy"))
        #expect(enVal.contains("3 of 4"))
        #expect(enVal.contains("lighthouse lit"))
        #expect(zhVal.contains("暮色"))
        #expect(zhVal.contains("微风"))
        #expect(zhVal.contains("3/4"))
        #expect(zhVal.contains("灯塔已点亮"))
    }

    @Test("Moodboard accessibility nudging clamps strictly to [0, 1]")
    func testMoodboardNudgeClamping() {
        let mid = MoodboardMath.nudgedCoordinate(xNorm: 0.5, yNorm: 0.5, dx: -0.1, dy: 0.1)
        #expect(abs(mid.x - 0.4) < 1e-9)
        #expect(abs(mid.y - 0.6) < 1e-9)

        let low = MoodboardMath.nudgedCoordinate(xNorm: 0.05, yNorm: 0.02, dx: -0.2, dy: -0.2)
        #expect(low.x == 0.0)
        #expect(low.y == 0.0)

        let high = MoodboardMath.nudgedCoordinate(xNorm: 0.95, yNorm: 0.98, dx: 0.2, dy: 0.2)
        #expect(high.x == 1.0)
        #expect(high.y == 1.0)
    }

    @Test("SeedLocalizationOverlay.localizedArena preserves theme, nodeStyle, crossFilter, pebbles, and vectorFrame")
    func testLocalizedArenaPreservesVisualMetadata() {
        let theme = HolmThemeSpec(style: .editorialPaper, typography: .serif, dividerStyle: .doubleRule)
        let style = NodeStyle(surface: .tinted, emphasis: .elevated, shape: .sharp, pattern: .paperGrain)
        let cf = CrossFilterSpec.source(channel: "decision_pick", valueField: "_id")
        let vf = ResolvedLiveVectorFrameModel(
            preset: "liquid_cup",
            value: 209.0,
            maxValue: 400.0,
            ratio: 0.5225,
            stage: 3,
            tone: .accent
        )
        let pebble = SettledPebbleModel(
            recordId: "r1",
            label: "力量训练",
            x: 0.4,
            y: 0.8,
            radius: 0.06,
            rotation: 0.1,
            tone: .positive
        )
        let arena = ResolvedArena(
            snapshotSeq: 42,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "scene_1",
                    renderId: "scene_1",
                    kind: .livingScene(LivingSceneProps(
                        sceneKind: "live_vector",
                        title: "当前体内代谢液面",
                        caption: "低于 50mg 更容易安心入睡",
                        tone: .accent,
                        vectorFrame: vf
                    )),
                    childrenIndices: [],
                    nodeStyle: style,
                    toneExpr: "active_mg > 200 ? 'warning' : 'accent'",
                    crossFilter: cf
                ),
                FlatResolvedNode(
                    irNodeId: "jar_1",
                    renderId: "jar_1",
                    kind: .pebbleJar(
                        PebbleJarProps(
                            title: "习惯弹珠罐",
                            jarShape: "mason",
                            shakeEnabled: true,
                            overflowCount: 2,
                            pebbles: [pebble]
                        ),
                        onPebbleTap: nil
                    ),
                    childrenIndices: []
                ),
            ],
            theme: theme
        )

        let localized = SeedLocalizationOverlay.localizedArena(arena, islandId: "caffeine_tracker", language: .en)
        #expect(localized.theme == theme)
        #expect(localized.nodes[0].nodeStyle == style)
        #expect(localized.nodes[0].toneExpr == "active_mg > 200 ? 'warning' : 'accent'")
        #expect(localized.nodes[0].crossFilter == cf)
        if case let .livingScene(props) = localized.nodes[0].kind {
            #expect(props.vectorFrame == vf)
        } else {
            Issue.record("Expected .livingScene")
        }
        if case let .pebbleJar(props, _) = localized.nodes[1].kind {
            #expect(props.pebbles.count == 1)
            #expect(props.overflowCount == 2)
        } else {
            Issue.record("Expected .pebbleJar")
        }
    }

    @Test("AgentWebSearchSanitizer drops subsequent lines and strips intl phones without leaving +")
    func testWebSearchSanitizerFirstLineAndIntlPhone() {
        let multi = "starbucks iced latte caffeine\nprivate diary secret 99999"
        #expect(AgentWebSearchSanitizer.sanitize(multi) == "starbucks iced latte caffeine")

        let intl = "call +86 138 0013 8000 latte"
        let cleaned = AgentWebSearchSanitizer.sanitize(intl)
        #expect(!cleaned.contains("+"))
        #expect(!cleaned.contains("138"))
        #expect(cleaned.contains("latte"))

        // Non-beverage private note inside caffeine_tracker must not trigger web search.
        #expect(AgentWebSearchClient.smartFormSearchQuery(islandId: "caffeine_tracker", entity: "intake", prompt: "今天心情不好想早点睡") == nil)
    }

    @Test("NativeSketch palette and ArchetypeLayout expose bilingual labels for all options")
    func testSketchAndArchetypeAccessibilityLabels() {
        for swatch in SketchPalette.inks {
            let en = SketchPalette.inkDisplayName(id: swatch.id, isEnglish: true)
            let zh = SketchPalette.inkDisplayName(id: swatch.id, isEnglish: false)
            #expect(!en.isEmpty)
            #expect(!zh.isEmpty)
        }
        for width in SketchPalette.brushWidths {
            #expect(!SketchPalette.brushWidthDisplayName(width: width, isEnglish: true).isEmpty)
            #expect(!SketchPalette.brushWidthDisplayName(width: width, isEnglish: false).isEmpty)
        }
        for archetype in PageArchetype.allCases {
            #expect(!HolmArchetypeLayoutView.accessibilityRoleLabel(for: archetype, isEnglish: true).isEmpty)
            #expect(!HolmArchetypeLayoutView.accessibilityRoleLabel(for: archetype, isEnglish: false).isEmpty)
            #expect(!HolmArchetypeLayoutView.accessibilityValueText(for: archetype, isEnglish: true).isEmpty)
            #expect(!HolmArchetypeLayoutView.accessibilityValueText(for: archetype, isEnglish: false).isEmpty)
            #expect(HolmArchetypeLayoutView.accessibilityValueText(for: archetype, isEnglish: false).contains("当前布局模式"))
            #expect(HolmArchetypeLayoutView.accessibilityHintText(isEnglish: true).contains("switcher"))
            #expect(HolmArchetypeLayoutView.accessibilityHintText(isEnglish: false).contains("视图切换器"))
        }
    }

    @Test("TodaySpace tile accessibility value summarizes latest excerpt, records, due tasks, and metrics without auto-suggested noise")
    func testTodaySpaceTileAccessibilityValue() {
        let island = IslandSummary(
            islandId: "life_lab",
            name: "生活试验台",
            icon: "waveform.path.ecg",
            accent: "blue",
            headRevId: "rev_1",
            schemaRev: 1,
            recordCount: 12,
            updatedAtMs: 1_700_000_000_000
        )
        let tile = TodaySpaceTile(
            island: island,
            isAutoSuggested: true,
            metrics: [TodaySpaceMetricSnippet(label: "Streak", value: "12d")],
            openTodoCount: 2,
            latestExcerptTitle: "23:00 前放下手机",
            lastUpdatedShortDate: "12-22"
        )
        let en = TodaySpaceView.tileAccessibilityValue(tile: tile, isEnglish: true)
        #expect(en.contains("23:00 前放下手机"))
        #expect(en.contains("12 records"))
        #expect(en.contains("2 due"))
        #expect(en.contains("Streak 12d"))
        #expect(en.contains("12-22"))
        #expect(!en.contains("suggested"))

        let zh = TodaySpaceView.tileAccessibilityValue(tile: tile, isEnglish: false)
        #expect(zh.contains("23:00 前放下手机"))
        #expect(zh.contains("12 条记录"))
        #expect(zh.contains("2 条待办"))
        #expect(zh.contains("12-22"))
        #expect(!zh.contains("自动推荐"))
    }

    @Test("All 9 light-mode editorial paper themes keep surface and card relative luminance > 0.78")
    func testNineStarterThemesAreLightFirstPaper() {
        let starterStyles: [HolmThemeStyle] = [
            .washiJournal,
            .blueprintArch,
            .bentoGlass,
            .editorialPaper,
            .filmStudio,
            .swissBrutal,
            .warmClay,
            .native,
            .botanicalZen,
        ]
        for style in starterStyles {
            let resolved = DesignTokens.resolveTheme(HolmThemeSpec(style: style), isDark: false)
            #expect(resolved.surfaceRGB.relativeLuminance > 0.78, "\(style.rawValue) surface luminance too dark")
            #expect(resolved.effectiveCardRGB.relativeLuminance > 0.78, "\(style.rawValue) card luminance too dark")
        }
        #expect(HolmVisualPlotView.minimumAxisTouchTargetSize >= 44.0)
    }

    @Test("PebblePhysicsEngine supports direct drag and fling then settles cleanly to sleep")
    func testPebblePhysicsDragAndFlingSettles() {
        let items = [
            PebbleItemModel(recordId: "p1", label: "力量训练", value: 45, tone: .positive, dateLabel: "12-20"),
            PebbleItemModel(recordId: "p2", label: "晨跑 5km", value: 30, tone: .accent, dateLabel: "12-21"),
            PebbleItemModel(recordId: "p3", label: "力量训练", value: 40, tone: .positive, dateLabel: "12-22"),
        ]
        var engine = PebblePhysicsEngine(items: items, width: 280, height: 320, jarShape: .mason, preSettle: true)
        #expect(engine.isSleeping)
        let target = engine.bodies[0]
        let grabbed = engine.beginDrag(at: CGPoint(x: target.x, y: target.y))
        #expect(grabbed?.recordId == target.recordId)
        #expect(engine.grabbedRecordId == target.recordId)
        #expect(!engine.isSleeping)

        engine.updateDrag(to: CGPoint(x: 140, y: 120), velocity: CGSize(width: 240, height: -320))
        engine.endDrag(velocity: CGSize(width: 260, height: -350))
        #expect(engine.grabbedRecordId == nil)

        var steps = 0
        while !engine.isSleeping && steps < 1_800 {
            engine.step(deltaTime: 1.0 / 60.0)
            steps += 1
        }
        #expect(engine.isSleeping)
        for body in engine.bodies {
            #expect(body.x.isFinite && body.y.isFinite)
            #expect(body.resting)
        }
    }

    @Test("ComparePairItemModel text curtain fields default to nil and round-trip Codable")
    func testComparePairTextCurtainCodable() throws {
        let legacy = ComparePairItemModel(recordId: "r1", title: "旧决定")
        #expect(legacy.beforeText == nil)
        #expect(legacy.afterText == nil)

        let textPair = ComparePairItemModel(
            recordId: "r2",
            dateLabel: "2026-12-08",
            title: "跨团队重构",
            beforeText: "预计两周理顺核心链路",
            afterText: "实际三周完成，稳定性显著提升"
        )
        let data = try JSONEncoder().encode(textPair)
        let decoded = try JSONDecoder().decode(ComparePairItemModel.self, from: data)
        #expect(decoded == textPair)
    }

    // MARK: - 2. PebblePhysicsEngine Sleep Determinism (TC-V100-28)

    @Test("60-pebble physics engine sleeps cleanly and stays bit-identical across 120 idle steps")
    func testPebblePhysicsEngineSleepDeterminism() {
        let items = (0..<PebblePhysicsEngine.maxPebbles).map { idx in
            PebbleItemModel(
                recordId: "pebble_\(idx)",
                label: "P\(idx)",
                value: Double((idx % 5) + 1),
                tone: idx.isMultiple(of: 3) ? .positive : (idx.isMultiple(of: 2) ? .accent : .neutral)
            )
        }
        var engine = PebblePhysicsEngine(
            items: items,
            capacity: PebblePhysicsEngine.maxPebbles,
            width: 300,
            height: 360,
            jarShape: .mason,
            preSettle: false
        )
        #expect(engine.bodies.count == 60)
        #expect(engine.overflowCount == 0)

        engine.applyShakeImpulse(ax: 0.45, ay: -1.1, strength: 1.0)
        #expect(!engine.isSleeping)

        let dt = 1.0 / 60.0
        var stepsTaken = 0
        while !engine.isSleeping && stepsTaken < 2_400 {
            engine.step(deltaTime: dt)
            stepsTaken += 1
        }
        #expect(engine.isSleeping)

        for body in engine.bodies {
            #expect(body.resting)
            #expect(body.x.isFinite && body.y.isFinite)
            #expect(body.vx == 0.0 && body.vy == 0.0)
        }

        // Snapshot exact IEEE-754 bit patterns for (x, y, vx, vy) across all 60 bodies.
        let snapshot: [(UInt64, UInt64, UInt64, UInt64)] = engine.bodies.map {
            ($0.x.bitPattern, $0.y.bitPattern, $0.vx.bitPattern, $0.vy.bitPattern)
        }

        // Step 120 consecutive frames while sleeping -> zero bitwise drift.
        for _ in 0..<120 {
            engine.step(deltaTime: dt)
        }
        #expect(engine.isSleeping)
        #expect(engine.bodies.count == snapshot.count)

        for (body, expected) in zip(engine.bodies, snapshot) {
            #expect(body.x.bitPattern == expected.0)
            #expect(body.y.bitPattern == expected.1)
            #expect(body.vx.bitPattern == expected.2)
            #expect(body.vy.bitPattern == expected.3)
        }
    }

    // MARK: - 3. HolmReducedMotion & Static Source Audit (TC-V100-29)

    @Test("HolmReducedMotion degrades animations deterministically when Reduce Motion is enabled")
    @MainActor
    func testHolmReducedMotionContract() {
        #expect(HolmReducedMotion.animation(.spring(), reduceMotion: true) == nil)
        #expect(HolmReducedMotion.animation(.spring(), reduceMotion: false) != nil)

        var value = 0
        let returned = HolmReducedMotion.perform(.easeOut(duration: 0.25), reduceMotion: true) {
            value = 42
            return "ok"
        }
        #expect(value == 42)
        #expect(returned == "ok")

        let gentle = HolmReducedMotion.gentleAnimation(.bouncy, reduceMotion: true, fallbackDuration: 0.1)
        #expect(gentle == .easeOut(duration: 0.1))
        let full = HolmReducedMotion.gentleAnimation(.bouncy, reduceMotion: false, fallbackDuration: 0.1)
        #expect(full == .bouncy)
    }

    @Test("WS-3 primitive views contain zero unguarded withAnimation calls")
    func testWs3PrimitivesRespectReducedMotion() throws {
        let primitivesDir = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // HolmKitTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // HolmKit
            .appendingPathComponent("Sources/HolmKit/Primitives")

        let ws3Files = [
            "VisualPlotView.swift",
            "PebbleJarView.swift",
            "LiveVectorView.swift",
            "LivingDioramaView.swift",
            "MoodboardView.swift",
            "NativeSketchView.swift",
            "ViewLensView.swift",
            "ArchetypeLayoutView.swift",
        ]

        for filename in ws3Files {
            let content = try String(contentsOf: primitivesDir.appendingPathComponent(filename), encoding: .utf8)
            let codeLines = content
                .components(separatedBy: .newlines)
                .map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.hasPrefix("//") && !$0.hasPrefix("/*") && !$0.hasPrefix("*") }
            for line in codeLines {
                #expect(!line.contains("withAnimation("), "Unexpected raw withAnimation in \(filename): \(line)")
            }
        }
    }

    // MARK: - 4. Bilingual 9 Starter Islands Overlay Coverage

    @Test("SeedLocalizationOverlay covers all v1.0 starter islands bidirectionally without mutating canonical keys")
    func testFlagshipSixBilingualOverlay() {
        #expect(SeedLocalizationOverlay.starterV10IslandIds.count == 6)
        #expect(SeedLocalizationOverlay.classicSeedIslandIds.count == 3)
        #expect(SeedLocalizationOverlay.agentStarterIslandIds.count == 4)
        #expect(SeedLocalizationOverlay.builtInSeedIslandIds.count == 13)
        #expect(SeedLocalizationOverlay.starterSeedOrder.count == 4)

        let samples: [(id: String, zhName: String, enName: String, enumKey: String, enEnum: String, zhEnum: String)] = [
            ("life_lab", "生活试验台", "Life Lab · 14-Day Experiment", "energized", "Energized", "精力充沛"),
            ("weekend_handoff", "交接岛", "Weekend Handoff", "done", "Handed Off", "已交接"),
            ("decision_journal", "选择日志", "Decision Journal", "pending", "Pending Review", "待回看"),
            ("object_afterlife", "物品余生", "Object Afterlife", "patina", "Patina", "岁月痕迹"),
            ("temp_rule_lab", "小型规则试行", "Temporary Rule Lab", "tweak", "Adjust", "调整"),
            ("user_manual", "个人说明书", "User Manual of Me", "inbox", "Pending Review", "待确认"),
        ]

        for sample in samples {
            #expect(SeedLocalizationOverlay.isStarterV10Seed(sample.id))
            #expect(SeedLocalizationOverlay.isBuiltInSeed(sample.id))

            let summary = IslandSummary(
                islandId: sample.id,
                name: sample.zhName,
                icon: "sparkles",
                accent: "blue",
                headRevId: "rev_1",
                schemaRev: 1,
                recordCount: 5,
                updatedAtMs: 1_700_000_000_000
            )
            let enSummary = SeedLocalizationOverlay.localizedSummary(summary, language: .en)
            #expect(enSummary.islandId == sample.id)
            #expect(enSummary.name == sample.enName)

            let zhRoundTrip = SeedLocalizationOverlay.localizedSummary(enSummary, language: .zhHans)
            #expect(zhRoundTrip.name == sample.zhName)

            // Enum display mapping in both EN & ZH.
            #expect(
                SeedLocalizationOverlay.localizedEnumDisplayValue(sample.enumKey, islandId: sample.id, language: .en)
                    == sample.enEnum
            )
            #expect(
                SeedLocalizationOverlay.localizedEnumDisplayValue(sample.enumKey, islandId: sample.id, language: .zhHans)
                    == sample.zhEnum
            )

            // Reverse search from both localized EN and ZH back to canonical storage token.
            #expect(
                SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: sample.id, rawQuery: sample.enEnum, language: .en)
                    == sample.enumKey
            )
            #expect(
                SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: sample.id, rawQuery: sample.zhEnum, language: .zhHans)
                    == sample.enumKey
            )
        }

        // Custom renamed flagship title passes through verbatim.
        let renamed = IslandSummary(
            islandId: "life_lab",
            name: "我的睡眠实验",
            icon: "sparkles",
            accent: "blue",
            headRevId: "rev_2",
            schemaRev: 2,
            recordCount: 10,
            updatedAtMs: 1_700_000_000_000
        )
        #expect(SeedLocalizationOverlay.localizedSummary(renamed, language: .en).name == "我的睡眠实验")

        // Classic seed behavior remains untouched.
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("餐饮", islandId: "daily_ledger", language: .en) == "Dining")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("餐饮", islandId: "daily_ledger", language: .zhHans) == "餐饮")

        // Non-destructive arena localization preserves irNodeId and SegmentedOption.value.
        let arena = ResolvedArena(
            snapshotSeq: 1,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "bucket_seg",
                    renderId: "bucket_seg",
                    kind: .segmentedControl(SegmentedControlProps(
                        stateKey: "bucket",
                        label: "状态",
                        currentValue: "done",
                        options: [
                            SegmentedOption(value: "today", label: "today"),
                            SegmentedOption(value: "done", label: "done"),
                        ]
                    )),
                    childrenIndices: [],
                    diffStatus: nil
                ),
            ]
        )
        let localizedEn = SeedLocalizationOverlay.localizedArena(arena, islandId: "weekend_handoff", language: .en)
        if case let .segmentedControl(seg) = localizedEn.nodes[0].kind {
            #expect(localizedEn.nodes[0].irNodeId == "bucket_seg")
            #expect(seg.currentValue == "done")
            #expect(seg.options[0].value == "today")
            #expect(seg.options[0].label == "Do Today")
            #expect(seg.options[1].value == "done")
            #expect(seg.options[1].label == "Handed Off")
        } else {
            Issue.record("Expected segmentedControl node")
        }

        // Verify KanbanBoard columns/trailing, CoverShelf badge, and Timeline composite titles localize cleanly in ZH.
        let kanbanArena = ResolvedArena(
            snapshotSeq: 1,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "wh_kanban",
                    renderId: "wh_kanban",
                    kind: .kanbanBoard(KanbanBoardProps(
                        groupField: "bucket",
                        tone: .accent,
                        columns: [
                            KanbanColumnModel(key: "today", label: "today", count: 1),
                            KanbanColumnModel(key: "tomorrow", label: "tomorrow", count: 0),
                            KanbanColumnModel(key: "done", label: "done", count: 0),
                        ],
                        items: [
                            KanbanItemModel(columnKey: "today", recordId: "r1", title: "喂猫", trailing: "must"),
                        ],
                        onMove: ActionInvocation(actionId: "move_task")
                    )),
                    childrenIndices: [],
                    diffStatus: nil
                ),
            ]
        )
        let localizedKanbanZh = SeedLocalizationOverlay.localizedArena(kanbanArena, islandId: "weekend_handoff", language: .zhHans)
        if case let .kanbanBoard(kb) = localizedKanbanZh.nodes[0].kind {
            #expect(kb.columns.map(\.label) == ["今日必处理", "可等明天", "已交接"])
            #expect(kb.columns.map(\.key) == ["today", "tomorrow", "done"])
            #expect(kb.items[0].trailing == "务必完成")
        } else {
            Issue.record("Expected kanbanBoard node")
        }

        let coverArena = ResolvedArena(
            snapshotSeq: 1,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "oa_shelf",
                    renderId: "oa_shelf",
                    kind: .coverShelf(CoverShelfProps(
                        columns: 2,
                        items: [CoverItemModel(recordId: "o1", title: "铸铁锅", badge: "patina")]
                    )),
                    childrenIndices: [],
                    diffStatus: nil
                ),
            ]
        )
        let localizedCoverZh = SeedLocalizationOverlay.localizedArena(coverArena, islandId: "object_afterlife", language: .zhHans)
        if case let .coverShelf(cs) = localizedCoverZh.nodes[0].kind {
            #expect(cs.items[0].badge == "岁月痕迹")
        } else {
            Issue.record("Expected coverShelf node")
        }

        let timelineArena = ResolvedArena(
            snapshotSeq: 1,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "trl_timeline",
                    renderId: "trl_timeline",
                    kind: .timeline(TimelineProps(
                        dateField: "checked_at",
                        entries: [TimelineEntryModel(recordId: "t1", dateLabel: "2026-01-01", title: "第 1 天 · keep", badge: "keep")]
                    )),
                    childrenIndices: [],
                    diffStatus: nil
                ),
            ]
        )
        let localizedTimelineZh = SeedLocalizationOverlay.localizedArena(timelineArena, islandId: "temp_rule_lab", language: .zhHans)
        if case let .timeline(tl) = localizedTimelineZh.nodes[0].kind {
            #expect(tl.entries[0].title == "第 1 天 · 保留")
            #expect(tl.entries[0].badge == "保留")
        } else {
            Issue.record("Expected timeline node")
        }

        // Prefix compound (`pending · 把握 56%`) and dual compound (`today · must`) localization.
        #expect(SeedLocalizationOverlay.mapText("pending · 把握 56%", islandId: "decision_journal", language: .zhHans) == "待回看 · 把握 56%")
        #expect(SeedLocalizationOverlay.mapText("reviewed · 把握 74%", islandId: "decision_journal", language: .zhHans) == "已复盘 · 把握 74%")
        #expect(SeedLocalizationOverlay.mapText("pending · 把握 56%", islandId: "decision_journal", language: .en) == "Pending Review · 把握 56%")
        #expect(SeedLocalizationOverlay.mapText("today · must", islandId: "weekend_handoff", language: .zhHans) == "今日必处理 · 务必完成")

        // Verify decision_journal Timeline badge translates prefix compound inside localizedArena.
        let djTimelineArena = ResolvedArena(
            snapshotSeq: 1,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "dj_timeline",
                    renderId: "dj_timeline",
                    kind: .timeline(TimelineProps(
                        dateField: "decided_at",
                        entries: [
                            TimelineEntryModel(recordId: "d1", dateLabel: "2026-01-01", title: "选择", badge: "pending · 把握 56%"),
                            TimelineEntryModel(recordId: "d2", dateLabel: "2026-01-02", title: "复盘", badge: "reviewed · 把握 74%"),
                        ]
                    )),
                    childrenIndices: [],
                    diffStatus: nil
                ),
            ]
        )
        let localizedDjZh = SeedLocalizationOverlay.localizedArena(djTimelineArena, islandId: "decision_journal", language: .zhHans)
        if case let .timeline(tl) = localizedDjZh.nodes[0].kind {
            #expect(tl.entries[0].badge == "待回看 · 把握 56%")
            #expect(tl.entries[1].badge == "已复盘 · 把握 74%")
        } else {
            Issue.record("Expected decision_journal timeline node")
        }
    }
}
