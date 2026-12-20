import Foundation
import Testing
@testable import HolmKit

@Suite("WS-B PromptSuggestionEngine, MemoryStatusCapsule & CommandPalette Route Tests")
struct WsBRecommendationMemoryRoutingTests {
    @Test("L1 dimension chips append without overwriting user text and toggle off cleanly")
    func testL1DimensionChipToggle() {
        let chips = PromptSuggestionEngine.dimensionChips(language: .zhHans)
        #expect(chips.count >= 5)

        let daily = chips.first { $0.id == "freq_daily" }!
        let chart = chips.first { $0.id == "viz_trend_bar" }!

        // Starting from user's own text must preserve it verbatim.
        let base = "记录每日睡眠质量"
        let withDaily = PromptSuggestionEngine.toggleDimensionChip(daily, in: base, language: .zhHans)
        #expect(withDaily.hasPrefix(base))
        #expect(withDaily.contains(daily.fragment))
        #expect(PromptSuggestionEngine.isChipSelected(daily, in: withDaily))

        // Appending a second chip preserves both.
        let withBoth = PromptSuggestionEngine.toggleDimensionChip(chart, in: withDaily, language: .zhHans)
        #expect(withBoth.contains(base))
        #expect(withBoth.contains(daily.fragment))
        #expect(withBoth.contains(chart.fragment))

        // Toggling daily again removes only daily's fragment.
        let removedDaily = PromptSuggestionEngine.toggleDimensionChip(daily, in: withBoth, language: .zhHans)
        #expect(removedDaily.contains(base))
        #expect(!removedDaily.contains(daily.fragment))
        #expect(removedDaily.contains(chart.fragment))

        // English separator formatting.
        let enChips = PromptSuggestionEngine.dimensionChips(language: .en)
        let enDaily = enChips.first { $0.id == "freq_daily" }!
        let enPrompt = PromptSuggestionEngine.toggleDimensionChip(enDaily, in: "Track coffee", language: .en)
        #expect(enPrompt == "Track coffee, \(enDaily.fragment)")
        let enRemoved = PromptSuggestionEngine.toggleDimensionChip(enDaily, in: enPrompt, language: .en)
        #expect(enRemoved == "Track coffee")
    }

    @Test("L2 context suggestions adapt to redacted features and selected node type (3-5 items)")
    func testL2ContextSuggestions() {
        let emptyNumericIsland = IslandSuggestionContext(
            islandId: "water",
            entityCount: 1,
            recordBucket: .empty,
            hasTimestampField: true,
            hasNumberField: true,
            hasEnumField: true,
            hasChart: false,
            hasSearchBar: false,
            hasSegmentedControl: false,
            hasProgressBar: false
        )

        let islandSuggestions = PromptSuggestionEngine.contextSuggestions(
            context: emptyNumericIsland,
            selectedNodeType: nil,
            language: .zhHans
        )
        #expect((3...5).contains(islandSuggestions.count))
        #expect(islandSuggestions.contains { $0.id == "ctx_empty_quick_chips" })
        #expect(islandSuggestions.contains { $0.id == "ctx_add_7d_chart" })
        #expect(islandSuggestions.contains { $0.id == "ctx_add_segmented" })

        let metricSuggestions = PromptSuggestionEngine.contextSuggestions(
            context: emptyNumericIsland,
            selectedNodeType: "metric_card",
            language: .en
        )
        #expect((3...5).contains(metricSuggestions.count))
        #expect(metricSuggestions.first?.id == "node_metric_progress")

        let chartSuggestions = PromptSuggestionEngine.contextSuggestions(
            context: emptyNumericIsland,
            selectedNodeType: "chart",
            language: .zhHans
        )
        #expect(chartSuggestions.first?.id == "node_chart_threshold")
        #expect(chartSuggestions.contains { $0.id == "node_chart_line" })
    }

