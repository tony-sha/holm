import Foundation
import Testing
@testable import HolmKit

@Suite("Localization, String Catalogs & Non-Destructive Seed Overlay Tests")
struct LocalizationTests {
    private static func makeTempDefaults() -> (UserDefaults, String) {
        let suite = "com.holm.tests.l10n.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return (defaults, suite)
    }

    private static func makeTempLprojBundle(
        enStrings: [String: String],
        zhStrings: [String: String]
    ) throws -> (URL, Bundle) {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-l10n-bundle-\(UUID().uuidString).bundle", isDirectory: true)
        let enDir = root.appendingPathComponent("en.lproj", isDirectory: true)
        let zhDir = root.appendingPathComponent("zh-Hans.lproj", isDirectory: true)
        try FileManager.default.createDirectory(at: enDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: zhDir, withIntermediateDirectories: true)

        func writeStrings(_ map: [String: String], to url: URL) throws {
            let content = map.map { key, value in
                let escapedKey = key.replacingOccurrences(of: "\"", with: "\\\"")
                let escapedValue = value.replacingOccurrences(of: "\"", with: "\\\"")
                return "\"\(escapedKey)\" = \"\(escapedValue)\";"
            }.joined(separator: "\n") + "\n"
            try content.write(to: url, atomically: true, encoding: .utf8)
        }

        try writeStrings(enStrings, to: enDir.appendingPathComponent("Localizable.strings"))
        try writeStrings(zhStrings, to: zhDir.appendingPathComponent("Localizable.strings"))

        let bundle = try #require(Bundle(url: root))
        return (root, bundle)
    }

    // MARK: - AppLanguage

    @Test("AppLanguage resolves system languages and persists overrides cleanly")
    func testAppLanguageResolutionAndPersistence() {
        #expect(AppLanguage.resolveSystemCode(preferredLanguages: ["zh-Hans-CN", "en-US"]) == "zh-Hans")
        #expect(AppLanguage.resolveSystemCode(preferredLanguages: ["zh-CN"]) == "zh-Hans")
        #expect(AppLanguage.resolveSystemCode(preferredLanguages: ["zh-SG"]) == "zh-Hans")
        #expect(AppLanguage.resolveSystemCode(preferredLanguages: ["zh"]) == "zh-Hans")
        #expect(AppLanguage.resolveSystemCode(preferredLanguages: ["en-US", "zh-Hans-CN"]) == "en")
        #expect(AppLanguage.resolveSystemCode(preferredLanguages: ["ja-JP"]) == "en")
        #expect(AppLanguage.resolveSystemCode(preferredLanguages: ["zh-Hant-TW"]) == "en")
        #expect(AppLanguage.resolveSystemCode(preferredLanguages: []) == "en")

        #expect(AppLanguage.en.isEnglish(preferredLanguages: ["zh-Hans-CN"]) == true)
        #expect(AppLanguage.zhHans.isSimplifiedChinese(preferredLanguages: ["en-US"]) == true)
        #expect(AppLanguage.system.isSimplifiedChinese(preferredLanguages: ["zh-Hans-US"]) == true)

        let (defaults, suite) = Self.makeTempDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        #expect(AppLanguage.loadOverride(from: defaults) == .system)
        AppLanguage.zhHans.saveOverride(to: defaults)
        #expect(defaults.string(forKey: AppLanguage.userDefaultsKey) == "zh-Hans")
        #expect(AppLanguage.loadOverride(from: defaults) == .zhHans)

        AppLanguage.en.saveOverride(to: defaults)
        #expect(AppLanguage.loadOverride(from: defaults) == .en)

        AppLanguage.system.saveOverride(to: defaults)
        #expect(defaults.object(forKey: AppLanguage.userDefaultsKey) == nil)
        #expect(AppLanguage.loadOverride(from: defaults) == .system)
    }

    // MARK: - HolmKitL10n & HolmAppL10n

