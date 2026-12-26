import Foundation
import Testing
import UniformTypeIdentifiers
@testable import HolmKit

/// Item112 regression coverage for D-PICKER-01 (single-host importer state
/// machine + cancellation classification) and D-CSV-ENUM-01 / D-SCHEMA-MAP-01
/// (effective mapping coverage, explicit-ignore handling, rejected-row
/// summaries, and the never-weakened invalid-row commit gate).
@Suite("Item112 import picker and preflight hints")
struct Item112ImportPreflightTests {
    // MARK: - D-PICKER-01: single-host importer state machine

    @Test("Picker starts on the data-file host and is not presented")
    func pickerInitialState() {
        let state = DropImportPickerState()
        #expect(state.kind == .dataFile)
        #expect(state.isPresented == false)
        #expect(state.kind.forcedFolder == false)
        #expect(state.kind.contentTypes.contains(.commaSeparatedText))
        #expect(state.kind.contentTypes.contains(.json))
    }

    @Test("Folder host forces the folder content type")
    func folderHostContentType() {
        #expect(DropImportPickerState.Kind.notesFolder.forcedFolder)
        #expect(DropImportPickerState.Kind.notesFolder.contentTypes == [.folder])
    }

    @Test("present switches kind and raises presentation")
    func presentSwitchesKind() {
        var state = DropImportPickerState()
        state.present(.notesFolder)
        #expect(state.kind == .notesFolder)
        #expect(state.isPresented == true)

        state.present(.dataFile)
        // Re-entrant presentation while a panel is already up must not swap the
        // host kind out from under the in-flight panel.
        #expect(state.kind == .notesFolder)
        #expect(state.isPresented == true)
    }

    @Test("Kind survives dismissal so selection delivery still knows the host")
    func kindRetainedAfterDismissal() {
        // SwiftUI clears `isPresented` before delivering the selection
        // result; the kind must remain available to the handler.
        var state = DropImportPickerState(kind: .notesFolder, isPresented: true)
        state.isPresented = false
        #expect(state.kind == .notesFolder)

        state.present(.dataFile)
        #expect(state.kind == .dataFile)
        #expect(state.isPresented == true)
    }

