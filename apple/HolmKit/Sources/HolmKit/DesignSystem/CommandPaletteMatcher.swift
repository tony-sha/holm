import Foundation

/// Executable actions surfaced by the `⌘K` Command Palette.
public enum CommandPaletteAction: Sendable, Equatable {
    case switchIsland(islandId: String)
    case createNewIsland
    case toggleShaper
    case openModelHub
    case exportCurrentIslandJson
    case openTimeMachine
    case togglePinCurrentIslandToMenuBar
    case runShaperDemo
}

/// Single entry inside `CommandPaletteView`.
public struct CommandPaletteItem: Identifiable, Sendable, Equatable {
    public enum Group: Sendable, Equatable {
        case islands
        case commands
    }

    public let id: String
    public let group: Group
    public let title: String
    public let subtitle: String
    public let systemImage: String
    public let shortcutHint: String?
    public let keywords: [String]
    public let isEnabled: Bool
    public let isCurrentIsland: Bool
    public let isPinnedToMenuBar: Bool
    public let action: CommandPaletteAction

    public init(
        id: String,
        group: Group,
        title: String,
        subtitle: String,
        systemImage: String,
        shortcutHint: String? = nil,
        keywords: [String] = [],
        isEnabled: Bool = true,
        isCurrentIsland: Bool = false,
        isPinnedToMenuBar: Bool = false,
        action: CommandPaletteAction
    ) {
        self.id = id
        self.group = group
        self.title = title
        self.subtitle = subtitle
        self.systemImage = systemImage
        self.shortcutHint = shortcutHint
        self.keywords = keywords
        self.isEnabled = isEnabled
        self.isCurrentIsland = isCurrentIsland
        self.isPinnedToMenuBar = isPinnedToMenuBar
        self.action = action
    }
}

/// Additive lightweight "quick log + shape" route intents for `⌘K` (Design v2 §3.3).
/// Kept separate from `CommandPaletteAction` so host apps can wire it cleanly without breaking
/// existing exhaustive switches. Never performs direct natural-language database writes.
public enum CommandPaletteRouteIntent: Sendable, Equatable {
    case quickLogCurrentIsland(suggestedFormViewId: String)
    case shapeWithPrompt(instruction: String)
    case createIslandWithPrompt(instruction: String)
}

/// Displayable dynamic route suggestion surfaced by `CommandPaletteMatcher.matchRouteIntents`.
public struct CommandPaletteRouteSuggestion: Identifiable, Sendable, Equatable {
    public let id: String
    public let title: String
    public let subtitle: String
    public let systemImage: String
    public let intent: CommandPaletteRouteIntent

    public init(
        id: String,
        title: String,
        subtitle: String,
        systemImage: String,
        intent: CommandPaletteRouteIntent
    ) {
        self.id = id
        self.title = title
        self.subtitle = subtitle
        self.systemImage = systemImage
        self.intent = intent
    }
}

