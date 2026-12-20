import Foundation
import Testing
@testable import HolmKit

@Suite("Batch import models and session state")
struct BatchImportModelsTests {
    private let ledgerSpec = BatchEntitySpecSummary(
        entityName: "expense",
        displayLabel: "日常账目",
        fields: [
            BatchEntityFieldSummary(name: "title", fieldType: "text", required: true),
            BatchEntityFieldSummary(name: "amount", fieldType: "number", required: true, minValue: 0),
            BatchEntityFieldSummary(
                name: "category",
                fieldType: "enum",
                enumValues: ["餐饮", "交通", "娱乐", "其他"],
                defaultValue: "其他"
            ),
            BatchEntityFieldSummary(name: "occurred_at", fieldType: "timestamp", required: true),
        ]
    )

    @Test("Non-UTF-8 file bytes show friendly error and preserve existing pasted text")
    func nonUtf8PreservesDraft() {
        var state = BatchImportSessionState(selectedEntity: "expense", rawInput: "title,amount\nCoffee,28\n")
        let invalidBytes = Data([0xC3, 0xFB, 0xB3, 0xC6, 0x2C, 0xBD, 0xF0])

        let loaded = state.loadFileBytes(invalidBytes, fileName: "excel_gbk.csv")
        #expect(!loaded)
        #expect(state.errorBanner == batchImportNonUtf8Message)
        #expect(state.rawInput == "title,amount\nCoffee,28\n")
        #expect(state.uploadedFileName == nil)

        let bomCsv = Data("\u{FEFF}title,amount\nTea,18\n".utf8)
        let ok = state.loadFileBytes(bomCsv, fileName: "clean.csv")
        #expect(ok)
        #expect(state.rawInput == "title,amount\nTea,18\n")
        #expect(state.uploadedFileName == "clean.csv")
        #expect(state.errorBanner == nil)
    }

    @Test("Smart column mapping sample sends only headers and at most 3 rows")
    func smartMappingSampleIsCappedToThreeRows() {
        let csv = """
        交易时间,商户,实付(元)
        2026-12-01,星巴克,¥32
        2026-12-02,地铁,¥6
        2026-12-03,午餐,¥45
        2026-12-04,晚餐,¥68
        2026-12-05,电影,¥55
        """
        var state = BatchImportSessionState(selectedEntity: "expense", rawInput: csv)
        let parseResult = BatchParseResult(
            detectedFormat: .csv,
            entity: "expense",
            sourceColumns: ["交易时间", "商户", "实付(元)"],
            columnMappings: [:],
            rows: []
        )
        state.applyParseResult(parseResult)
        #expect(parseResult.hasUnmappedColumns)
        #expect(parseResult.unmappedColumns == ["交易时间", "商户", "实付(元)"])

        let samples = state.extractRawSampleRows()
        #expect(samples.count == 3)
        #expect(samples[0]["商户"] == "星巴克")
        #expect(samples[2]["商户"] == "午餐")

        // Even if caller passes 5 rows directly, request initializer caps at 3.
        let req = BatchSmartColumnMappingRequest(
            headers: parseResult.sourceColumns,
            sampleRows: Array(repeating: ["商户": "x"], count: 5),
            entitySpec: ledgerSpec
        )
        #expect(req.sampleRows.count == 3)

        let disclosure = BatchImportSessionState.smartMappingDisclosure(
            columnCount: 3,
            sampleRowCount: samples.count,
            modelName: "GPT-6.2"
        )
        #expect(disclosure.contains("前 3 行"))
        #expect(disclosure.contains("GPT-6.2"))
    }

