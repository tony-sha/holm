import Foundation

/// Non-destructive display-layer localization overlay for the three built-in seed islands.
///
/// Design constraints (Design v2 §5.2):
/// - Built-in `seeds/*.json` and bundled copies stay byte-identical (Seed Parity CI stays green).
/// - Underlying SQLite keys, canonical enum values (`餐饮`, `居住`, ...), `SegmentedOption.value`,
///   action params, form defaults, and `holm-expr` filter formulas are **never** mutated.
/// - Translation applies **only** when `islandId` is one of the three built-in seeds and the
///   effective display language is English (`en`).
/// - Only exact whitelisted strings and finite runtime prefix/suffix templates are mapped;
///   any user-created or Shaper-edited text passes through verbatim.
/// - Provides reverse keyword mapping (`mapSearchQueryForSeed`) so English queries such as
///   `"Dining"` still match canonical Chinese records (`"餐饮"`) stored in SQLite.
public enum SeedLocalizationOverlay {
    public static let builtInSeedIslandIds: Set<String> = [
        "caffeine_tracker",
        "daily_ledger",
        "habit_pulse",
    ]

    // MARK: - Canonical Enum Display Mappings (storage stays canonical!)

    /// Canonical Chinese category keys in `daily_ledger.json` -> English display labels.
    public static let dailyLedgerCategoryEN: [String: String] = [
        "餐饮": "Dining",
        "交通": "Transport",
        "居住": "Housing",
        "购物": "Shopping",
        "娱乐": "Entertainment",
        "薪资": "Salary",
        "其他": "Other",
    ]

    /// Canonical `kind` enum values in `daily_ledger.json` -> English display labels.
    public static let dailyLedgerKindEN: [String: String] = [
        "expense": "Expense",
        "income": "Income",
    ]

    /// Canonical preset habit values in `habit_pulse.json` -> English display labels.
    public static let habitPulseHabitEN: [String: String] = [
        "力量训练": "Strength Training",
        "晨跑 5km": "Morning Run 5km",
        "拉伸冥想": "Stretch & Meditate",
    ]

    // MARK: - Reverse Search Keyword Tables (English -> canonical Chinese enum)

    private struct ReverseSearchEntry: Sendable {
        let english: String
        let minPrefixLength: Int?
        let canonicalValue: String
    }

    private static let dailyLedgerReverseSearch: [ReverseSearchEntry] = [
        // Primary canonical English labels (safe unambiguous prefix matching allowed)
        ReverseSearchEntry(english: "dining", minPrefixLength: 3, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "transport", minPrefixLength: 3, canonicalValue: "交通"),
        ReverseSearchEntry(english: "housing", minPrefixLength: 3, canonicalValue: "居住"),
        ReverseSearchEntry(english: "shopping", minPrefixLength: 3, canonicalValue: "购物"),
        ReverseSearchEntry(english: "entertainment", minPrefixLength: 3, canonicalValue: "娱乐"),
        ReverseSearchEntry(english: "salary", minPrefixLength: 3, canonicalValue: "薪资"),
        ReverseSearchEntry(english: "other", minPrefixLength: 3, canonicalValue: "其他"),
        // Helpful exact synonyms (no prefix guessing to avoid false positives)
        ReverseSearchEntry(english: "food", minPrefixLength: nil, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "meal", minPrefixLength: nil, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "meals", minPrefixLength: nil, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "restaurant", minPrefixLength: nil, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "transit", minPrefixLength: nil, canonicalValue: "交通"),
        ReverseSearchEntry(english: "commute", minPrefixLength: nil, canonicalValue: "交通"),
        ReverseSearchEntry(english: "subway", minPrefixLength: nil, canonicalValue: "交通"),
        ReverseSearchEntry(english: "taxi", minPrefixLength: nil, canonicalValue: "交通"),
        ReverseSearchEntry(english: "rent", minPrefixLength: nil, canonicalValue: "居住"),
        ReverseSearchEntry(english: "utilities", minPrefixLength: nil, canonicalValue: "居住"),
        ReverseSearchEntry(english: "shop", minPrefixLength: nil, canonicalValue: "购物"),
        ReverseSearchEntry(english: "retail", minPrefixLength: nil, canonicalValue: "购物"),
        ReverseSearchEntry(english: "fun", minPrefixLength: nil, canonicalValue: "娱乐"),
        ReverseSearchEntry(english: "leisure", minPrefixLength: nil, canonicalValue: "娱乐"),
        ReverseSearchEntry(english: "movie", minPrefixLength: nil, canonicalValue: "娱乐"),
        ReverseSearchEntry(english: "payroll", minPrefixLength: nil, canonicalValue: "薪资"),
        ReverseSearchEntry(english: "wage", minPrefixLength: nil, canonicalValue: "薪资"),
        ReverseSearchEntry(english: "misc", minPrefixLength: nil, canonicalValue: "其他"),
    ]