    @Test("HolmKitL10n and HolmAppL10n resolve .lproj bundles and fall back safely when absent")
    func testL10nBundleLookupAndFallback() throws {
        let (root, bundle) = try Self.makeTempLprojBundle(
            enStrings: [
                "greeting": "Hello",
                "items.count": "%lld items",
            ],
            zhStrings: [
                "greeting": "你好",
                "items.count": "%lld 条",
            ]
        )
        defer { try? FileManager.default.removeItem(at: root) }

        #expect(HolmKitL10n.string("greeting", defaultValue: "Fallback", language: .en, bundle: bundle) == "Hello")
        #expect(HolmKitL10n.string("greeting", defaultValue: "Fallback", language: .zhHans, bundle: bundle) == "你好")
        #expect(HolmKitL10n.string("greeting", defaultValue: "Fallback", language: .system, bundle: bundle, preferredLanguages: ["zh-Hans-CN"]) == "你好")
        #expect(HolmKitL10n.format("items.count", defaultValue: "%lld fallback", language: .en, bundle: bundle, Int64(3)) == "3 items")
        #expect(HolmKitL10n.format("items.count", defaultValue: "%lld fallback", language: .zhHans, bundle: bundle, Int64(3)) == "3 条")

        // Missing key falls back to defaultValue cleanly instead of leaking raw key.
        #expect(HolmKitL10n.string("missing.key", defaultValue: "Safe English Fallback", language: .en, bundle: bundle) == "Safe English Fallback")
        #expect(HolmAppL10n.string("missing.app.key", defaultValue: "App Fallback", language: .en, bundle: bundle) == "App Fallback")
        #expect(HolmAppL10n.string("greeting", defaultValue: "App Fallback", language: .zhHans, bundle: bundle) == "你好")

        // Empty bundle simulating SwiftPM HolmMacApp (exclude: ["Resources"]).
        let emptyRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-empty-\(UUID().uuidString).bundle", isDirectory: true)
        try FileManager.default.createDirectory(at: emptyRoot, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: emptyRoot) }
        let emptyBundle = try #require(Bundle(url: emptyRoot))