/// Pure fuzzy matching and dynamic item builder for the `⌘K` Command Palette.
public enum CommandPaletteMatcher: Sendable {
    /// Builds the ordered Command Palette item list:
    /// current island -> remaining islands -> global commands.
    public static func buildItems(
        islands: [IslandSummary],
        currentIslandId: String?,
        pinnedIslandId: String?,
        isMenuBarEnabled: Bool = true
    ) -> [CommandPaletteItem] {
        let sortedIslands: [IslandSummary]
        if let currentIslandId, let idx = islands.firstIndex(where: { $0.islandId == currentIslandId }) {
            var reordered = [islands[idx]]
            reordered.append(contentsOf: islands.enumerated().filter { $0.offset != idx }.map(\.element))
            sortedIslands = reordered
        } else {
            sortedIslands = islands
        }

        var items: [CommandPaletteItem] = sortedIslands.map { island in
            let isCurrent = island.islandId == currentIslandId
            let isPinned = isMenuBarEnabled && island.islandId == pinnedIslandId
            var keywords = [island.islandId, island.name]
            if let description = island.description, !description.isEmpty {
                keywords.append(description)
            }
            keywords.append(contentsOf: seedAliases(for: island.islandId))

            return CommandPaletteItem(
                id: "island:\(island.islandId)",
                group: .islands,
                title: island.name,
                subtitle: "v\(island.schemaRev) · \(island.recordCount) 条记录",
                systemImage: IconRegistry.symbolName(for: island.icon),
                shortcutHint: nil,
                keywords: keywords,
                isEnabled: true,
                isCurrentIsland: isCurrent,
                isPinnedToMenuBar: isPinned,
                action: .switchIsland(islandId: island.islandId)
            )
        }

        let hasCurrentIsland = currentIslandId != nil
        let isCurrentPinned = hasCurrentIsland && currentIslandId == pinnedIslandId

        items.append(contentsOf: [
            CommandPaletteItem(
                id: "cmd:create_island",
                group: .commands,
                title: "新建自定义小岛 (L3)",
                subtitle: "使用 AI 从零构建全新的本地小岛",
                systemImage: "plus.app",
                shortcutHint: "⌘⇧N",
                keywords: ["new", "create", "l3", "xj", "xinjian", "新建", "自定义小岛"],
                isEnabled: true,
                action: .createNewIsland
            ),
            CommandPaletteItem(
                id: "cmd:toggle_shaper",
                group: .commands,
                title: "打开 / 收起 Shaper 面板",
                subtitle: "局部修改组件或全岛结构演进",
                systemImage: "sparkles",
                shortcutHint: "⌘J",
                keywords: ["shaper", "ai", "edit", "演进", "面板", "塑形"],
                isEnabled: true,
                action: .toggleShaper
            ),
            CommandPaletteItem(
                id: "cmd:open_model_hub",
                group: .commands,
                title: "打开 AI 设置",
                subtitle: "配置 AI 模型、联网搜索与桌面菜单栏",
                systemImage: "cpu",
                shortcutHint: "⌘,",
                keywords: ["ai", "model", "hub", "settings", "byok", "api", "key", "search", "mx", "moxing", "模型", "设置", "联网", "菜单栏"],
                isEnabled: true,
                action: .openModelHub
            ),
            CommandPaletteItem(
                id: "cmd:open_time_machine",
                group: .commands,
                title: "打开 Time Machine 版本历史",
                subtitle: hasCurrentIsland ? "查看历史快照并无损回滚 Schema" : "请先选择一个小岛",
                systemImage: "clock.arrow.circlepath",
                shortcutHint: "⌘⇧T",
                keywords: ["tm", "time", "machine", "history", "rollback", "bb", "banben", "回滚", "版本"],
                isEnabled: hasCurrentIsland,
                action: .openTimeMachine
            ),
            CommandPaletteItem(
                id: "cmd:export_json",
                group: .commands,
                title: "导出当前岛屿 JSON",
                subtitle: hasCurrentIsland ? "导出全量版本与业务记录 (Day-1 逃生舱)" : "请先选择一个小岛",
                systemImage: "square.and.arrow.up",
                shortcutHint: nil,
                keywords: ["export", "json", "dc", "daochu", "导出"],
                isEnabled: hasCurrentIsland,
                action: .exportCurrentIslandJson
            ),
            CommandPaletteItem(
                id: "cmd:toggle_pin_menubar",
                group: .commands,
                title: isCurrentPinned ? "取消在菜单栏钉选当前小岛" : "在菜单栏钉选当前小岛",
                subtitle: hasCurrentIsland ? "在顶部菜单栏固定展示该小岛实时胶囊" : "请先选择一个小岛",
                systemImage: isCurrentPinned ? "pin.slash" : "pin",
                shortcutHint: nil,
                keywords: ["pin", "menubar", "dx", "dingxuan", "cdl", "菜单栏", "钉选"],
                isEnabled: hasCurrentIsland,
                action: .togglePinCurrentIslandToMenuBar
            ),
            CommandPaletteItem(
                id: "cmd:run_shaper_demo",
                group: .commands,
                title: "试玩 AI 塑形演示（免 Key）",
                subtitle: "零配置体验真实沙箱塑形、Ghost 对比与 Time Machine",
                systemImage: "play.circle",
                shortcutHint: nil,
                keywords: ["demo", "play", "sw", "shiwan", "yanshi", "试玩", "演示", "免key"],
                isEnabled: true,
                action: .runShaperDemo
            ),
        ])

        return items
    }

    /// Filters and deterministically ranks `items` against `query`.
    /// Empty query preserves original item order.
    public static func filter(items: [CommandPaletteItem], query: String) -> [CommandPaletteItem] {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return items
        }

        let normalizedQuery = trimmed.lowercased()
        let compactQuery = normalizedQuery.replacingOccurrences(of: " ", with: "")
        guard !compactQuery.isEmpty else {
            return items
        }