    @Test("L3 local refinement detects vague prompts and composes structured text")
    func testL3LocalRefinement() {
        #expect(PromptSuggestionEngine.isPromptVague(""))
        #expect(PromptSuggestionEngine.isPromptVague("记喝水"))
        #expect(!PromptSuggestionEngine.isPromptVague("新增一个近 7 日趋势柱状图并显示今日汇总指标卡"))

        let directions = PromptSuggestionEngine.localRefineDirections(for: "阅读记录", language: .zhHans)
        #expect(directions.count == 3)
        let questions = PromptSuggestionEngine.localRefineQuestions(for: "阅读记录", language: .zhHans)
        #expect(questions.count == 2)

        let composed = PromptSuggestionEngine.composeRefinedPrompt(
            basePrompt: "阅读记录",
            direction: directions[1],
            answers: ["q_frequency": "每日一次"],
            language: .zhHans
        )
        #expect(composed.contains("阅读记录"))
        #expect(composed.contains("每日一次"))
        #expect(composed.contains("趋势柱状图"))
    }

    @Test("MemoryStatusCapsule summary accurately reflects active, injected, and per-run pause states")
    func testMemoryStatusCapsuleSummary() {
        #expect(
            MemoryStatusCapsule.formatSummary(
                activeCount: 3,
                injectedCount: 0,
                injectEnabled: true,
                language: .zhHans
            ) == "记忆 · 3 条生效"
        )
        #expect(
            MemoryStatusCapsule.formatSummary(
                activeCount: 3,
                injectedCount: 2,
                injectEnabled: true,
                language: .zhHans
            ) == "记忆 · 3 条生效 · 已引用 2 条偏好"
        )
        #expect(
            MemoryStatusCapsule.formatSummary(
                activeCount: 3,
                injectedCount: 2,
                injectEnabled: false,
                language: .zhHans
            ) == "记忆 · 本次已关闭"
        )
        #expect(
            MemoryStatusCapsule.formatSummary(
                activeCount: 2,
                injectedCount: 1,
                injectEnabled: true,
                language: .en
            ) == "Memory · 2 active · 1 used"
        )
        #expect(
            MemoryStatusCapsule.formatSummary(
                activeCount: 2,
                injectedCount: 1,
                injectEnabled: false,
                language: .en
            ) == "Memory · Off for this run"
        )
    }

    @Test("CommandPaletteMatcher.matchRouteIntents routes quick log and Shaper fallbacks without touching DB")
    func testCommandPaletteRouteIntents() {
        // Quick-log prefixes prioritize native form sheet when an island is active.
        for query in ["记", "记一杯水", "+", "add", "log 200ml", "喝水", "打卡", "记账"] {
            let routes = CommandPaletteMatcher.matchRouteIntents(
                query: query,
                currentIslandId: "caffeine_tracker",
                defaultCreateFormViewId: "create_entry",
                hasHighScoreCommandHit: true
            )
            #expect(
                routes.first?.intent == .quickLogCurrentIsland(suggestedFormViewId: "create_entry"),
                "Expected quick log route for query '\(query)'"
            )
        }

        // No current island -> no quick log or patch-current-island route.
        let noIslandRoutes = CommandPaletteMatcher.matchRouteIntents(
            query: "追踪每周跑步里程",
            currentIslandId: nil,
            hasHighScoreCommandHit: false
        )
        #expect(noIslandRoutes.map(\.intent) == [.createIslandWithPrompt(instruction: "追踪每周跑步里程")])

        // Long unmatched query with active island offers both shape-current and create-new routes.
        let fallbackRoutes = CommandPaletteMatcher.matchRouteIntents(
            query: "增加近七日趋势图",
            currentIslandId: "daily_ledger",
            hasHighScoreCommandHit: false
        )
        #expect(
            fallbackRoutes.map(\.intent) == [
                .shapeWithPrompt(instruction: "增加近七日趋势图"),
                .createIslandWithPrompt(instruction: "增加近七日趋势图"),
            ]
        )

        // Short query or high-score command hit suppresses fallback Shaper routes.
        #expect(
            CommandPaletteMatcher.matchRouteIntents(
                query: "abc",
                currentIslandId: "daily_ledger",
                hasHighScoreCommandHit: false
            ).isEmpty
        )
        #expect(
            CommandPaletteMatcher.matchRouteIntents(
                query: "导出当前岛屿",
                currentIslandId: "daily_ledger",
                hasHighScoreCommandHit: true
            ).isEmpty
        )
    }
}