    @Test("Channel 2C error repair sends only invalid rows and records original -> new diff badges")
    func errorRepairAnnotatesAiFixedFrom() {
        let rows = [
            BatchImportRowPreview(
                rowIndex: 1,
                valid: true,
                fields: ["title": "午餐", "amount": "45", "category": "餐饮", "occurred_at": "1766200000000"]
            ),
            BatchImportRowPreview(
                rowIndex: 2,
                valid: false,
                fields: ["title": "Netflix", "amount": "每季度120", "category": "星巴克", "occurred_at": "1766200000000"],
                fieldErrors: ["amount": "无法解析为数字", "category": "不在允许枚举内"]
            ),
        ]
        var state = BatchImportSessionState(selectedEntity: "expense")
        state.applyParseResult(
            BatchParseResult(
                detectedFormat: .csv,
                entity: "expense",
                sourceColumns: ["title", "amount", "category", "occurred_at"],
                columnMappings: [
                    "title": "title",
                    "amount": "amount",
                    "category": "category",
                    "occurred_at": "occurred_at",
                ],
                rows: rows
            )
        )

        #expect(state.selectedRowIndices == [1])
        #expect(state.totalInvalidCount == 1)

        let repairReq = state.buildErrorRepairRequest(entitySpec: ledgerSpec)
        #expect(repairReq?.invalidRows.map(\.rowIndex) == [2])

        let repaired = [
            BatchImportRowPreview(
                rowIndex: 2,
                valid: true,
                fields: ["title": "Netflix", "amount": "40", "category": "娱乐", "occurred_at": "1766200000000"]
            ),
        ]
        state.applyRepairedRows(repaired)

        let updatedRow = state.parseResult?.rows.first(where: { $0.rowIndex == 2 })
        #expect(updatedRow?.valid == true)
        #expect(state.selectedRowIndices == [1, 2])
        #expect(updatedRow?.repairDiff(for: "amount")?.badgeText == "AI 已修复（每季度120 → 40）")
        #expect(updatedRow?.repairDiff(for: "category")?.badgeText == "AI 已修复（星巴克 → 娱乐）")
        #expect(updatedRow?.repairDiff(for: "title") == nil)

        // Manual edit clears AI badge only for the manually overwritten field.
        let manual = BatchImportRowPreview(
            rowIndex: 2,
            valid: true,
            fields: ["title": "Netflix", "amount": "68", "category": "娱乐", "occurred_at": "1766200000000"]
        )
        state.applyManualRowRevalidation(manual, editedField: "amount")
        let afterManual = state.parseResult?.rows.first(where: { $0.rowIndex == 2 })
        #expect(afterManual?.repairDiff(for: "amount") == nil)
        #expect(afterManual?.repairDiff(for: "category")?.badgeText == "AI 已修复（星巴克 → 娱乐）")
    }

    @Test("Rollback preserves checked rows, edits, AI diffs, and highlights failing row index")
    func rollbackPreservesState() {
        var state = BatchImportSessionState(selectedEntity: "expense", rawInput: "raw csv content")
        state.applyParseResult(
            BatchParseResult(
                detectedFormat: .csv,
                entity: "expense",
                sourceColumns: ["title", "amount"],
                columnMappings: ["title": "title", "amount": "amount"],
                rows: [
                    BatchImportRowPreview(rowIndex: 1, valid: true, fields: ["title": "A", "amount": "10"]),
                    BatchImportRowPreview(rowIndex: 2, valid: true, fields: ["title": "B", "amount": "20"], aiFixedFrom: ["amount": "二十"]),
                    BatchImportRowPreview(rowIndex: 3, valid: true, fields: ["title": "C", "amount": "30"]),
                ]
            )
        )
        // User intentionally unchecks row 1.
        state.toggleSelection(for: 1)
        #expect(state.selectedRowIndices == [2, 3])

        state.recordCommitFailure(BatchImportCommitError(message: "第 3 行写入失败，已全部回滚", failingRowIndex: 3))
        #expect(state.highlightedFailingRowIndex == 3)
        #expect(state.errorBanner == "第 3 行写入失败，已全部回滚")
        #expect(state.selectedRowIndices == [2, 3])
        #expect(state.rawInput == "raw csv content")
        #expect(state.parseResult?.rows[1].aiFixedFrom["amount"] == "二十")
    }

    @Test("Missing model prompt preserves pasted/loaded content and commit blocks selected invalid rows")
    func missingModelAndInvalidCommitGating() {
        var state = BatchImportSessionState(
            selectedEntity: "expense",
            rawInput: "Netflix 68/月、iCloud 21/月",
            uploadedFileName: "subs.txt"
        )
        state.requireModelSelection()
        #expect(state.needsModelSelectionPrompt)
        #expect(state.rawInput == "Netflix 68/月、iCloud 21/月")
        #expect(state.uploadedFileName == "subs.txt")

        state.clearModelSelectionPrompt()
        #expect(!state.needsModelSelectionPrompt)

        state.applyParseResult(
            BatchParseResult(
                detectedFormat: .jsonArray,
                entity: "expense",
                sourceColumns: ["title", "amount"],
                columnMappings: ["title": "title", "amount": "amount"],
                rows: [
                    BatchImportRowPreview(rowIndex: 1, valid: true, fields: ["title": "OK", "amount": "10"]),
                    BatchImportRowPreview(rowIndex: 2, valid: false, fields: ["title": "Bad", "amount": "免费?"], fieldErrors: ["amount": "bad"]),
                ]
            )
        )
        #expect(state.canCommit)
        // Manually selecting an invalid row blocks commit until fixed or deselected.
        state.toggleSelection(for: 2)
        #expect(!state.canCommit)
        state.selectOnlyValidRows()
        #expect(state.canCommit)
    }

    @Test("Transparent disclosure strings clearly state privacy scope")
    func disclosureStrings() {
        let freeText = BatchImportSessionState.freeTextDisclosure(modelName: "Claude")
        #expect(freeText.contains("不包含任何历史真实记录"))
        #expect(freeText.contains("Claude"))

        let repair = BatchImportSessionState.errorRepairDisclosure(invalidCount: 4, modelName: "Gemini")
        #expect(repair.contains("4 条异常行"))
        #expect(repair.contains("其余合法行不会上传"))
        #expect(repair.contains("Gemini"))
    }
}