    private static let habitPulseReverseSearch: [ReverseSearchEntry] = [
        ReverseSearchEntry(english: "strength training", minPrefixLength: 5, canonicalValue: "力量训练"),
        ReverseSearchEntry(english: "strength", minPrefixLength: 4, canonicalValue: "力量训练"),
        ReverseSearchEntry(english: "weights", minPrefixLength: nil, canonicalValue: "力量训练"),
        ReverseSearchEntry(english: "morning run 5km", minPrefixLength: 7, canonicalValue: "晨跑 5km"),
        ReverseSearchEntry(english: "morning run", minPrefixLength: nil, canonicalValue: "晨跑 5km"),
        ReverseSearchEntry(english: "running", minPrefixLength: nil, canonicalValue: "晨跑 5km"),
        ReverseSearchEntry(english: "run", minPrefixLength: nil, canonicalValue: "晨跑 5km"),
        ReverseSearchEntry(english: "stretch & meditate", minPrefixLength: 5, canonicalValue: "拉伸冥想"),
        ReverseSearchEntry(english: "stretch", minPrefixLength: 4, canonicalValue: "拉伸冥想"),
        ReverseSearchEntry(english: "meditate", minPrefixLength: 4, canonicalValue: "拉伸冥想"),
        ReverseSearchEntry(english: "meditation", minPrefixLength: 4, canonicalValue: "拉伸冥想"),
        ReverseSearchEntry(english: "yoga", minPrefixLength: nil, canonicalValue: "拉伸冥想"),
    ]

    // MARK: - Exact Static Copy Whitelists (per seed)

    private static let commonStaticEN: [String: String] = [
        "删除": "Delete",
        "取消": "Cancel",
        "保存": "Save",
        "保存修改": "Save Changes",
        "确认": "Confirm",
        "备注": "Note",
        "搜索...": "Search...",
    ]

