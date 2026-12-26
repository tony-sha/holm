import Foundation
import XCTest

@testable import HolmKit

/// Deterministic coverage for the agent tool → user-readable progress mapping.
///
/// The table test enumerates EVERY tool the agent can actually call (the Rust
/// `AGENT_TOOL_CATALOG` drift-guarded below + client-side `web_search`) across
/// all four lifecycle phases and both locales, plus object-aware copy,
/// unknown-tool fallback, error preservation and VoiceOver labels.
final class AgentToolSemanticsTests: XCTestCase {

    // MARK: - Full universe × phase × locale table

    func testEveryCallableToolHasCompleteSemanticCopy() {
        let tools = AgentToolSemantics.allToolNames
        XCTAssertEqual(tools.count, 28, "27 Rust catalog tools + client web_search")
        XCTAssertEqual(Set(tools).count, tools.count, "tool universe must not contain duplicates")

        let phases: [AgentToolStepPhase] = [.running, .succeeded, .failed, .cancelled]
        let locales = ["zh-Hans", "en"]

        for tool in tools {
            for locale in locales {
                let mains = phases.map { phase in
                    AgentToolSemantics.copy(
                        for: AgentToolSemanticSnapshot(toolName: tool, phase: phase, locale: locale)
                    ).main
                }

                for (phase, main) in zip(phases, mains) {
                    XCTAssertFalse(main.trimmingCharacters(in: .whitespaces).isEmpty,
                                   "\(tool)/\(phase)/\(locale) must have non-empty copy")
                    // The raw snake_case tool id must never be the primary text.
                    XCTAssertNotEqual(main, tool,
                                      "\(tool)/\(phase)/\(locale) must not be the raw tool name")
                    XCTAssertFalse(main.contains(tool),
                                   "\(tool)/\(phase)/\(locale) must not embed the raw tool id: \(main)")
                }

                // The four lifecycle states must read differently.
                XCTAssertNotEqual(mains[0], mains[1], "\(tool)/\(locale) running vs succeeded")
                XCTAssertNotEqual(mains[1], mains[2], "\(tool)/\(locale) succeeded vs failed")
                XCTAssertNotEqual(mains[2], mains[3], "\(tool)/\(locale) failed vs cancelled")

                // Chinese primary copy must never leak snake_case identifiers.
                if locale == "zh-Hans" {
                    for main in mains {
                        XCTAssertFalse(main.contains("_"),
                                       "zh copy for \(tool) leaked an underscore identifier: \(main)")
                    }
                }
            }

            // zh and en must actually differ (no accidental locale collapse).
            let zhRun = AgentToolSemantics.copy(
                for: AgentToolSemanticSnapshot(toolName: tool, phase: .running, locale: "zh-Hans")
            ).main
            let enRun = AgentToolSemantics.copy(
                for: AgentToolSemanticSnapshot(toolName: tool, phase: .running, locale: "en")
            ).main
            XCTAssertNotEqual(zhRun, enRun, "\(tool) running copy must be localized")
        }
    }

    // MARK: - Rust catalog drift guard