        #expect(HolmAppL10n.string("hub.title", defaultValue: "Holm Islands", language: .en, bundle: emptyBundle) == "Holm Islands")
        #expect(HolmAppL10n.format("hub.record_count", defaultValue: "%lld records", language: .zhHans, bundle: emptyBundle, Int64(5)) == "5 records")
        #expect(HolmKitL10n.pick(en: "English", zhHans: "中文", language: .en) == "English")
        #expect(HolmKitL10n.pick(en: "English", zhHans: "中文", language: .zhHans) == "中文")
    }

    // MARK: - SeedLocalizationOverlay

    @Test("SeedLocalizationOverlay translates built-in seed summaries and preserves custom edits")
    func testSeedSummaryLocalizationAndPassthrough() {
        let ledger = IslandSummary(
            islandId: "daily_ledger",
            name: "极简日常记账",
            icon: "yensign.circle.fill",
            accent: "emerald",
            headRevId: "rev_1",
            schemaRev: 1,
            recordCount: 4,
            updatedAtMs: 100,
            description: "按月翻页收支统计、关键字实时检索与分类占比可视化"
        )

        let en = SeedLocalizationOverlay.localizedSummary(ledger, language: .en)
        #expect(en.islandId == "daily_ledger")
        #expect(en.name == "Daily Ledger")
        #expect(en.description == "Monthly income & expense tracking, live search, and category breakdown")
        #expect(en.headRevId == "rev_1")
        #expect(en.recordCount == 4)

        let zh = SeedLocalizationOverlay.localizedSummary(ledger, language: .zhHans)
        #expect(zh == ledger)

        // User-renamed seed island preserves custom name verbatim.
        let renamed = IslandSummary(
            islandId: "daily_ledger",
            name: "我的家庭账本",
            icon: "yensign.circle.fill",
            accent: "emerald",
            headRevId: "rev_2",
            schemaRev: 2,
            recordCount: 4,
            updatedAtMs: 200,
            description: "自定义描述"
        )
        let renamedEn = SeedLocalizationOverlay.localizedSummary(renamed, language: .en)
        #expect(renamedEn.name == "我的家庭账本")
        #expect(renamedEn.description == "自定义描述")

        // Non-seed island is never touched.
        let custom = IslandSummary(
            islandId: "reading_notes",
            name: "极简日常记账",
            icon: "book",
            accent: "blue",
            headRevId: "rev_1",
            schemaRev: 1,
            recordCount: 1,
            updatedAtMs: 100,
            description: "个人读书记录"
        )
        #expect(SeedLocalizationOverlay.localizedSummary(custom, language: .en) == custom)
    }

    @Test("SeedLocalizationOverlay maps canonical enums and runtime interpolated templates")
    func testSeedEnumsAndRuntimeTemplates() {
        // Canonical daily_ledger categories
        let expectedCategories: [(String, String)] = [
            ("餐饮", "Dining"),
            ("交通", "Transport"),
            ("居住", "Housing"),
            ("购物", "Shopping"),
            ("娱乐", "Entertainment"),
            ("薪资", "Salary"),
            ("其他", "Other"),
        ]
        for (canonical, english) in expectedCategories {
            #expect(SeedLocalizationOverlay.localizedEnumDisplayValue(canonical, islandId: "daily_ledger", language: .en) == english)
            #expect(SeedLocalizationOverlay.localizedEnumDisplayValue(canonical, islandId: "daily_ledger", language: .zhHans) == canonical)
        }
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("expense", islandId: "daily_ledger", language: .en) == "Expense")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("income", islandId: "daily_ledger", language: .en) == "Income")
        // N4: canonical English kind tokens must localize to Chinese 支出/收入,
        // never leak `expense`/`income` in the picker or row badge.
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("expense", islandId: "daily_ledger", language: .zhHans) == "支出")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("income", islandId: "daily_ledger", language: .zhHans) == "收入")
        // Unknown kind tokens still pass through unchanged.
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("transfer", islandId: "daily_ledger", language: .zhHans) == "transfer")
        // Item 129 / R4-F03: non-built-in (AI-created) islands now show the generic zh enum label in zh-Hans
        // (display only); English keeps the canonical token.
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("expense", islandId: "reading_notes", language: .zhHans) == "支出")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("expense", islandId: "reading_notes", language: .en) == "expense")

        // Caffeine templates
        #expect(SeedLocalizationOverlay.mapText("建议上限 400 mg · 2 杯", islandId: "caffeine_tracker", language: .en) == "Limit 400 mg · 2 cups")
        #expect(SeedLocalizationOverlay.mapText("建议上限 400 mg · 1 杯", islandId: "caffeine_tracker", language: .en) == "Limit 400 mg · 1 cup")

        // Daily ledger templates
        #expect(SeedLocalizationOverlay.mapText("共 12 笔支出", islandId: "daily_ledger", language: .en) == "12 expenses")
        #expect(SeedLocalizationOverlay.mapText("共 1 笔支出", islandId: "daily_ledger", language: .en) == "1 expense")
        #expect(SeedLocalizationOverlay.mapText("3 笔 · 占比 42.5%", islandId: "daily_ledger", language: .en) == "3 tx · 42.5%")
        #expect(SeedLocalizationOverlay.mapText("餐饮 · 午饭", islandId: "daily_ledger", language: .en) == "Dining · 午饭")
        #expect(SeedLocalizationOverlay.mapText("居住 · ", islandId: "daily_ledger", language: .en) == "Housing")

        // Habit pulse templates
        #expect(SeedLocalizationOverlay.mapText("当前目标：力量训练", islandId: "habit_pulse", language: .en) == "Current goal: Strength Training")
        #expect(SeedLocalizationOverlay.mapText("当前目标：阅读", islandId: "habit_pulse", language: .en) == "Current goal: 阅读")
        #expect(SeedLocalizationOverlay.mapText("还没有「晨跑 5km」打卡记录", islandId: "habit_pulse", language: .en) == "No check-ins for “Morning Run 5km” yet")
        #expect(SeedLocalizationOverlay.mapText("保持节奏，今日已打卡 1 次", islandId: "habit_pulse", language: .en) == "Keep it up · 1 check-in today")
        #expect(SeedLocalizationOverlay.mapText("保持节奏，今日已打卡 3 次", islandId: "habit_pulse", language: .en) == "Keep it up · 3 check-ins today")
        #expect(SeedLocalizationOverlay.mapText("累计投入 90 分钟", islandId: "habit_pulse", language: .en) == "90 min logged")
        #expect(SeedLocalizationOverlay.mapText("30 分钟", islandId: "habit_pulse", language: .en) == "30 min")
        #expect(SeedLocalizationOverlay.mapText("1 天", islandId: "habit_pulse", language: .en) == "1 day")
        #expect(SeedLocalizationOverlay.mapText("5 天", islandId: "habit_pulse", language: .en) == "5 days")
        #expect(SeedLocalizationOverlay.mapText("5天", islandId: "habit_pulse", language: .en) == "5d")
        #expect(SeedLocalizationOverlay.mapText("1 次", islandId: "habit_pulse", language: .en) == "1 check-in")
        #expect(SeedLocalizationOverlay.mapText("12 次", islandId: "habit_pulse", language: .en) == "12 check-ins")

        // Unmatched user text passes through unchanged.
        #expect(SeedLocalizationOverlay.mapText("手冲耶加雪菲", islandId: "caffeine_tracker", language: .en) == "手冲耶加雪菲")
        #expect(SeedLocalizationOverlay.mapText("当前目标：力量训练", islandId: "habit_pulse", language: .zhHans) == "当前目标：力量训练")
    }

    @Test("SeedLocalizationOverlay reverse-maps English search keywords to canonical Chinese enums")
    func testReverseSearchMapping() {
        // Exact & case-insensitive matches
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "Dining", language: .en) == "餐饮")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "  dining  ", language: .en) == "餐饮")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "DIN", language: .en) == "餐饮")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "food", language: .en) == "餐饮")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "trans", language: .en) == "交通")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "rent", language: .en) == "居住")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "Shopping", language: .en) == "购物")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "entertainment", language: .en) == "娱乐")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "salary", language: .en) == "薪资")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "other", language: .en) == "其他")

        // Habit pulse reverse search
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "habit_pulse", rawQuery: "strength", language: .en) == "力量训练")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "habit_pulse", rawQuery: "yoga", language: .en) == "拉伸冥想")

        // Non-matching, too-short, zh-Hans, and non-seed queries pass through verbatim.
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "Netflix", language: .en) == "Netflix")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "di", language: .en) == "di")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "餐饮", language: .en) == "餐饮")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "Dining", language: .zhHans) == "Dining")
        #expect(SeedLocalizationOverlay.mapSearchQueryForSeed(islandId: "custom_island", rawQuery: "Dining", language: .en) == "Dining")
    }

    @Test("localizedArena translates display labels without mutating canonical keys or action params")
    func testNonDestructiveLocalizedArena() {
        let action = ActionInvocation(
            actionId: "select_habit",
            args: ["habit": .text("力量训练")],
            confirm: ConfirmSpec(
                title: "确认删除这笔账单？",
                message: "删除后本月汇总与分类占比将重新计算。",
                confirmLabel: "删除",
                cancelLabel: "取消",
                isDestructive: true
            )
        )
        let arena = ResolvedArena(
            snapshotSeq: 7,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "ledger_home_page",
                    renderId: "r_root",
                    kind: .page(PageProps(title: "极简日常记账", subtitle: "2026-12")),
                    childrenIndices: [1, 2, 3, 4, 5]
                ),
                FlatResolvedNode(
                    irNodeId: "seg_cat",
                    renderId: "r_seg",
                    kind: .segmentedControl(SegmentedControlProps(
                        stateKey: "category",
                        label: "分类",
                        currentValue: "餐饮",
                        options: [
                            SegmentedOption(value: "餐饮", label: "餐饮"),
                            SegmentedOption(value: "居住", label: "居住"),
                        ]
                    ))
                ),
                FlatResolvedNode(
                    irNodeId: "search_1",
                    renderId: "r_search",
                    kind: .searchBar(SearchBarProps(
                        stateKey: "search",
                        placeholder: "搜索消费项目、分类或备注",
                        currentValue: "餐饮"
                    ))
                ),
                FlatResolvedNode(
                    irNodeId: "row_1",
                    renderId: "r_row",
                    kind: .recordRow(RecordRowProps(
                        recordKey: "rec_abc",
                        title: "餐饮",
                        subtitle: "3 笔 · 占比 42.5%",
                        trailing: "¥120",
                        badge: "expense",
                        onTapAction: action
                    ))
                ),
                FlatResolvedNode(
                    irNodeId: "form_1",
                    renderId: "r_form",
                    kind: .form(FormProps(
                        entity: "transaction",
                        mode: .create,
                        submitActionId: "create_tx",
                        submitLabel: "保存账单",
                        initialValues: ["category": .text("餐饮")],
                        fieldDefaults: ["category": .text("餐饮")]
                    ))
                ),
                FlatResolvedNode(
                    irNodeId: "field_cat",
                    renderId: "r_field_cat",
                    kind: .fieldInput(FieldInputProps(
                        field: "category",
                        label: "分类",
                        fieldType: .enumOptions([
                            EnumOption(value: "餐饮", label: "餐饮"),
                            EnumOption(value: "交通", label: "交通"),
                        ]),
                        required: true,
                        defaultValue: .text("餐饮")
                    ))
                ),
            ]
        )

        let localized = SeedLocalizationOverlay.localizedArena(arena, islandId: "daily_ledger", language: .en)
        #expect(localized.nodes.count == arena.nodes.count)

        if case let .page(p) = localized.nodes[0].kind {
            #expect(p.title == "Daily Ledger")
            #expect(p.subtitle == "2026-12")
        } else {
            Issue.record("Expected page node")
        }

        if case let .segmentedControl(seg) = localized.nodes[1].kind {
            #expect(seg.label == "Category")
            #expect(seg.currentValue == "餐饮") // canonical untouched
            #expect(seg.options.map { $0.value } == ["餐饮", "居住"]) // canonical untouched
            #expect(seg.options.map { $0.label } == ["Dining", "Housing"]) // display localized
        } else {
            Issue.record("Expected segmentedControl node")
        }

        if case let .searchBar(bar) = localized.nodes[2].kind {
            #expect(bar.placeholder == "Search items, categories, or notes")
            #expect(bar.currentValue == "餐饮") // canonical query untouched
        } else {
            Issue.record("Expected searchBar node")
        }

        if case let .recordRow(row) = localized.nodes[3].kind {
            #expect(row.recordKey == "rec_abc")
            #expect(row.title == "Dining")
            #expect(row.subtitle == "3 tx · 42.5%")
            #expect(row.badge == "Expense")
            #expect(row.onTapAction?.actionId == "select_habit")
            #expect(row.onTapAction?.args == action.args) // canonical args untouched
            #expect(row.onTapAction?.confirm?.title == "Delete this transaction?")
            #expect(row.onTapAction?.confirm?.confirmLabel == "Delete")
            #expect(row.onTapAction?.confirm?.cancelLabel == "Cancel")
        } else {
            Issue.record("Expected recordRow node")
        }

        if case let .form(form) = localized.nodes[4].kind {
            #expect(form.entity == "transaction")
            #expect(form.submitActionId == "create_tx")
            #expect(form.submitLabel == "Save Transaction")
            #expect(form.initialValues["category"] == .text("餐饮")) // canonical untouched
            #expect(form.fieldDefaults["category"] == .text("餐饮")) // canonical untouched
        } else {
            Issue.record("Expected form node")
        }

        if case let .fieldInput(field) = localized.nodes[5].kind {
            #expect(field.label == "Category")
            #expect(field.defaultValue == .text("餐饮")) // canonical untouched
            if case let .enumOptions(opts) = field.fieldType {
                #expect(opts.map { $0.value } == ["餐饮", "交通"]) // canonical untouched
                #expect(opts.map { $0.label } == ["Dining", "Transport"]) // display localized
            } else {
                Issue.record("Expected enumOptions fieldType")
            }
        } else {
            Issue.record("Expected fieldInput node")
        }

        let snapshot = MenuBarSnapshot(
            islandId: "habit_pulse",
            islandName: "习惯与健身打卡",
            accent: "indigo",
            sfSymbol: "figure.run",
            pillIcon: "🔥",
            pillText: "5天",
            arena: ResolvedArena(snapshotSeq: 1, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [])
        )
        let locSnap = SeedLocalizationOverlay.localizedMenuBarSnapshot(snapshot, language: .en)
        #expect(locSnap.islandId == "habit_pulse")
        #expect(locSnap.islandName == "Habit Pulse")
        #expect(locSnap.pillText == "5d")
    }

    // MARK: - Bundled Seeds & String Catalogs

    @Test("All bundled seeds load cleanly via HolmSeedLoader")
    func testBundledSeedsLoadCleanly() throws {
        let jsons = try HolmSeedLoader.loadAllSeedJsons()
        #expect(jsons.count == 3)
        for json in jsons {
            let data = try #require(json.data(using: .utf8))
            let obj = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
            let meta = try #require(obj["meta"] as? [String: Any])
            let islandId = try #require(meta["island_id"] as? String)
            #expect(SeedLocalizationOverlay.isBuiltInSeed(islandId))
        }
    }

    @Test("String Catalog JSON files are well-formed and complete for en and zh-Hans")
    func testStringCatalogFilesValid() throws {
        let repoRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent() // HolmKitTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // HolmKit
            .deletingLastPathComponent() // apple
            .deletingLastPathComponent() // repo root

        let catalogRelativePaths = [
            "apple/HolmKit/Sources/HolmKit/Resources/Localizable.xcstrings",
            "apple/HolmApp/Resources/Localizable.xcstrings",
            "apple/HolmApp/Resources/InfoPlist.xcstrings",
        ]

        for rel in catalogRelativePaths {
            let url = repoRoot.appendingPathComponent(rel)
            let data = try Data(contentsOf: url)
            let root = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
            #expect(root["sourceLanguage"] as? String == "en")
            #expect(root["version"] as? String == "1.0")
            let strings = try #require(root["strings"] as? [String: [String: Any]])
            #expect(!strings.isEmpty)

            for (key, entry) in strings {
                let locs = try #require(entry["localizations"] as? [String: [String: Any]], "Missing localizations for \(key)")
                for locale in ["en", "zh-Hans"] {
                    let loc = try #require(locs[locale], "Missing \(locale) for \(key)")
                    let unit = try #require(loc["stringUnit"] as? [String: Any], "Missing stringUnit for \(key)/\(locale)")
                    let value = try #require(unit["value"] as? String, "Missing value for \(key)/\(locale)")
                    #expect(!value.isEmpty, "Empty value for \(key)/\(locale)")
                }
            }
        }
    }
}
