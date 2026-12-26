import Foundation
import Testing
@testable import HolmKit

/// Item111 I-HISTORY-COPY-01 regression coverage for the display-only revision
/// summary / epoch mapper. Stored history is never rewritten; only the copy
/// shown in Time Machine is mapped.
@Suite("Item111 revision history copy mapping")
struct Item111HistoryCopyTests {
    // MARK: - Raw source tags

    @Test("agent_loop maps to assistant-created copy in both languages")
    func agentLoopMapping() {
        #expect(RevisionHistoryCopy.summary("agent_loop", isEnglish: false) == "AI 助手创建")
        #expect(RevisionHistoryCopy.summary("agent_loop", isEnglish: true) == "Created by the assistant")
        #expect(RevisionHistoryCopy.summary(" AGENT_LOOP ", isEnglish: false) == "AI 助手创建")
    }

    @Test("init/seed tags map to safe initial copy")
    func initSeedMapping() {
        #expect(RevisionHistoryCopy.summary("init", isEnglish: false) == "初始版本")
        #expect(RevisionHistoryCopy.summary("seed", isEnglish: false) == "内置种子版本")
        #expect(RevisionHistoryCopy.summary("init", isEnglish: true) == "Initial version")
    }

    // MARK: - Rollback producer

    @Test("Rollback to ULID summary maps without leaking the ULID or nested raw text")
    func rollbackMappingHidesUlid() {
        let raw = "Rollback to 01J8Z3K7M2P9Q4R6T8V0WXY1AB (切换为双列布局)"
        let zh = RevisionHistoryCopy.summary(raw, isEnglish: false)
        let en = RevisionHistoryCopy.summary(raw, isEnglish: true)
        #expect(zh == "已回滚至历史版本")
        #expect(en == "Rolled back to an earlier version")
        #expect(zh.contains("01J8Z3K7M2P9Q4R6T8V0WXY1AB") == false)
        #expect(en.contains("Rollback to") == false)
    }

    // MARK: - Theme ids

    @Test("raw cyber_telemetry theme sentence maps to localized theme name")
    func themeIdMapping() {
        let raw = "更新主题为 cyber_telemetry"
        #expect(RevisionHistoryCopy.summary(raw, isEnglish: false) == "更新主题为「暗夜遥测」")
        #expect(RevisionHistoryCopy.summary(raw, isEnglish: true) == "Switched theme to “Cyber Telemetry”")
    }

    @Test("every known theme id localizes inside the theme sentence")
    func allThemeIdsMapped() {
        for style in HolmThemeStyle.allCases {
            let zh = RevisionHistoryCopy.summary("更新主题为 \(style.rawValue)", isEnglish: false)
            #expect(zh.contains(style.chineseName))
            #expect(zh.contains(style.rawValue) == false)

            let en = RevisionHistoryCopy.summary("更新主题为 \(style.rawValue)", isEnglish: true)
            #expect(en.contains(style.englishName))
            #expect(en.contains(style.rawValue) == false)
        }
    }

    @Test("unknown theme token does not leak and gets safe copy")
    func unknownThemeTokenSafe() {
        let zh = RevisionHistoryCopy.summary("更新主题为 future_quantum_theme", isEnglish: false)
        #expect(zh == "更新主题")
        #expect(zh.contains("future_quantum_theme") == false)
    }

    // MARK: - Safe fallback

    @Test("empty and nil summaries use generic update copy")
    func emptySummaryFallback() {
        #expect(RevisionHistoryCopy.summary(nil, isEnglish: false) == "版本更新")
        #expect(RevisionHistoryCopy.summary("   ", isEnglish: true) == "Version update")
    }

    @Test("unknown snake_case engineering tokens collapse to generic copy")
    func unknownSnakeTokenFallback() {
        #expect(RevisionHistoryCopy.summary("set_grid_columns_v2", isEnglish: false) == "版本更新")
        #expect(RevisionHistoryCopy.summary("some_internal_action", isEnglish: true) == "Version update")
    }

    @Test("bare ULID collapses to generic copy")
    func bareUlidFallback() {
        let ulid = "01J8Z3K7M2P9Q4R6T8V0WXY1AB"
        #expect(RevisionHistoryCopy.summary(ulid, isEnglish: false) == "版本更新")
    }

    // MARK: - Natural copy preserved

    @Test("natural Chinese summaries are preserved")
    func naturalChinesePreserved() {
        let raw = "将标题重命名为「我的说明书」"
        #expect(RevisionHistoryCopy.summary(raw, isEnglish: false) == raw)
        #expect(RevisionHistoryCopy.summary("切换为双列布局", isEnglish: false) == "切换为双列布局")
        #expect(RevisionHistoryCopy.summary("恢复默认布局", isEnglish: false) == "恢复默认布局")
    }

    @Test("known theme id embedded in natural Chinese is localized but sentence kept")
    func embeddedThemeIdLocalized() {
        let out = RevisionHistoryCopy.summary("已切换视觉风格 cyber_telemetry", isEnglish: false)
        #expect(out == "已切换视觉风格 暗夜遥测")
    }

    // MARK: - Timestamps / epoch

    @Test("zero and negative epochs classify as built-in and never render 1970")
    func invalidEpochSafeLabel() {
        #expect(RevisionHistoryCopy.timestampKind(createdAtMs: 0) == .builtIn)
        #expect(RevisionHistoryCopy.timestampKind(createdAtMs: -1) == .builtIn)
        #expect(RevisionHistoryCopy.timestampText(createdAtMs: 0, isEnglish: false) == "内置版本")
        #expect(RevisionHistoryCopy.timestampText(createdAtMs: -42, isEnglish: true) == "Built-in version")
    }

    @Test("positive epoch classifies valid and renders a post-1970 date")
    func validEpochFormatted() {
        // 2023-11-14T22:13:20Z in epoch millis.
        let ms: Int64 = 1_700_000_000_000
        #expect(RevisionHistoryCopy.timestampKind(createdAtMs: ms) == .valid)
        let text = RevisionHistoryCopy.timestampText(createdAtMs: ms, isEnglish: false)
        #expect(text.contains("1970") == false)
        #expect(text.isEmpty == false)
    }

    // MARK: - Rollback action / accessibility

    @Test("rollback action label carries schema revision")
    func rollbackActionLabel() {
        #expect(RevisionHistoryCopy.rollbackActionLabel(schemaRev: 7, isEnglish: false) == "回滚至 v7")
        #expect(RevisionHistoryCopy.rollbackActionLabel(schemaRev: 7, isEnglish: true) == "Roll back to v7")
    }

    @Test("accessibility label uses mapped summary and hides raw tokens")
    func accessibilityLabelMapped() {
        let label = RevisionHistoryCopy.rollbackAccessibilityLabel(
            summary: "Rollback to 01J8Z3K7M2P9Q4R6T8V0WXY1AB (x)",
            schemaRev: 3,
            isEnglish: false
        )
        #expect(label == "回滚到版本 v3：已回滚至历史版本")
        #expect(label.contains("01J8Z3K7M2P9Q4R6T8V0WXY1AB") == false)
    }
}