    private static let caffeineStaticEN: [String: String] = [
        "咖啡因雷达": "Caffeine Radar",
        "实时估算体内咖啡因半衰期残留，追踪每日摄入与近 7 日趋势": "Estimate real-time caffeine half-life level, daily intake, and 7-day trend",
        "咖啡因记录": "Caffeine Entry",
        "5 小时半衰期代谢追踪": "5-hour half-life tracker",
        "记录咖啡因": "Log Caffeine",
        "当前体内残留": "Active in System",
        "按 5h 半衰期实时衰减": "Decays with a 5h half-life",
        "今日累计摄入": "Today's Intake",
        "快捷打卡": "Quick Log",
        "浓缩 +65mg": "Espresso +65mg",
        "冰美式 +120mg": "Iced Americano +120mg",
        "热拿铁 +85mg": "Hot Latte +85mg",
        "浓缩咖啡": "Espresso",
        "冰美式": "Iced Americano",
        "热拿铁": "Hot Latte",
        "快捷记录": "Quick log",
        "近 7 日摄入趋势": "7-Day Intake Trend",
        "每日上限 400mg": "Daily limit 400mg",
        "今日记录": "Today's Entries",
        "今日暂未摄入咖啡因": "No caffeine logged today",
        "点击上方快捷标签或右上角 + 快速记录": "Tap a quick chip above or + to log your first cup",
        "记一杯": "Log a Cup",
        "新增咖啡因记录": "New Caffeine Entry",
        "保存记录": "Save Entry",
        "饮品名称": "Drink",
        "如 冰美式 / 乌龙茶": "e.g. Iced Americano / Oolong Tea",
        "如 冰美式": "e.g. Iced Americano",
        "咖啡因含量 (mg)": "Caffeine (mg)",
        "容量 (ml)": "Volume (ml)",
        "默认 240": "Default 240",
        "饮用时间": "Time",
        "可选：门店或感受": "Optional: shop or notes",
        "编辑咖啡因记录": "Edit Caffeine Entry",
        "删除这条记录": "Delete Entry",
        "已记录咖啡因摄入": "Caffeine logged",
        "请输入饮品名称": "Please enter a drink name",
        "咖啡因含量须在 1 到 1000 mg 之间": "Caffeine must be between 1 and 1000 mg",
        "已保存记录": "Entry saved",
        "已更新记录": "Entry updated",
        "确认删除这条咖啡因记录？": "Delete this caffeine entry?",
        "删除后当日摄入统计会同步重新计算。": "Today's intake totals will be recalculated.",
        "已删除记录": "Entry deleted",
    ]

    private static let dailyLedgerStaticEN: [String: String] = [
        "极简日常记账": "Daily Ledger",
        "按月翻页收支统计、关键字实时检索与分类占比可视化": "Monthly income & expense tracking, live search, and category breakdown",
        "收支流水": "Transaction",
        "上个月": "Previous Month",
        "下个月": "Next Month",
        "记一笔": "Add Entry",
        "本月支出": "Monthly Expenses",
        "本月收入": "Monthly Income",
        "搜索消费项目、分类或备注": "Search items, categories, or notes",
        "全部": "All",
        "支出": "Expenses",
        "收入": "Income",
        "支出分类占比": "Spending by Category",
        "本月暂无支出分类数据": "No expense categories this month",
        "新增一笔支出后将自动生成分类占比": "Add an expense to see the category breakdown",
        "收支明细": "Transactions",
        "当前筛选下暂无账单": "No matching transactions",
        "尝试切换月份、清空搜索词或记一笔新账单": "Try another month, clear your search, or add a transaction",
        "保存账单": "Save Transaction",
        "项目名称": "Title",
        "如 午餐 / 地铁通勤": "e.g. Lunch / Subway",
        "金额 (元)": "Amount",
        "类型": "Type",
        "分类": "Category",
        "记账时间": "Date",
        "可选备注": "Optional note",
        "编辑账单": "Edit Transaction",
        "删除这笔账单": "Delete Transaction",
        "请输入项目名称": "Please enter a title",
        "金额必须大于 0": "Amount must be greater than 0",
        "已记入账本": "Transaction saved",
        "账单已更新": "Transaction updated",
        "确认删除这笔账单？": "Delete this transaction?",
        "删除后本月汇总与分类占比将重新计算。": "Monthly totals and category shares will be recalculated.",
        "已删除账单": "Transaction deleted",
    ]

