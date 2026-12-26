import Foundation
import Testing

@testable import HolmKit

/// Item 77: the agent answer Markdown subset must (a) preserve line structure
/// and bullets and (b) render/strip `**` markers so no naked asterisk reaches
/// the user. These are fast pure-parser gates independent of the App harness.
@Suite("Agent answer Markdown parser (Item 77)")
struct AgentAnswerMarkdownTests {

    /// Returns the text of every run that carries the given presentation intent.
    private func runTexts(_ attr: AttributedString, intent: InlinePresentationIntent) -> [String] {
        attr.runs.compactMap { run in
            guard run.inlinePresentationIntent?.contains(intent) == true else { return nil }
            return String(attr.characters[run.range])
        }
    }

    @Test("keeps every newline instead of flattening paragraphs")
    func preservesNewlines() {
        let raw = "第一段\n第二段\n\n第四段"
        let text = AgentAnswerMarkdown.plainText(raw)
        #expect(text == raw)
        #expect(text.filter { $0 == "\n" }.count == 3)
    }

    @Test("converts leading -, * and + markers to bullet glyphs")
    func convertsBulletMarkers() {
        #expect(AgentAnswerMarkdown.plainText("- 一件事") == "• 一件事")
        #expect(AgentAnswerMarkdown.plainText("* 一件事") == "• 一件事")
        #expect(AgentAnswerMarkdown.plainText("+ 一件事") == "• 一件事")
        #expect(!AgentAnswerMarkdown.plainText("- 一件事").contains("-"))
    }

    @Test("renders **bold** as strongly emphasized and consumes the stars")
    func rendersBold() {
        let attr = AgentAnswerMarkdown.attributed("**咖啡因雷达**（6 条）")
        let plain = String(attr.characters)
        #expect(plain == "咖啡因雷达（6 条）")
        #expect(!plain.contains("*"))
        #expect(runTexts(attr, intent: .stronglyEmphasized) == ["咖啡因雷达"])
    }

    @Test("renders several bold spans across one long answer")
    func rendersMultipleBoldSpans() {
        let raw = "**甲** 说明\n- 条目\n\n**乙** 说明"
        let attr = AgentAnswerMarkdown.attributed(raw)
        let plain = String(attr.characters)
        #expect(!plain.contains("*"))
        #expect(runTexts(attr, intent: .stronglyEmphasized) == ["甲", "乙"])
    }

    @Test("renders single *italic* and consumes the markers")
    func rendersItalic() {
        let attr = AgentAnswerMarkdown.attributed("这是 *重点* 词")
        let plain = String(attr.characters)
        #expect(plain == "这是 重点 词")
        #expect(!plain.contains("*"))
        #expect(runTexts(attr, intent: .emphasized).contains("重点"))
    }

    @Test("unmatched or stray asterisks are never shown raw")
    func stripsUnmatchedAsterisks() {
        let cases = [
            "未闭合 **加粗",
            "单独的 * 星号",
            "***三重***",
            "a ** b ** c",
        ]
        for raw in cases {
            let plain = AgentAnswerMarkdown.plainText(raw)
            #expect(!plain.contains("*"), "raw asterisk leaked for \(raw): \(plain)")
        }
    }

    @Test("renders ATX headings as bold lines and consumes every hash")
    func rendersAtxHeadings() {
        let raw = "## 总览\n正文\n### 细节"
        let attr = AgentAnswerMarkdown.attributed(raw)
        let plain = String(attr.characters)
        #expect(plain == "总览\n正文\n细节")
        #expect(!plain.contains("#"))
        let boldTexts = runTexts(attr, intent: .stronglyEmphasized)
        #expect(boldTexts.contains("总览"))
        #expect(boldTexts.contains("细节"))
    }

    @Test("does not treat hash tokens without a following space as headings")
    func ignoresNonHeadingHashes() {
        let raw = "C# 与 #标签"
        let plain = AgentAnswerMarkdown.plainText(raw)
        #expect(plain == raw)
    }

    @Test("renders inline code literally and consumes every backtick")
    func rendersInlineCode() {
        let raw = "其中 8 条带标记（`验收测试·今日美式`、`验收测试·今日早餐`之类）"
        let attr = AgentAnswerMarkdown.attributed(raw)
        let plain = String(attr.characters)
        #expect(!plain.contains("`"))
        #expect(plain.contains("验收测试·今日美式"))
        #expect(plain.contains("验收测试·今日早餐"))
        let codeTexts = runTexts(attr, intent: .code)
        #expect(codeTexts.contains("验收测试·今日美式"))
        #expect(codeTexts.contains("验收测试·今日早餐"))
    }

    @Test("does not parse markup inside an inline code span")
    func keepsMarkupLiteralInsideCode() {
        let raw = "用 `**不是加粗**` 表示"
        let attr = AgentAnswerMarkdown.attributed(raw)
        let plain = String(attr.characters)
        #expect(plain == "用 **不是加粗** 表示")
        #expect(runTexts(attr, intent: .code) == ["**不是加粗**"])
    }

    @Test("consumes an unmatched backtick instead of leaking it")
    func stripsUnmatchedBacktick() {
        let plain = AgentAnswerMarkdown.plainText("a ` b")
        #expect(!plain.contains("`"))
        #expect(plain == "a  b")
    }

    @Test("normalizes CRLF before splitting lines")
    func normalizesCRLF() {
        let attr = AgentAnswerMarkdown.attributed("a\r\nb\r\nc")
        #expect(String(attr.characters) == "a\nb\nc")
    }

    @Test("synthetic replay sample has no markup and five bold headers")
    func syntheticAnswerSample() {
        let raw = """
        **极简日常记账（最近最活跃，8 条动态）**
        - 本周只记了 4 笔。
        **咖啡因雷达（6 条，动得最频繁）**
        - 示例拿铁 80mg。
        **习惯与健身打卡（3 条动态，内容偏少）**
        **个人说明书（2 条）**
        **其它 5 个小岛**：都还是空的。
        要不要我帮你清掉，只保留正式的记录？
        """
        let attr = AgentAnswerMarkdown.attributed(raw)
        let plain = String(attr.characters)
        #expect(!plain.contains("*"))
        #expect(plain.contains("要不要我帮你清掉，只保留正式的记录？"))
        #expect(runTexts(attr, intent: .stronglyEmphasized).count == 5)
    }
}
