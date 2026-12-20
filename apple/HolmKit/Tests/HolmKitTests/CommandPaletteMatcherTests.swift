import Foundation
import Testing
@testable import HolmKit

@Suite("CommandPaletteMatcher Fuzzy Matching & Ranking Tests")
struct CommandPaletteMatcherTests {
    private let sampleIslands: [IslandSummary] = [
        IslandSummary(
            islandId: "caffeine_tracker",
            name: "咖啡因雷达",
            icon: "cup.and.saucer.fill",
            accent: "amber",
            headRevId: "rev_1",
            schemaRev: 2,
            recordCount: 3,
            updatedAtMs: 1_000,
            description: "半衰期估算"
        ),
        IslandSummary(
            islandId: "daily_ledger",
            name: "极简日常记账",
            icon: "yensign.circle.fill",
            accent: "emerald",
            headRevId: "rev_2",
            schemaRev: 2,
            recordCount: 5,
            updatedAtMs: 900,
            description: "收支流水"
        ),
        IslandSummary(
            islandId: "habit_pulse",
            name: "习惯与健身打卡",
            icon: "figure.run",
            accent: "indigo",
            headRevId: "rev_3",
            schemaRev: 1,
            recordCount: 3,
            updatedAtMs: 800,
            description: "连续打卡追踪"
        ),
    ]

    @Test("Builds ordered items with current island first, pin badges, and enabled states")
    func testBuildItemsOrderingAndMetadata() {
        let items = CommandPaletteMatcher.buildItems(
            islands: sampleIslands,
            currentIslandId: "daily_ledger",
            pinnedIslandId: "caffeine_tracker",
            isMenuBarEnabled: true
        )

        let islandItems = items.filter { $0.group == .islands }
        #expect(islandItems.count == 3)
        #expect(islandItems.first?.action == .switchIsland(islandId: "daily_ledger"))
        #expect(islandItems.first?.isCurrentIsland == true)
        #expect(islandItems.first?.isPinnedToMenuBar == false)

        let pinned = islandItems.first { $0.action == .switchIsland(islandId: "caffeine_tracker") }
        #expect(pinned?.isPinnedToMenuBar == true)
        #expect(pinned?.subtitle == "v2 · 3 条记录")

        let noIslandItems = CommandPaletteMatcher.buildItems(
            islands: sampleIslands,
            currentIslandId: nil,
            pinnedIslandId: nil
        )
        let tmItem = noIslandItems.first { $0.action == .openTimeMachine }
        let exportItem = noIslandItems.first { $0.action == .exportCurrentIslandJson }
        #expect(tmItem?.isEnabled == false)
        #expect(exportItem?.isEnabled == false)
    }

    @Test("Filters and ranks Chinese/English substrings and ordered subsequences deterministically")
    func testFuzzyMatchScoringAndRanking() {
        let items = CommandPaletteMatcher.buildItems(
            islands: sampleIslands,
            currentIslandId: "caffeine_tracker",
            pinnedIslandId: "caffeine_tracker"
        )

        // Empty query preserves original order
        #expect(CommandPaletteMatcher.filter(items: items, query: "   ") == items)

        // Subsequence "tm" matches Time Machine cleanly
        let tmResults = CommandPaletteMatcher.filter(items: items, query: "tm")
        #expect(tmResults.first?.action == .openTimeMachine)

        // Pinyin alias "kf" / "caff" matches caffeine_tracker first
        let kfResults = CommandPaletteMatcher.filter(items: items, query: "kf")
        #expect(kfResults.first?.action == .switchIsland(islandId: "caffeine_tracker"))

        let caffResults = CommandPaletteMatcher.filter(items: items, query: "caff")
        #expect(caffResults.first?.action == .switchIsland(islandId: "caffeine_tracker"))

        // Chinese substring matches
        let jsonResults = CommandPaletteMatcher.filter(items: items, query: "导出")
        #expect(jsonResults.first?.action == .exportCurrentIslandJson)

        let demoResults = CommandPaletteMatcher.filter(items: items, query: "演示")
        #expect(demoResults.first?.action == .runShaperDemo)

        // Prefix > substring > subsequence ordering on custom items
        let custom = [
            CommandPaletteItem(id: "subseq", group: .commands, title: "Alpha Beta Gamma", subtitle: "", systemImage: "star", action: .toggleShaper),
            CommandPaletteItem(id: "substr", group: .commands, title: "My Abg Tool", subtitle: "", systemImage: "star", action: .openModelHub),
            CommandPaletteItem(id: "prefix", group: .commands, title: "Abg Runner", subtitle: "", systemImage: "star", action: .createNewIsland),
        ]
        let ranked = CommandPaletteMatcher.filter(items: custom, query: "abg")
        #expect(ranked.map(\.id) == ["prefix", "substr", "subseq"])

        // Unmatched query returns empty
        #expect(CommandPaletteMatcher.filter(items: items, query: "zzzz_no_match").isEmpty)
    }

    @Test("Resolves real create-form view id from island IR package JSON")
    func resolvesRealCreateFormViewId() {
        let pkg = """
        {
          "ir": {
            "views": {
              "home": { "id": "p", "type": "page", "children": [] },
              "add_entry": {
                "id": "add_p",
                "type": "page",
                "children": [
                  { "id": "f", "type": "form", "entity": "entry", "mode": "create", "submit_action": "save" }
                ]
              },
              "edit_entry": {
                "id": "edit_p",
                "type": "page",
                "children": [
                  { "id": "ef", "type": "form", "entity": "entry", "mode": "edit", "submit_action": "update" }
                ]
              }
            }
          }
        }
        """
        let resolved = CommandPaletteMatcher.resolveCreateFormViewId(fromPackageJson: pkg)
        #expect(resolved == "add_entry")

        let routes = CommandPaletteMatcher.matchRouteIntents(
            query: "+ espresso",
            currentIslandId: "caffeine_tracker",
            defaultCreateFormViewId: resolved ?? "create",
            language: .en
        )
        #expect(routes.first?.intent == .quickLogCurrentIsland(suggestedFormViewId: "add_entry"))
    }
}