    private static let habitPulseStaticEN: [String: String] = [
        "习惯与健身打卡": "Habit Pulse",
        "支持连续天数 streak 统计、一键打卡/撤销切换与近 7 日打卡趋势": "Track streaks, toggle daily check-ins in one tap, and view 7-day trends",
        "习惯打卡": "Habit Check-in",
        "自定义打卡": "Custom Check-in",
        "连续打卡": "Streak",
        "累计完成": "Total Check-ins",
        "今日打卡 / 撤销切换": "Check In / Undo Today",
        "近 7 日打卡趋势": "7-Day Check-in Trend",
        "次": "times",
        "历史打卡记录": "Check-in History",
        "点击上方按钮立即完成第一次打卡": "Tap the button above to log your first check-in",
        "立即打卡": "Check In Now",
        "补充打卡记录": "Add Check-in",
        "提交打卡": "Save Check-in",
        "习惯项目": "Habit",
        "如 力量训练 / 晨跑 5km": "e.g. Strength Training / Morning Run 5km",
        "打卡时间": "Time",
        "时长 (分钟)": "Duration (min)",
        "默认 30": "Default 30",
        "训练备注": "Notes",
        "记录组数、配速或状态": "Sets, pace, or how you felt",
        "编辑打卡记录": "Edit Check-in",
        "删除这条打卡": "Delete Check-in",
        "今日完成": "Completed today",
        "已撤销今日打卡": "Today's check-in undone",
        "今日打卡成功！": "Checked in for today!",
        "请输入习惯项目名称": "Please enter a habit name",
        "已记录打卡": "Check-in saved",
        "打卡记录已更新": "Check-in updated",
        "确认删除这条打卡记录？": "Delete this check-in?",
        "删除后连续天数统计会随之更新。": "Your streak stats will be updated.",
        "已删除打卡记录": "Check-in deleted",
    ]

    // MARK: - Public API

    /// Returns `true` when `islandId` is a built-in seed eligible for the overlay.
    public static func isBuiltInSeed(_ islandId: String) -> Bool {
        builtInSeedIslandIds.contains(islandId)
    }

    /// Returns the static English translation map for a built-in seed (useful for export overlays).
    public static func staticTranslationsEN(for islandId: String) -> [String: String] {
        switch islandId {
        case "caffeine_tracker":
            return commonStaticEN.merging(caffeineStaticEN) { _, new in new }
        case "daily_ledger":
            return commonStaticEN
                .merging(dailyLedgerCategoryEN) { _, new in new }
                .merging(dailyLedgerStaticEN) { _, new in new }
        case "habit_pulse":
            return commonStaticEN
                .merging(habitPulseHabitEN) { _, new in new }
                .merging(habitPulseStaticEN) { _, new in new }
        default:
            return [:]
        }
    }

    /// Maps an `IslandSummary`'s display name and description without altering `islandId` or stored metadata.
    public static func localizedSummary(
        _ summary: IslandSummary,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> IslandSummary {
        guard isBuiltInSeed(summary.islandId),
              HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages) else {
            return summary
        }

        // Only replace if the stored name/description still matches the canonical seed text.
        // If the user renamed the island via Shaper, preserve their custom text verbatim.
        let translations = staticTranslationsEN(for: summary.islandId)
        let resolvedName = translations[summary.name] ?? summary.name
        let resolvedDescription = summary.description.map { translations[$0] ?? $0 }

        return IslandSummary(
            islandId: summary.islandId,
            name: resolvedName,
            icon: summary.icon,
            accent: summary.accent,
            headRevId: summary.headRevId,
            schemaRev: summary.schemaRev,
            recordCount: summary.recordCount,
            updatedAtMs: summary.updatedAtMs,
            description: resolvedDescription
        )
    }

    /// Maps a canonical enum value to its display label while keeping storage keys untouched.
    public static func localizedEnumDisplayValue(
        _ canonicalValue: String,
        islandId: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        guard isBuiltInSeed(islandId),
              HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages) else {
            return canonicalValue
        }