    func testSwiftMappingCoversExactlyTheRustToolCatalog() throws {
        let rustSource = try Self.readRustCatalogSource()
        let blockStart = rustSource.range(of: "pub const AGENT_TOOL_CATALOG")
        XCTAssertNotNil(blockStart, "AGENT_TOOL_CATALOG must exist in agent_tools.rs")
        let block = rustSource[blockStart!.lowerBound...]
        let blockEnd = block.range(of: "\n];") ?? block.endIndex..<block.endIndex
        let catalogBlock = String(block[..<blockEnd.lowerBound])

        let regex = try NSRegularExpression(pattern: #"name:\s*"([a-z_]+)""#)
        let matches = regex.matches(in: catalogBlock, range: NSRange(catalogBlock.startIndex..., in: catalogBlock))
        let rustNames = matches.compactMap { match -> String? in
            guard let range = Range(match.range(at: 1), in: catalogBlock) else { return nil }
            return String(catalogBlock[range])
        }

        XCTAssertEqual(rustNames.count, 27, "Rust catalog should enumerate 27 tools")
        XCTAssertEqual(Set(rustNames), Set(AgentToolSemantics.catalogToolNames),
                       "Swift semantics catalog drifted from Rust AGENT_TOOL_CATALOG")
        // Every Rust tool must also be in the full callable universe.
        for name in rustNames {
            XCTAssertTrue(AgentToolSemantics.allToolNames.contains(name),
                          "Rust tool \(name) has no semantics mapping entry")
        }
    }

    private static func readRustCatalogSource() throws -> String {
        // #filePath: .../<root>/apple/HolmKit/Tests/HolmKitTests/AgentToolSemanticsTests.swift
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<8 {
            let candidate = dir.appendingPathComponent("crates/holm-agent-bridge/src/agent_tools.rs")
            if FileManager.default.fileExists(atPath: candidate.path) {
                return try String(contentsOf: candidate, encoding: .utf8)
            }
            dir = dir.deletingLastPathComponent()
        }
        throw NSError(domain: "AgentToolSemanticsTests", code: 1,
                     userInfo: [NSLocalizedDescriptionKey: "agent_tools.rs not found from #filePath"])
    }

    // MARK: - Required headline semantics from the v100 complaint

    func testRequiredHeadlineCopyMatchesProductLanguage() {
        XCTAssertEqual(
            AgentToolSemantics.copy(for: .init(toolName: "get_island_schema", phase: .running)).main,
            "正在查看小岛结构…")
        XCTAssertEqual(
            AgentToolSemantics.copy(for: .init(toolName: "query_records", phase: .running)).main,
            "正在查看最近记录…")
        XCTAssertEqual(
            AgentToolSemantics.copy(for: .init(toolName: "aggregate_records", phase: .running)).main,
            "正在计算汇总…")
        XCTAssertEqual(
            AgentToolSemantics.copy(for: .init(toolName: "patch_island", phase: .running)).main,
            "正在生成修改预览…")
        XCTAssertEqual(
            AgentToolSemantics.copy(for: .init(toolName: "patch_island", phase: .succeeded)).main,
            "已生成修改预览")
    }

    func testObjectAwareIslandAndEntityCopy() {
        // Island name from active context fills the object slot.
        let schemaRun = AgentToolSemantics.copy(for: .init(
            toolName: "get_island_schema", phase: .running,
            argsJson: #"{"island_id":"daily_ledger"}"#,
            activeIslandId: "daily_ledger", activeIslandName: "极简日常记账"
        )).main
        XCTAssertEqual(schemaRun, "正在查看「极简日常记账」的结构…")

        let schemaOk = AgentToolSemantics.copy(for: .init(
            toolName: "get_island_schema", phase: .succeeded,
            resultJson: #"{"island_name":"咖啡因雷达"}"#
        )).main
        XCTAssertEqual(schemaOk, "已查看「咖啡因雷达」的结构")

        // Entity id is humanized with user language; raw snake_case never leaks.
        let queryRun = AgentToolSemantics.copy(for: .init(
            toolName: "query_records", phase: .running,
            argsJson: #"{"entity":"transaction"}"#
        )).main
        XCTAssertEqual(queryRun, "正在查看收支流水…")

        let queryEn = AgentToolSemantics.copy(for: .init(
            toolName: "query_records", phase: .running, locale: "en",
            argsJson: #"{"entity":"transaction"}"#
        )).main
        XCTAssertEqual(queryEn, "Looking through transactions…")

        // Result count enriches the success line; vocabulary already ends in 记录.
        let queryOk = AgentToolSemantics.copy(for: .init(
            toolName: "query_records", phase: .succeeded,
            argsJson: #"{"entity":"entry"}"#,
            resultJson: #"{"count":3}"#
        )).main
        XCTAssertEqual(queryOk, "已查看咖啡因记录（3 条）")

        // Island + entity compose without duplicated suffixes.
        let queryIslandEntity = AgentToolSemantics.copy(for: .init(
            toolName: "query_records", phase: .running,
            argsJson: #"{"island_id":"caffeine_tracker","entity":"entry"}"#,
            activeIslandId: "caffeine_tracker", activeIslandName: "咖啡因雷达"
        )).main
        XCTAssertEqual(queryIslandEntity, "正在查看「咖啡因雷达」的咖啡因记录…")
    }

    func testQueryRecordsCountFromArrayPayload() {
        let copy = AgentToolSemantics.copy(for: .init(
            toolName: "query_records", phase: .succeeded,
            resultJson: #"{"records":[{"id":"1"},{"id":"2"}]}"#
        ))
        XCTAssertEqual(copy.main, "已查看最近记录（2 条）")
    }

    func testTodoTitleAndReminderTitleAreEmbedded() {
        let created = AgentToolSemantics.copy(for: .init(
            toolName: "create_todo", phase: .running,
            argsJson: #"{"title":"给妈妈回电话"}"#
        )).main
        XCTAssertEqual(created, "正在添加待办「给妈妈回电话」…")

        let done = AgentToolSemantics.copy(for: .init(
            toolName: "create_todo", phase: .succeeded,
            argsJson: #"{"title":"给妈妈回电话"}"#
        )).main
        XCTAssertEqual(done, "已添加待办「给妈妈回电话」")
    }

    func testAggregateAndPreviewWithIslandObject() {
        let agg = AgentToolSemantics.copy(for: .init(
            toolName: "aggregate_records", phase: .running,
            activeIslandName: "极简日常记账"
        )).main
        XCTAssertEqual(agg, "正在计算「极简日常记账」的汇总…")

        let preview = AgentToolSemantics.copy(for: .init(
            toolName: "patch_island", phase: .succeeded,
            activeIslandName: "咖啡因雷达"
        )).main
        XCTAssertEqual(preview, "已生成「咖啡因雷达」的修改预览")
    }

    // MARK: - Web search privacy + object copy

    func testWebSearchUsesSanitizedQueryAndKeepsLegacyEmptyCopy() {
        let withQuery = AgentToolSemantics.copy(for: .init(
            toolName: "web_search", phase: .running,
            argsJson: #"{"query":"霸王茶姬 伯牙绝弦 咖啡因 user@private.com","max_results":3}"#
        )).main
        XCTAssertEqual(withQuery, "正在联网搜索「霸王茶姬 伯牙绝弦 咖啡因」…")
        XCTAssertFalse(withQuery.contains("user@private.com"))

        let empty = AgentToolSemantics.copy(for: .init(
            toolName: "web_search", phase: .running
        )).main
        XCTAssertEqual(empty, "正在联网查一下…")

        let en = AgentToolSemantics.copy(for: .init(
            toolName: "web_search", phase: .running, locale: "en",
            argsJson: #"{"query":"caffeine limit"}"#
        )).main
        XCTAssertEqual(en, "Searching the web for \"caffeine limit\"…")
    }

    // MARK: - Unknown / future tools safe fallback

    func testUnknownToolUsesSafeSemanticFallbackInAllPhases() {
        let expected: [(AgentToolStepPhase, String, String)] = [
            (.running, "正在处理…", "Working on it…"),
            (.succeeded, "已完成", "Done"),
            (.failed, "这一步没有完成", "That step didn't finish"),
            (.cancelled, "这一步已取消", "Step cancelled"),
        ]
        for (phase, zh, en) in expected {
            let zhCopy = AgentToolSemantics.copy(for: .init(
                toolName: "future_mystery_tool_v9", phase: phase, locale: "zh-Hans"))
            XCTAssertEqual(zhCopy.main, zh)
            let enCopy = AgentToolSemantics.copy(for: .init(
                toolName: "future_mystery_tool_v9", phase: phase, locale: "en"))
            XCTAssertEqual(enCopy.main, en)
        }
    }

    func testLegacyPinWidgetAliasNormalizes() {
        let legacy = AgentToolSemantics.copy(for: .init(
            toolName: "pin_mini_widget", phase: .running
        )).main
        let canonical = AgentToolSemantics.copy(for: .init(
            toolName: "prepare_pin_mini_widget", phase: .running
        )).main
        XCTAssertEqual(legacy, canonical)
        XCTAssertEqual(legacy, "正在准备首页卡片预览…")
    }

    // MARK: - Errors and amount clarification

    func testFailedStepPreservesErrorMessageInCopyAndAccessibility() {
        let copy = AgentToolSemantics.copy(for: .init(
            toolName: "query_records", phase: .failed,
            argsJson: #"{"entity":"transaction"}"#,
            errorMessage: "数据库暂时不可用，请稍后再试"
        ))
        XCTAssertEqual(copy.main, "查看记录失败")
        XCTAssertEqual(copy.errorMessage, "数据库暂时不可用，请稍后再试")
        XCTAssertTrue(copy.accessibilityLabel.contains("数据库暂时不可用"))
        XCTAssertTrue(copy.accessibilityLabel.contains("错误"))
    }

    func testErrorFallsBackToResultPayloadErrorField() {
        let copy = AgentToolSemantics.copy(for: .init(
            toolName: "add_record", phase: .failed,
            resultJson: #"{"ok":false,"error":"写入失败：磁盘已满"}"#
        ))
        XCTAssertEqual(copy.errorMessage, "写入失败：磁盘已满")
    }

    func testAmountCodesUseClarificationCopyNotHardFailure() {
        for code in ["INVALID_AMOUNT", "AMOUNT_NOT_PROVIDED_IN_USER_INPUT"] {
            let zh = AgentToolSemantics.copy(for: .init(
                toolName: "add_record", phase: .failed, errorCode: code,
                errorMessage: "金额必须是大于 0 的有效数字"
            ))
            XCTAssertEqual(zh.main, "需要和你确认一下具体金额…")
            XCTAssertTrue(zh.accessibilityLabel.contains("待确认"))
            XCTAssertEqual(zh.errorMessage, "金额必须是大于 0 的有效数字")

            let en = AgentToolSemantics.copy(for: .init(
                toolName: "add_record", phase: .failed, locale: "en", errorCode: code
            ))
            XCTAssertEqual(en.main, "Checking the exact amount with you…")
        }
    }

    // MARK: - Params detail

    func testParamsDetailHumanizesArguments() {
        let detail = AgentToolSemantics.copy(for: .init(
            toolName: "query_records", phase: .running,
            argsJson: #"{"island_id":"daily_ledger","entity":"transaction","metric":"sum","limit":10}"#
        )).paramsDetail
        XCTAssertEqual(detail, "小岛 ID：daily_ledger  ·  实体：transaction  ·  指标：sum  ·  上限：10")

        let enDetail = AgentToolSemantics.copy(for: .init(
            toolName: "query_records", phase: .running, locale: "en",
            argsJson: #"{"island_id":"daily_ledger","entity":"transaction"}"#
        )).paramsDetail
        XCTAssertTrue(enDetail?.contains("island: daily_ledger") == true)
        XCTAssertTrue(enDetail?.contains("entity: transaction") == true)
    }

    // MARK: - VoiceOver labels

    func testStepItemAccessibilityLabelCombinesStateCopyAndError() {
        let running = AgentStepItem(
            id: "s1", toolName: "query_records", phase: .running,
            label: "正在查看最近记录…")
        XCTAssertEqual(running.accessibilityLabel(locale: "zh-Hans"), "进行中。正在查看最近记录…")
        let runningEn = AgentStepItem(
            id: "s1", toolName: "query_records", phase: .running,
            label: "Looking through recent records…")
        XCTAssertEqual(runningEn.accessibilityLabel(locale: "en"), "In progress. Looking through recent records…")

        let failed = AgentStepItem(
            id: "s2", toolName: "query_records", phase: .failed,
            label: "查看记录失败", errorMessage: "网络超时")
        let label = failed.accessibilityLabel(locale: "zh-Hans")
        XCTAssertTrue(label.contains("失败"))
        XCTAssertTrue(label.contains("查看记录失败"))
        XCTAssertTrue(label.contains("网络超时"))

        let cancelled = AgentStepItem(
            id: "s3", toolName: "patch_island", phase: .cancelled,
            label: "已取消生成修改预览")
        XCTAssertTrue(cancelled.accessibilityLabel(locale: "zh-Hans").hasPrefix("已取消。"))
    }

    // MARK: - Entity vocabulary

    func testHumanizeEntityVocabularyAndUnknownFallback() {
        XCTAssertEqual(AgentToolSemantics.humanizeEntity("transaction", isEn: false), "收支流水")
        XCTAssertEqual(AgentToolSemantics.humanizeEntity("entry", isEn: false), "咖啡因记录")
        XCTAssertEqual(AgentToolSemantics.humanizeEntity("transaction", isEn: true), "transactions")
        // Unknown Chinese entity ids are not guessed in zh (avoid raw snake_case leak).
        XCTAssertNil(AgentToolSemantics.humanizeEntity("some_future_entity", isEn: false))
        // English gets a safe humanized form.
        XCTAssertEqual(AgentToolSemantics.humanizeEntity("some_future_entity", isEn: true),
                       "Some Future Entity")
    }

    // MARK: - Compatibility facades stay truthful

    func testStatusCopyFacadesReturnSemanticCopy() {
        XCTAssertEqual(
            AgentStatusCopy.humanStatusLabel(for: "query_records", locale: "zh-Hans"),
            "正在查看最近记录…")
        XCTAssertEqual(
            AgentStatusCopy.humanStatusLabel(for: "aggregate_records", locale: "zh-Hans"),
            "正在计算汇总…")
        XCTAssertEqual(
            AgentStatusCopy.humanCompletionLabel(for: "patch_island", ok: true, locale: "zh-Hans"),
            "已生成修改预览")
        XCTAssertEqual(
            AgentStatusCopy.humanCompletionLabel(for: "mystery_tool", ok: false, locale: "zh-Hans"),
            "这一步没有完成")
    }
}