        var scored: [(index: Int, score: Int, item: CommandPaletteItem)] = []
        scored.reserveCapacity(items.count)

        for (index, item) in items.enumerated() {
            if let bestScore = score(item: item, query: normalizedQuery, compactQuery: compactQuery) {
                scored.append((index: index, score: bestScore, item: item))
            }
        }

        scored.sort { lhs, rhs in
            if lhs.score != rhs.score {
                return lhs.score > rhs.score
            }
            if lhs.item.isEnabled != rhs.item.isEnabled {
                return lhs.item.isEnabled && !rhs.item.isEnabled
            }
            return lhs.index < rhs.index
        }

        return scored.map(\.item)
    }

    private static func score(
        item: CommandPaletteItem,
        query: String,
        compactQuery: String
    ) -> Int? {
        var best: Int?

        func consider(_ candidateScore: Int?) {
            guard let candidateScore else { return }
            if let existing = best {
                best = max(existing, candidateScore)
            } else {
                best = candidateScore
            }
        }

        consider(matchScore(text: item.title, query: query, compactQuery: compactQuery).map { $0 + 120 })

        for keyword in item.keywords {
            consider(matchScore(text: keyword, query: query, compactQuery: compactQuery).map { $0 + 80 })
        }

        consider(matchScore(text: item.subtitle, query: query, compactQuery: compactQuery).map { $0 + 20 })

        return best
    }

    /// Evaluates match quality on a single string:
    /// exact > prefix > word-boundary prefix > contiguous substring > ordered subsequence.
    private static func matchScore(text: String, query: String, compactQuery: String) -> Int? {
        let lowerText = text.lowercased()
        guard !lowerText.isEmpty else { return nil }

        if lowerText == query || lowerText == compactQuery {
            return 1_000
        }
        if lowerText.hasPrefix(query) || lowerText.hasPrefix(compactQuery) {
            return 850
        }

        let words = lowerText.split { !$0.isLetter && !$0.isNumber }
        if words.contains(where: { $0.hasPrefix(compactQuery) }) {
            return 720
        }

        if let range = lowerText.range(of: query) ?? lowerText.range(of: compactQuery) {
            let offset = lowerText.distance(from: lowerText.startIndex, to: range.lowerBound)
            return max(420, 620 - min(offset * 4, 200))
        }

        // Ordered character subsequence match (ignoring spaces in query).
        let textChars = Array(lowerText)
        let queryChars = Array(compactQuery)
        var qIdx = 0
        var firstMatchIdx: Int?
        var lastMatchIdx = 0
        var boundaryHits = 0
        var consecutiveHits = 0
        var prevMatchIdx: Int?

        for (tIdx, ch) in textChars.enumerated() where qIdx < queryChars.count {
            if ch == queryChars[qIdx] {
                if firstMatchIdx == nil {
                    firstMatchIdx = tIdx
                }
                if tIdx == 0 || !textChars[tIdx - 1].isLetter && !textChars[tIdx - 1].isNumber {
                    boundaryHits += 1
                }
                if let prev = prevMatchIdx, tIdx == prev + 1 {
                    consecutiveHits += 1
                }
                prevMatchIdx = tIdx
                lastMatchIdx = tIdx
                qIdx += 1
            }
        }

        guard qIdx == queryChars.count, let startIdx = firstMatchIdx else {
            return nil
        }

        let span = max(1, lastMatchIdx - startIdx + 1)
        let tightnessBonus = max(0, 80 - (span - queryChars.count) * 4)
        return 180 + boundaryHits * 45 + consecutiveHits * 25 + tightnessBonus
    }

    /// Evaluates lightweight "quick log + shape" route intents without calling any LLM or
    /// parsing free-form records into SQLite (Design v2 §3.3).
    public static func matchRouteIntents(
        query: String,
        currentIslandId: String?,
        defaultCreateFormViewId: String = "create",
        hasHighScoreCommandHit: Bool = false,
        language: SuggestionLanguage = .zhHans
    ) -> [CommandPaletteRouteSuggestion] {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return []
        }

        let lower = trimmed.lowercased()
        var suggestions: [CommandPaletteRouteSuggestion] = []

        if currentIslandId != nil, isQuickLogQuery(lower) {
            suggestions.append(
                CommandPaletteRouteSuggestion(
                    id: "route:quick_log",
                    title: language == .en ? "Quick log in current island" : "快速记一笔（打开录入表单）",
                    subtitle: language == .en
                        ? "Opens the native create form sheet with full validation"
                        : "打开当前小岛原生录入表单，避免误解析写入脏数据",
                    systemImage: "plus.circle.fill",
                    intent: .quickLogCurrentIsland(suggestedFormViewId: defaultCreateFormViewId)
                )
            )
        }

        if trimmed.count >= 4 && !hasHighScoreCommandHit {
            if currentIslandId != nil {
                suggestions.append(
                    CommandPaletteRouteSuggestion(
                        id: "route:shape_prompt",
                        title: language == .en
                            ? "Ask Shaper: \(trimmed)"
                            : "让 Shaper 修改：\(trimmed)",
                        subtitle: language == .en
                            ? "Opens Shaper Inspector with this instruction prefilled"
                            : "带入当前输入打开 Shaper 面板进行预览与校验",
                        systemImage: "sparkles",
                        intent: .shapeWithPrompt(instruction: trimmed)
                    )
                )
            }
            suggestions.append(
                CommandPaletteRouteSuggestion(
                    id: "route:create_island_prompt",
                    title: language == .en
                        ? "Create island: \(trimmed)"
                        : "新建小岛：\(trimmed)",
                    subtitle: language == .en
                        ? "Opens L3 island creation with this prompt prefilled"
                        : "带入当前需求打开新建小岛（L3）流程",
                    systemImage: "plus.app",
                    intent: .createIslandWithPrompt(instruction: trimmed)
                )
            )
        }

        return suggestions
    }

    /// Resolves the actual create-form view ID from an island's IR / `.holm.json` package JSON,
    /// instead of assuming a hardcoded `"create"` view ID.
    public static func resolveCreateFormViewId(fromPackageJson json: String) -> String? {
        guard let data = json.data(using: .utf8),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let ir = (root["ir"] as? [String: Any]) ?? Optional(root),
              let views = ir["views"] as? [String: Any] else {
            return nil
        }

        // First look for any view (excluding "home" unless it's the only one) containing a create-mode Form.
        let orderedIds = views.keys.sorted { lhs, rhs in
            if lhs == "home" { return false }
            if rhs == "home" { return true }
            return lhs < rhs
        }
        for viewId in orderedIds {
            guard let viewNode = views[viewId] else { continue }
            if containsCreateForm(viewNode) {
                return viewId
            }
        }
        return nil
    }

    private static func containsCreateForm(_ node: Any) -> Bool {
        guard let dict = node as? [String: Any] else { return false }
        if (dict["type"] as? String) == "form",
           (dict["mode"] as? String) == "create" {
            return true
        }
        for slot in ["children", "toolbar"] {
            if let list = dict[slot] as? [Any], list.contains(where: containsCreateForm) {
                return true
            }
        }
        for slot in ["item_template", "empty_state"] {
            if let child = dict[slot], containsCreateForm(child) {
                return true
            }
        }
        return false
    }

    private static func isQuickLogQuery(_ lower: String) -> Bool {
        let prefixes = ["记", "+", "add", "log", "喝水", "打卡", "记账"]
        return prefixes.contains { prefix in
            lower == prefix || lower.hasPrefix("\(prefix) ") || (prefix == "记" && lower.hasPrefix("记")) || (prefix == "+" && lower.hasPrefix("+"))
        }
    }

    private static func seedAliases(for islandId: String) -> [String] {
        switch islandId {
        case "caffeine_tracker":
            return ["kf", "kfy", "kafei", "kafeiyin", "caff", "caffeine", "coffee"]
        case "daily_ledger":
            return ["jz", "jizhang", "rcjz", "ledger", "expense", "money"]
        case "habit_pulse":
            return ["xg", "xiguan", "dk", "daka", "habit", "fitness", "streak"]
        case "decision_journal":
            return ["xz", "xuanze", "decision", "journal", "choice", "review"]
        case "life_lab":
            return ["sh", "sy", "shiyan", "life", "lab", "experiment"]
        case "temp_rule_lab":
            return ["gz", "guize", "rule", "trial", "stamp"]
        case "weekend_handoff":
            return ["jj", "jiaojie", "handoff", "weekend", "board"]
        case "object_afterlife":
            return ["wp", "wupin", "object", "afterlife", "care", "archive"]
        case "user_manual":
            return ["sm", "shuomingshu", "manual", "me", "guide"]
        default:
            return []
        }
    }
}