    @Test("User cancellation is classified without touching other errors")
    func cancellationClassification() {
        #expect(ImportPickerPolicy.isUserCancellation(CocoaError(.userCancelled)))
        #expect(
            ImportPickerPolicy.isUserCancellation(
                NSError(domain: NSCocoaErrorDomain, code: NSUserCancelledError)
            )
        )
        #expect(!ImportPickerPolicy.isUserCancellation(CocoaError(.fileNoSuchFile)))
        #expect(!ImportPickerPolicy.isUserCancellation(NSError(domain: "app.holm.test", code: 7)))
    }

    // MARK: - D-SCHEMA-MAP-01: effective mapping coverage

    private func d02Result() -> BatchParseResult {
        // QA D02 subscriptions fixture: 9 source columns, only 3 auto-matched.
        BatchParseResult(
            detectedFormat: .csv,
            entity: "subscription",
            sourceColumns: [
                "订阅名称", "金额", "扣款日", "渠道", "备注1", "备注2", "备注3", "备注4", "备注5",
            ],
            columnMappings: [
                "订阅名称": "title",
                "金额": "amount",
                "扣款日": "occurred_at",
            ],
            rows: [
                BatchImportRowPreview(rowIndex: 1, valid: true, fields: [
                    "订阅名称": "Netflix", "金额": "25", "扣款日": "2026-12-01",
                ]),
                BatchImportRowPreview(rowIndex: 2, valid: true, fields: [
                    "订阅名称": "Spotify", "金额": "15", "扣款日": "2026-12-03",
                ]),
            ]
        )
    }

    @Test("D02-style 3/9 coverage lists all unmapped columns and demands confirmation")
    func lowCoverageListsUnmappedColumns() {
        let result = d02Result()
        let summary = BatchImportPreflight.summarize(
            result: result,
            columnOverrides: [:],
            selectedRowIndices: [1, 2]
        )

        #expect(summary.totalColumns == 9)
        #expect(summary.mappedColumnCount == 3)
        #expect(summary.unmappedColumns == ["渠道", "备注1", "备注2", "备注3", "备注4", "备注5"])
        #expect(summary.mappingCoverage == 3.0 / 9.0)
        #expect(summary.requiresMappingConfirmation)
        #expect(summary.selectedRowCount == 2)
        #expect(summary.selectedInvalidCount == 0)
    }

    @Test("Explicit ignore override counts as unmapped and is tracked separately")
    func explicitIgnoreCountsAsUnmapped() {
        let result = d02Result()
        let summary = BatchImportPreflight.summarize(
            result: result,
            columnOverrides: ["金额": ""],
            selectedRowIndices: []
        )

        #expect(summary.unmappedColumns.contains("金额"))
        #expect(summary.explicitlyIgnoredColumns == ["金额"])
        #expect(summary.mappedColumnCount == 2)
        #expect(summary.requiresMappingConfirmation)
        // Raw parse mapping still says 金额 mapped; the helper must not use
        // `result.unmappedColumns` directly.
        #expect(result.unmappedColumns.contains("金额") == false)
    }

    @Test("Remapping an auto-unmapped column raises coverage and clears confirmation")
    func overrideRemapRaisesCoverage() {
        let result = d02Result()
        let summary = BatchImportPreflight.summarize(
            result: result,
            columnOverrides: ["渠道": "channel"],
            selectedRowIndices: []
        )

        #expect(!summary.unmappedColumns.contains("渠道"))
        #expect(summary.mappedColumnCount == 4)
        #expect(summary.mappingCoverage == 4.0 / 9.0)
    }

    @Test("D03/D04-style shapes report their unmapped counts")
    func readingAndTaskBoardShapes() {
        let reading = BatchParseResult(
            detectedFormat: .csv,
            entity: "reading-list",
            sourceColumns: ["书名", "作者", "评分", "页数", "状态", "标签", "备注", "ISBN", "日期", "位置"],
            columnMappings: ["书名": "title", "作者": "author", "评分": "rating", "页数": "pages", "状态": "status"],
            rows: []
        )
        let readingSummary = BatchImportPreflight.summarize(result: reading)
        #expect(readingSummary.unmappedCount == 5)
        #expect(readingSummary.requiresMappingConfirmation)

        let board = BatchParseResult(
            detectedFormat: .csv,
            entity: "task-board",
            sourceColumns: ["任务", "负责人", "截止", "优先级", "状态", "标签", "备注"],
            columnMappings: ["任务": "title", "负责人": "owner", "截止": "due", "优先级": "priority"],
            rows: []
        )
        let boardSummary = BatchImportPreflight.summarize(result: board)
        #expect(boardSummary.unmappedCount == 3)
    }

    @Test("No columns means full coverage and no confirmation")
    func noColumnsIsFullCoverage() {
        let result = BatchParseResult(
            detectedFormat: .jsonArray,
            entity: "note",
            sourceColumns: [],
            columnMappings: [:],
            rows: []
        )
        let summary = BatchImportPreflight.summarize(result: result)
        #expect(summary.mappingCoverage == 1)
        #expect(summary.unmappedColumns.isEmpty)
        #expect(!summary.requiresMappingConfirmation)
    }

    // MARK: - D-CSV-ENUM-01: rejected row reasons

    @Test("Closed-enum rejections are grouped by row with field messages")
    func enumRejectionsGroupedByRow() {
        let result = BatchParseResult(
            detectedFormat: .csv,
            entity: "expense",
            sourceColumns: ["category", "amount"],
            columnMappings: ["category": "category", "amount": "amount"],
            rows: [
                BatchImportRowPreview(rowIndex: 1, valid: true, fields: [
                    "category": "餐饮", "amount": "32",
                ]),
                BatchImportRowPreview(
                    rowIndex: 2,
                    valid: false,
                    fields: ["category": "学习成长", "amount": "88"],
                    fieldErrors: ["category": "不在允许枚举内（可选：餐饮、交通、居住、购物、娱乐、薪资、其他）"]
                ),
                BatchImportRowPreview(
                    rowIndex: 3,
                    valid: false,
                    fields: ["category": "医疗健康", "amount": "120"],
                    fieldErrors: ["category": "不在允许枚举内（可选：餐饮、交通、居住、购物、娱乐、薪资、其他）"]
                ),
            ]
        )
        let summary = BatchImportPreflight.summarize(
            result: result,
            selectedRowIndices: [1, 2, 3]
        )

        #expect(summary.rejectedRowCount == 2)
        #expect(summary.rejectedRows.map(\.rowIndex) == [2, 3])
        #expect(summary.rejectedRows[0].reasonCount == 1)
        #expect(summary.rejectedRows[0].fieldErrors["category"]?.contains("枚举") == true)
        #expect(summary.selectedRowCount == 3)
        #expect(summary.selectedInvalidCount == 2)
    }

    // MARK: - No silent partial mapping commit

    @Test("Mapping confirmation never relaxes invalid-row commit gating")
    func confirmationDoesNotRelaxCanCommit() {
        let result = BatchParseResult(
            detectedFormat: .csv,
            entity: "expense",
            sourceColumns: ["title", "category", "ignored"],
            columnMappings: ["title": "title", "category": "category"],
            rows: [
                BatchImportRowPreview(rowIndex: 1, valid: true, fields: ["title": "午餐", "category": "餐饮"]),
                BatchImportRowPreview(
                    rowIndex: 2,
                    valid: false,
                    fields: ["title": "课程", "category": "学习成长"],
                    fieldErrors: ["category": "不在允许枚举内"]
                ),
            ]
        )

        var state = BatchImportSessionState(selectedEntity: "expense")
        state.applyParseResult(result)
        // applyParseResult auto-selects valid rows only.
        #expect(state.selectedRowIndices == [1])
        #expect(state.canCommit)

        let validOnlyPreflight = BatchImportPreflight.summarize(
            result: result,
            columnOverrides: state.columnOverrides,
            selectedRowIndices: state.selectedRowIndices
        )
        #expect(validOnlyPreflight.requiresMappingConfirmation)
        #expect(validOnlyPreflight.selectedInvalidCount == 0)

        // Selecting the rejected row must still block the commit even though
        // the mapping confirmation dialog is the only extra gate.
        state.toggleSelection(for: 2)
        #expect(!state.canCommit)
        let withInvalid = BatchImportPreflight.summarize(
            result: result,
            columnOverrides: state.columnOverrides,
            selectedRowIndices: state.selectedRowIndices
        )
        #expect(withInvalid.selectedInvalidCount == 1)

        // "Select valid rows only" restores a committable state; the unmapped
        // column still requires an explicit mapping acknowledgement.
        state.selectOnlyValidRows()
        #expect(state.canCommit)
        #expect(state.selectedRowIndices == [1])
    }
}