        switch islandId {
        case "daily_ledger":
            if let cat = dailyLedgerCategoryEN[canonicalValue] { return cat }
            if let kind = dailyLedgerKindEN[canonicalValue] { return kind }
            return canonicalValue
        case "habit_pulse":
            return habitPulseHabitEN[canonicalValue] ?? canonicalValue
        default:
            return canonicalValue
        }
    }

    /// Maps a display string (static label OR whitelisted runtime interpolated template)
    /// for a built-in seed island. Non-seed islands and non-whitelisted strings pass through unchanged.
    public static func mapText(
        _ text: String,
        islandId: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        guard !text.isEmpty,
              isBuiltInSeed(islandId),
              HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages) else {
            return text
        }

        if let direct = lookupExact(text, islandId: islandId) {
            return direct
        }

        if let templated = mapRuntimeTemplate(text, islandId: islandId) {
            return templated
        }

        return text
    }

    /// Reverse-maps an English search keyword back to the canonical Chinese enum value stored in SQLite
    /// when querying a built-in seed in English mode. Non-matching queries pass through untouched.
    ///
    /// Example: `mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "Dining", language: .en)` -> `"餐饮"`.
    public static func mapSearchQueryForSeed(
        islandId: String,
        rawQuery: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        let trimmed = rawQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty,
              isBuiltInSeed(islandId),
              HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages) else {
            return rawQuery
        }

        let lowered = trimmed.lowercased()
        let entries: [ReverseSearchEntry]
        switch islandId {
        case "daily_ledger":
            entries = dailyLedgerReverseSearch
        case "habit_pulse":
            entries = habitPulseReverseSearch
        default:
            return rawQuery
        }

        // 1. Exact match first
        if let exact = entries.first(where: { $0.english == lowered }) {
            return exact.canonicalValue
        }

        // 2. Safe unambiguous prefix match (only when a single canonical value matches)
        let prefixMatches = Set(
            entries.compactMap { entry -> String? in
                guard let minLen = entry.minPrefixLength,
                      lowered.count >= minLen,
                      entry.english.hasPrefix(lowered) else {
                    return nil
                }
                return entry.canonicalValue
            }
        )
        if prefixMatches.count == 1, let single = prefixMatches.first {
            return single
        }

        return rawQuery
    }

    /// Returns a display-localized copy of a `MenuBarSnapshot` without touching its `islandId` or underlying arena IDs.
    public static func localizedMenuBarSnapshot(
        _ snapshot: MenuBarSnapshot,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> MenuBarSnapshot {
        guard isBuiltInSeed(snapshot.islandId),
              HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages) else {
            return snapshot
        }

        return MenuBarSnapshot(
            islandId: snapshot.islandId,
            islandName: mapText(snapshot.islandName, islandId: snapshot.islandId, language: .en, defaults: defaults, preferredLanguages: preferredLanguages),
            accent: snapshot.accent,
            sfSymbol: snapshot.sfSymbol,
            pillIcon: snapshot.pillIcon,
            pillText: mapText(snapshot.pillText, islandId: snapshot.islandId, language: .en, defaults: defaults, preferredLanguages: preferredLanguages),
            arena: localizedArena(snapshot.arena, islandId: snapshot.islandId, language: .en, defaults: defaults, preferredLanguages: preferredLanguages)
        )
    }

    /// Produces a display-localized copy of a `ResolvedArena` for a built-in seed.
    ///
    /// Strictly non-destructive: `irNodeId`, `renderId`, `action`, `stateKey`, `SegmentedOption.value`,
    /// `SearchBarProps.currentValue`, `FormProps.initialValues`, `FormProps.fieldDefaults`, and
    /// `RecordRowProps.recordKey` are preserved byte-for-byte.
    public static func localizedArena(
        _ arena: ResolvedArena,
        islandId: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> ResolvedArena {
        guard isBuiltInSeed(islandId),
              HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages) else {
            return arena
        }

        let localizedNodes = arena.nodes.map { node in
            FlatResolvedNode(
                irNodeId: node.irNodeId,
                renderId: node.renderId,
                kind: localizeNodeKind(node.kind, islandId: islandId),
                childrenIndices: node.childrenIndices,
                diffStatus: node.diffStatus,
                desktopColumn: node.desktopColumn
            )
        }

        return ResolvedArena(
            snapshotSeq: arena.snapshotSeq,
            refreshPolicy: arena.refreshPolicy,
            rootIndex: arena.rootIndex,
            nodes: localizedNodes
        )
    }

    // MARK: - Private Helpers

    private static func lookupExact(_ text: String, islandId: String) -> String? {
        if let value = commonStaticEN[text] { return value }
        switch islandId {
        case "caffeine_tracker":
            return caffeineStaticEN[text]
        case "daily_ledger":
            if let cat = dailyLedgerCategoryEN[text] { return cat }
            return dailyLedgerStaticEN[text]
        case "habit_pulse":
            if let habit = habitPulseHabitEN[text] { return habit }
            return habitPulseStaticEN[text]
        default:
            return nil
        }
    }

    private static func mapRuntimeTemplate(_ text: String, islandId: String) -> String? {
        switch islandId {
        case "caffeine_tracker":
            return mapCaffeineTemplate(text)
        case "daily_ledger":
            return mapDailyLedgerTemplate(text)
        case "habit_pulse":
            return mapHabitPulseTemplate(text)
        default:
            return nil
        }
    }

    private static func mapCaffeineTemplate(_ text: String) -> String? {
        // "建议上限 400 mg · 2 杯" -> "Limit 400 mg · 2 cups"
        if let inner = stripAffixes(text, prefix: "建议上限 ", suffix: " 杯") {
            let parts = inner.components(separatedBy: " mg · ")
            if parts.count == 2, isNumericToken(parts[0]), isNumericToken(parts[1]) {
                let countWord = parts[1] == "1" ? "cup" : "cups"
                return "Limit \(parts[0]) mg · \(parts[1]) \(countWord)"
            }
        }
        return nil
    }

    private static func mapDailyLedgerTemplate(_ text: String) -> String? {
        // "共 12 笔支出" -> "12 expenses"
        if let n = stripAffixes(text, prefix: "共 ", suffix: " 笔支出"), isNumericToken(n) {
            let unit = n == "1" ? "expense" : "expenses"
            return "\(n) \(unit)"
        }
        // "3 笔 · 占比 42.5%" -> "3 tx · 42.5%"
        if let inner = stripAffixes(text, prefix: "", suffix: "%") {
            let parts = inner.components(separatedBy: " 笔 · 占比 ")
            if parts.count == 2, isNumericToken(parts[0]), isNumericToken(parts[1]) {
                return "\(parts[0]) tx · \(parts[1])%"
            }
        }
        // "餐饮 · 午饭" or "餐饮 · " -> "Dining · 午饭" / "Dining"
        if let range = text.range(of: " · ") {
            let head = String(text[..<range.lowerBound])
            let tail = String(text[range.upperBound...])
            if let mappedHead = dailyLedgerCategoryEN[head] {
                return tail.isEmpty ? mappedHead : "\(mappedHead) · \(tail)"
            }
        }
        return nil
    }

    private static func mapHabitPulseTemplate(_ text: String) -> String? {
        // "当前目标：力量训练" -> "Current goal: Strength Training"
        if text.hasPrefix("当前目标：") {
            let habit = String(text.dropFirst("当前目标：".count))
            let mapped = habitPulseHabitEN[habit] ?? habit
            return "Current goal: \(mapped)"
        }
        // "还没有「力量训练」打卡记录" -> "No check-ins for “Strength Training” yet"
        if let habit = stripAffixes(text, prefix: "还没有「", suffix: "」打卡记录") {
            let mapped = habitPulseHabitEN[habit] ?? habit
            return "No check-ins for “\(mapped)” yet"
        }
        // "保持节奏，今日已打卡 1 次" -> "Keep it up · 1 check-in today"
        if let n = stripAffixes(text, prefix: "保持节奏，今日已打卡 ", suffix: " 次"), isNumericToken(n) {
            let unit = n == "1" ? "check-in" : "check-ins"
            return "Keep it up · \(n) \(unit) today"
        }
        // "累计投入 90 分钟" -> "90 min logged"
        if let n = stripAffixes(text, prefix: "累计投入 ", suffix: " 分钟"), isNumericToken(n) {
            return "\(n) min logged"
        }
        // "30 分钟" -> "30 min"
        if let n = stripAffixes(text, prefix: "", suffix: " 分钟"), isNumericToken(n) {
            return "\(n) min"
        }
        // "5 天" -> "5 days" / "1 day"
        if let n = stripAffixes(text, prefix: "", suffix: " 天"), isNumericToken(n) {
            let unit = n == "1" ? "day" : "days"
            return "\(n) \(unit)"
        }
        // "5天" -> "5d" (menubar pill)
        if let n = stripAffixes(text, prefix: "", suffix: "天"), isNumericToken(n) {
            return "\(n)d"
        }
        // "12 次" -> "12 check-ins" / "1 check-in"
        if let n = stripAffixes(text, prefix: "", suffix: " 次"), isNumericToken(n) {
            let unit = n == "1" ? "check-in" : "check-ins"
            return "\(n) \(unit)"
        }
        return nil
    }

    private static func stripAffixes(_ text: String, prefix: String, suffix: String) -> String? {
        guard text.hasPrefix(prefix),
              text.hasSuffix(suffix),
              text.count >= prefix.count + suffix.count else {
            return nil
        }
        let start = text.index(text.startIndex, offsetBy: prefix.count)
        let end = text.index(text.endIndex, offsetBy: -suffix.count)
        guard start <= end else { return nil }
        return String(text[start..<end])
    }

    private static func isNumericToken(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return false }
        return trimmed.allSatisfy { ch in
            ch.isASCII && (ch.isNumber || ch == "." || ch == "-" || ch == ",")
        }
    }

    private static func localizeAction(_ action: ActionInvocation, islandId: String) -> ActionInvocation {
        guard let confirm = action.confirm else { return action }
        func tr(_ s: String) -> String { mapText(s, islandId: islandId, language: .en) }
        return ActionInvocation(
            actionId: action.actionId,
            args: action.args,
            confirm: ConfirmSpec(
                title: tr(confirm.title),
                message: tr(confirm.message),
                confirmLabel: tr(confirm.confirmLabel),
                cancelLabel: tr(confirm.cancelLabel),
                isDestructive: confirm.isDestructive
            )
        )
    }

    private static func localizeFieldType(_ fieldType: FieldInputType, islandId: String) -> FieldInputType {
        guard case let .enumOptions(options) = fieldType else { return fieldType }
        let localized = options.map { option in
            EnumOption(
                value: option.value,
                label: localizedEnumDisplayValue(option.label, islandId: islandId, language: .en)
            )
        }
        return .enumOptions(localized)
    }

    private static func localizeNodeKind(_ kind: FlatNodeKind, islandId: String) -> FlatNodeKind {
        func tr(_ s: String) -> String {
            mapText(s, islandId: islandId, language: .en)
        }
        func trOpt(_ s: String?) -> String? {
            s.map(tr)
        }

        switch kind {
        case let .page(p):
            return .page(PageProps(
                title: tr(p.title),
                subtitle: trOpt(p.subtitle),
                desktopLayout: p.desktopLayout,
                toolbarIndices: p.toolbarIndices
            ))
        case let .section(p):
            return .section(SectionProps(
                title: trOpt(p.title),
                subtitle: trOpt(p.subtitle),
                collapsible: p.collapsible,
                aiEditable: p.aiEditable
            ))
        case let .metricCard(p):
            return .metricCard(MetricCardProps(
                label: tr(p.label),
                value: tr(p.value),
                subtitle: trOpt(p.subtitle),
                icon: p.icon,
                tone: p.tone
            ))
        case let .chart(p):
            let threshold = p.thresholdLine.map {
                ChartThreshold(value: $0.value, label: trOpt($0.label), tone: $0.tone)
            }
            return .chart(ChartProps(
                chartType: p.chartType,
                title: trOpt(p.title),
                xLabel: trOpt(p.xLabel),
                yLabel: trOpt(p.yLabel),
                points: p.points,
                thresholdLine: threshold,
                tone: p.tone
            ))
        case let .progressBar(p):
            return .progressBar(ProgressBarProps(
                label: trOpt(p.label),
                current: p.current,
                target: p.target,
                ratio: p.ratio,
                subtitle: trOpt(p.subtitle),
                showPercentage: p.showPercentage,
                tone: p.tone
            ))
        case let .segmentedControl(p):
            // Keep option.value and currentValue untouched (canonical DB keys!).
            let options = p.options.map { option in
                SegmentedOption(
                    value: option.value,
                    label: localizedEnumDisplayValue(option.label, islandId: islandId, language: .en),
                    icon: option.icon
                )
            }
            return .segmentedControl(SegmentedControlProps(
                stateKey: p.stateKey,
                label: trOpt(p.label),
                currentValue: p.currentValue,
                options: options
            ))
        case let .recordRow(p):
            let localizedBadge: String?
            if let badge = p.badge {
                localizedBadge = localizedEnumDisplayValue(badge, islandId: islandId, language: .en)
            } else {
                localizedBadge = nil
            }
            return .recordRow(RecordRowProps(
                recordKey: p.recordKey,
                title: tr(p.title),
                subtitle: trOpt(p.subtitle),
                trailing: trOpt(p.trailing),
                badge: localizedBadge,
                badgeTone: p.badgeTone,
                progress: p.progress,
                icon: p.icon,
                onTapAction: p.onTapAction.map { localizeAction($0, islandId: islandId) },
                onDeleteAction: p.onDeleteAction.map { localizeAction($0, islandId: islandId) }
            ))
        case let .emptyState(p):
            return .emptyState(EmptyStateProps(
                icon: p.icon,
                title: tr(p.title),
                message: tr(p.message),
                actionLabel: trOpt(p.actionLabel),
                action: p.action.map { localizeAction($0, islandId: islandId) }
            ))
        case let .text(p):
            return .text(TextProps(
                content: tr(p.content),
                style: p.style,
                tone: p.tone
            ))
        case let .chipItem(p):
            return .chipItem(ChipItemProps(
                label: tr(p.label),
                icon: p.icon,
                selected: p.selected,
                tone: p.tone,
                action: localizeAction(p.action, islandId: islandId)
            ))
        case let .button(p):
            return .button(ButtonProps(
                label: tr(p.label),
                icon: p.icon,
                variant: p.variant,
                shortcut: p.shortcut,
                disabled: p.disabled,
                action: localizeAction(p.action, islandId: islandId)
            ))
        case let .iconButton(p):
            return .iconButton(IconButtonProps(
                icon: p.icon,
                accessibilityLabel: tr(p.accessibilityLabel),
                shortcut: p.shortcut,
                disabled: p.disabled,
                tone: p.tone,
                action: localizeAction(p.action, islandId: islandId)
            ))
        case let .searchBar(p):
            // Keep currentValue untouched (canonical query state!).
            return .searchBar(SearchBarProps(
                stateKey: p.stateKey,
                placeholder: tr(p.placeholder),
                currentValue: p.currentValue
            ))
        case let .form(p):
            // Keep entity, recordId, submitActionId, initialValues, fieldDefaults untouched.
            return .form(FormProps(
                entity: p.entity,
                mode: p.mode,
                recordId: p.recordId,
                submitActionId: p.submitActionId,
                submitLabel: tr(p.submitLabel),
                initialValues: p.initialValues,
                fieldDefaults: p.fieldDefaults
            ))
        case let .fieldInput(p):
            return .fieldInput(FieldInputProps(
                field: p.field,
                label: tr(p.label),
                placeholder: trOpt(p.placeholder),
                fieldType: localizeFieldType(p.fieldType, islandId: islandId),
                required: p.required,
                defaultValue: p.defaultValue,
                min: p.min,
                max: p.max
            ))
        case .vStack, .hStack, .metricGrid, .list, .actionChips, .errorPlaceholder,
             .heatmapGrid, .liveTimer, .timeline, .coverShelf, .kanbanBoard,
             .quadrantBoard, .stampGrid, .randomPicker, .mediaGallery,
             .imagePinboard, .filmstrip, .compareSlider, .tactileDial,
             .layoutFrame, .visualPlot, .pebbleJar, .livingScene, .creativeCanvas:
            return kind
        }
    }
}
