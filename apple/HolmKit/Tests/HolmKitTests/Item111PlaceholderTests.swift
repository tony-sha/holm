import Foundation
import Testing
@testable import HolmKit

/// Item111 F-COPY-01 regression coverage: the 个人说明书 (personal manual)
/// island must get a handbook-themed placeholder and must NOT fall into the
/// reading branch whose example is `今晚读了 40 页`.
@Suite("Item111 talk placeholder manual branch")
struct Item111PlaceholderTests {
    @Test("personal manual name uses handbook copy in Chinese")
    func personalManualChinese() {
        let sample = AgentTalkPlaceholder.sample(islandName: "个人说明书", isEnglish: false)
        #expect(sample.contains("读了 40 页") == false)
        #expect(sample.contains("结论") || sample.contains("协作方式"))
    }

    @Test("personal manual name uses handbook copy in English")
    func personalManualEnglish() {
        let sample = AgentTalkPlaceholder.sample(islandName: "Personal Handbook", isEnglish: true)
        #expect(sample.contains("Read 40 pages") == false)
        #expect(sample.lowercased().contains("conclusions") || sample.lowercased().contains("how i work"))
    }

    @Test("manual/guidebook synonyms all resolve to the manual branch")
    func manualSynonyms() {
        for name in ["使用手册", "协作指南", "My Handbook", "Team Guidebook", "manual"] {
            let zh = AgentTalkPlaceholder.sample(islandName: name, isEnglish: false)
            #expect(zh.contains("读了 40 页") == false)
            let en = AgentTalkPlaceholder.sample(islandName: name, isEnglish: true)
            #expect(en.contains("Read 40 pages") == false)
        }
    }

    @Test("genuine reading island still uses the reading branch")
    func readingIslandStillReading() {
        let zh = AgentTalkPlaceholder.sample(islandName: "今晚读书打卡", isEnglish: false)
        #expect(zh.contains("读了 40 页"))
        let en = AgentTalkPlaceholder.sample(islandName: "Reading Log", isEnglish: true)
        #expect(en.contains("Read 40 pages"))
    }

    @Test("manual branch has priority over expense/reading when names overlap")
    func manualPriority() {
        // A handbook that also contains 书 must win over the reading branch.
        let sample = AgentTalkPlaceholder.sample(islandName: "个人说明书手册", isEnglish: false)
        #expect(sample.contains("读了 40 页") == false)
        #expect(sample.contains("结论"))
    }
}
