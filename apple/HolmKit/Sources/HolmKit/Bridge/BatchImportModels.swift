import Foundation

/// Input format selector for deterministic batch record parsing (mirrors `holm-runtime::import`).
public enum BatchInputFormat: String, CaseIterable, Codable, Sendable, Identifiable {
    case auto
    case csv
    case tsv
    case jsonArray = "json_array"

    public var id: String { rawValue }

    public var displayName: String {
        switch self {
        case .auto: "自动识别"
        case .csv: "CSV"
        case .tsv: "TSV"
        case .jsonArray: "JSON 数组"
        }
    }
}

/// Visual status for a single row in the batch import preview table.
public enum BatchImportRowStatus: String, Equatable, Sendable {
    case ready
    case defaulted
    case invalid

    public var badgeLabel: String {
        switch self {
        case .ready: "就绪"
        case .defaulted: "缺省已补齐"
        case .invalid: "待修正"
        }
    }
}

/// Non-sensitive field metadata describing one target column of an `EntitySpec`.
public struct BatchEntityFieldSummary: Equatable, Codable, Sendable, Identifiable {
    public let name: String
    public let fieldType: String
    public let required: Bool
    public let enumValues: [String]?
    public let minValue: Double?
    public let maxValue: Double?
    public let defaultValue: String?

    public var id: String { name }

    public init(
        name: String,
        fieldType: String,
        required: Bool = false,
        enumValues: [String]? = nil,
        minValue: Double? = nil,
        maxValue: Double? = nil,
        defaultValue: String? = nil
    ) {
        self.name = name
        self.fieldType = fieldType
        self.required = required
        self.enumValues = enumValues
        self.minValue = minValue
        self.maxValue = maxValue
        self.defaultValue = defaultValue
    }
}

/// Schema-only summary of the target entity (never contains historical user records).
public struct BatchEntitySpecSummary: Equatable, Codable, Sendable, Identifiable {
    public let entityName: String
    public let displayLabel: String?
    public let fields: [BatchEntityFieldSummary]

    public var id: String { entityName }

    public init(
        entityName: String,
        displayLabel: String? = nil,
        fields: [BatchEntityFieldSummary]
    ) {
        self.entityName = entityName
        self.displayLabel = displayLabel
        self.fields = fields
    }

    public var fieldNames: [String] {
        fields.map(\.name)
    }

    public var title: String {
        displayLabel.flatMap { $0.isEmpty ? nil : $0 } ?? entityName
    }
}

/// A single AI repair comparison entry (`原值 → 新值`) displayed as a restrained badge next to a cell.
public struct BatchFieldRepairDiff: Equatable, Codable, Sendable {
    public let originalValue: String
    public let repairedValue: String

    public init(originalValue: String, repairedValue: String) {
        self.originalValue = originalValue
        self.repairedValue = repairedValue
    }

    public var badgeText: String {
        let from = originalValue.isEmpty ? "空" : originalValue
        return "AI 已修复（\(from) → \(repairedValue)）"
    }
}

/// Single validated preview row in `BatchRecordImportSheet`.
public struct BatchImportRowPreview: Equatable, Codable, Sendable, Identifiable {
    /// 1-based row number among imported data rows.
    public let rowIndex: UInt32
    public var valid: Bool
    /// Flat normalized scalar strings keyed by schema field name.
    public var fields: [String: String]
    /// Per-field human-readable validation error messages (empty when `valid == true`).
    public var fieldErrors: [String: String]
    /// Field names auto-filled with schema default or current batch timestamp.
    public var defaultedFields: [String]
    /// Original values before Channel 2C AI repair, keyed by field name.
    public var aiFixedFrom: [String: String]

    public var id: UInt32 { rowIndex }

    public init(
        rowIndex: UInt32,
        valid: Bool,
        fields: [String: String],
        fieldErrors: [String: String] = [:],
        defaultedFields: [String] = [],
        aiFixedFrom: [String: String] = [:]
    ) {
        self.rowIndex = rowIndex
        self.valid = valid
        self.fields = fields
        self.fieldErrors = fieldErrors
        self.defaultedFields = defaultedFields
        self.aiFixedFrom = aiFixedFrom
    }

    public var status: BatchImportRowStatus {
        if !valid || !fieldErrors.isEmpty {
            return .invalid
        }
        if !defaultedFields.isEmpty {
            return .defaulted
        }
        return .ready
    }

    public func repairDiff(for field: String) -> BatchFieldRepairDiff? {
        guard let original = aiFixedFrom[field] else { return nil }
        let repaired = fields[field] ?? ""
        return BatchFieldRepairDiff(originalValue: original, repairedValue: repaired)
    }
}

/// Full deterministic parse result passed from the Rust core (via FFI adapter) to the preview UI.
public struct BatchParseResult: Equatable, Codable, Sendable {
    public static let maxSmartMappingSampleRows = 3

    public let detectedFormat: BatchInputFormat
    public let entity: String
    public let sourceColumns: [String]
    /// Active mapping `sourceColumn -> targetField`.
    public let columnMappings: [String: String]
    public var rows: [BatchImportRowPreview]

    public init(
        detectedFormat: BatchInputFormat,
        entity: String,
        sourceColumns: [String],
        columnMappings: [String: String],
        rows: [BatchImportRowPreview]
    ) {
        self.detectedFormat = detectedFormat
        self.entity = entity
        self.sourceColumns = sourceColumns
        self.columnMappings = columnMappings
        self.rows = rows
    }

    public var unmappedColumns: [String] {
        sourceColumns.filter { columnMappings[$0] == nil }
    }

    public var hasUnmappedColumns: Bool {
        !unmappedColumns.isEmpty
    }

    public var invalidRows: [BatchImportRowPreview] {
        rows.filter { !$0.valid }
    }

    public var validRows: [BatchImportRowPreview] {
        rows.filter(\.valid)
    }
}

/// Channel 2A request: strictly sends headers + up to 3 sample rows + target `EntitySpec`.
/// Never sends the full CSV/bill content.
public struct BatchSmartColumnMappingRequest: Equatable, Codable, Sendable {
    public let headers: [String]
    public let sampleRows: [[String: String]]
    public let entitySpec: BatchEntitySpecSummary

    public init(
        headers: [String],
        sampleRows: [[String: String]],
        entitySpec: BatchEntitySpecSummary
    ) {
        self.headers = headers
        self.sampleRows = Array(sampleRows.prefix(BatchParseResult.maxSmartMappingSampleRows))
        self.entitySpec = entitySpec
    }
}

/// Channel 2B request: sends only the user's pasted free text + target `EntitySpec`.
public struct BatchFreeTextExtractRequest: Equatable, Codable, Sendable {
    public let rawText: String
    public let entitySpec: BatchEntitySpecSummary

    public init(rawText: String, entitySpec: BatchEntitySpecSummary) {
        self.rawText = rawText
        self.entitySpec = entitySpec
    }
}

/// Channel 2C request: sends strictly the invalid rows + target `EntitySpec` for repair.
public struct BatchErrorRepairRequest: Equatable, Codable, Sendable {
    public let entitySpec: BatchEntitySpecSummary
    public let invalidRows: [BatchImportRowPreview]

    public init(entitySpec: BatchEntitySpecSummary, invalidRows: [BatchImportRowPreview]) {
        self.entitySpec = entitySpec
        self.invalidRows = invalidRows
    }
}

/// Atomic commit failure preserving user preview state and pinpointing the failing row number.
public struct BatchImportCommitError: Error, Equatable, Sendable {
    public let message: String
    /// 1-based row index that triggered transaction rollback, if identified.
    public let failingRowIndex: UInt32?

    public init(message: String, failingRowIndex: UInt32? = nil) {
        self.message = message
        self.failingRowIndex = failingRowIndex
    }
}

/// Decoupled callback bundle bridging `BatchRecordImportSheet` to Rust FFI and Model Hub.
public struct BatchImportCallbacks: Sendable {
    public typealias ParseHandler = @Sendable (
        _ entity: String,
        _ rawInput: String,
        _ format: BatchInputFormat,
        _ columnOverrides: [String: String]
    ) async throws -> BatchParseResult

    public typealias RevalidateRowHandler = @Sendable (
        _ entity: String,
        _ rowIndex: UInt32,
        _ editedFields: [String: String]
    ) async throws -> BatchImportRowPreview

    public typealias SmartMapColumnsHandler = @Sendable (
        _ request: BatchSmartColumnMappingRequest
    ) async throws -> [String: String]

    public typealias ExtractFreeTextHandler = @Sendable (
        _ request: BatchFreeTextExtractRequest
    ) async throws -> BatchParseResult

    public typealias RepairInvalidRowsHandler = @Sendable (
        _ request: BatchErrorRepairRequest
    ) async throws -> [BatchImportRowPreview]

    public typealias CommitBatchHandler = @Sendable (
        _ entity: String,
        _ approvedRows: [BatchImportRowPreview]
    ) async throws -> UInt64

    public typealias OpenModelHubHandler = @MainActor @Sendable () -> Void

    public let onParse: ParseHandler
    public let onRevalidateRow: RevalidateRowHandler
    public let onSmartMapColumns: SmartMapColumnsHandler?
    public let onExtractFreeText: ExtractFreeTextHandler?
    public let onRepairInvalidRows: RepairInvalidRowsHandler?
    public let onCommitBatch: CommitBatchHandler
    public let onOpenModelHub: OpenModelHubHandler?

    public init(
        onParse: @escaping ParseHandler,
        onRevalidateRow: @escaping RevalidateRowHandler,
        onSmartMapColumns: SmartMapColumnsHandler? = nil,
        onExtractFreeText: ExtractFreeTextHandler? = nil,
        onRepairInvalidRows: RepairInvalidRowsHandler? = nil,
        onCommitBatch: @escaping CommitBatchHandler,
        onOpenModelHub: OpenModelHubHandler? = nil
    ) {
        self.onParse = onParse
        self.onRevalidateRow = onRevalidateRow
        self.onSmartMapColumns = onSmartMapColumns
        self.onExtractFreeText = onExtractFreeText
        self.onRepairInvalidRows = onRepairInvalidRows
        self.onCommitBatch = onCommitBatch
        self.onOpenModelHub = onOpenModelHub
    }
}

/// Optional protocol alternative for strongly typed FFI adapters that prefer conformance over closures.
public protocol BatchImportService: Sendable {
    func parse(
        entity: String,
        rawInput: String,
        format: BatchInputFormat,
        columnOverrides: [String: String]
    ) async throws -> BatchParseResult

    func revalidateRow(
        entity: String,
        rowIndex: UInt32,
        editedFields: [String: String]
    ) async throws -> BatchImportRowPreview

    func smartMapColumns(_ request: BatchSmartColumnMappingRequest) async throws -> [String: String]
    func extractFreeText(_ request: BatchFreeTextExtractRequest) async throws -> BatchParseResult
    func repairInvalidRows(_ request: BatchErrorRepairRequest) async throws -> [BatchImportRowPreview]

    func commitBatch(
        entity: String,
        approvedRows: [BatchImportRowPreview]
    ) async throws -> UInt64
}

/// User-facing friendly message for non-UTF-8 CSV files (mirrors Rust `NON_UTF8_ERROR_MESSAGE`).
public let batchImportNonUtf8Message =
    "检测到非 UTF-8 编码文件，请在表格软件中另存为 CSV UTF-8 后重试"

/// Pure, testable session state for `BatchRecordImportSheet`.
/// Preserves raw input, file context, column overrides, edits, and row checkboxes across
/// validation errors, atomic rollbacks, and Model Hub navigation.
public struct BatchImportSessionState: Equatable, Sendable {
    public var selectedEntity: String
    public var format: BatchInputFormat
    public var rawInput: String
    public var uploadedFileName: String?
    public var columnOverrides: [String: String]
    public var parseResult: BatchParseResult?
    public var selectedRowIndices: Set<UInt32>
    public var errorBanner: String?
    public var infoBanner: String?
    public var highlightedFailingRowIndex: UInt32?
    public var needsModelSelectionPrompt: Bool

    public init(
        selectedEntity: String,
        format: BatchInputFormat = .auto,
        rawInput: String = "",
        uploadedFileName: String? = nil,
        columnOverrides: [String: String] = [:],
        parseResult: BatchParseResult? = nil,
        selectedRowIndices: Set<UInt32> = [],
        errorBanner: String? = nil,
        infoBanner: String? = nil,
        highlightedFailingRowIndex: UInt32? = nil,
        needsModelSelectionPrompt: Bool = false
    ) {
        self.selectedEntity = selectedEntity
        self.format = format
        self.rawInput = rawInput
        self.uploadedFileName = uploadedFileName
        self.columnOverrides = columnOverrides
        self.parseResult = parseResult
        self.selectedRowIndices = selectedRowIndices
        self.errorBanner = errorBanner
        self.infoBanner = infoBanner
        self.highlightedFailingRowIndex = highlightedFailingRowIndex
        self.needsModelSelectionPrompt = needsModelSelectionPrompt
    }

    /// Decode imported file bytes strictly as UTF-8, preserving existing draft on failure.
    public mutating func loadFileBytes(_ data: Data, fileName: String) -> Bool {
        guard let text = String(data: data, encoding: .utf8) else {
            errorBanner = batchImportNonUtf8Message
            return false
        }
        let cleaned = text.hasPrefix("\u{FEFF}") ? String(text.dropFirst()) : text
        rawInput = cleaned
        uploadedFileName = fileName
        errorBanner = nil
        highlightedFailingRowIndex = nil
        needsModelSelectionPrompt = false
        return true
    }

    /// Store a fresh parse result and default-select only valid rows.
    public mutating func applyParseResult(_ result: BatchParseResult) {
        parseResult = result
        selectedRowIndices = Set(result.rows.filter(\.valid).map(\.rowIndex))
        highlightedFailingRowIndex = nil
        errorBanner = nil
    }

    /// Build a privacy-preserving Channel 2A smart column-mapping request containing ONLY
    /// header names + first 3 raw sample rows + target `EntitySpec`.
    public func buildSmartMappingRequest(
        entitySpec: BatchEntitySpecSummary,
        sourceColumns: [String],
        sampleRowValues: [[String: String]]
    ) -> BatchSmartColumnMappingRequest {
        BatchSmartColumnMappingRequest(
            headers: sourceColumns,
            sampleRows: Array(sampleRowValues.prefix(BatchParseResult.maxSmartMappingSampleRows)),
            entitySpec: entitySpec
        )
    }

    /// Extract at most 3 sample rows from delimited/JSON raw text for Channel 2A without sending the full file.
    public func extractRawSampleRows(limit: Int = BatchParseResult.maxSmartMappingSampleRows) -> [[String: String]] {
        guard let result = parseResult else { return [] }
        let capped = max(0, min(limit, BatchParseResult.maxSmartMappingSampleRows))
        guard capped > 0 else { return [] }

        let trimmed = rawInput.trimmingCharacters(in: .whitespacesAndNewlines)
        if result.detectedFormat == .jsonArray,
           let data = trimmed.data(using: .utf8),
           let array = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]] {
            return array.prefix(capped).map { obj in
                var mapped: [String: String] = [:]
                for col in result.sourceColumns {
                    if let val = obj[col] {
                        mapped[col] = "\(val)"
                    } else {
                        mapped[col] = ""
                    }
                }
                return mapped
            }
        }

        let delimiter: Character = result.detectedFormat == .tsv ? "\t" : ","
        let logicalRows = Self.parsePreviewRows(trimmed, delimiter: delimiter, maxRows: capped + 1)
        guard logicalRows.count > 1 else { return [] }
        let headers = logicalRows[0]
        return logicalRows.dropFirst().prefix(capped).map { cells in
            var dict: [String: String] = [:]
            for (idx, col) in headers.enumerated() {
                let key = col.trimmingCharacters(in: .whitespaces)
                if !key.isEmpty {
                    dict[key] = idx < cells.count ? cells[idx] : ""
                }
            }
            return dict
        }
    }

    /// Build a Channel 2C request sending strictly invalid rows + target `EntitySpec`.
    public func buildErrorRepairRequest(
        entitySpec: BatchEntitySpecSummary
    ) -> BatchErrorRepairRequest? {
        guard let invalid = parseResult?.invalidRows, !invalid.isEmpty else { return nil }
        return BatchErrorRepairRequest(entitySpec: entitySpec, invalidRows: invalid)
    }

    /// Merge AI-repaired rows back into `parseResult`, annotating every changed cell in `aiFixedFrom`
    /// (`original -> repaired`) and auto-selecting newly valid rows.
    public mutating func applyRepairedRows(_ repairedRows: [BatchImportRowPreview]) {
        guard var current = parseResult else { return }
        let repairedByIndex = Dictionary(uniqueKeysWithValues: repairedRows.map { ($0.rowIndex, $0) })
        var fixedCount = 0

        for idx in current.rows.indices {
            let rowIndex = current.rows[idx].rowIndex
            guard let repaired = repairedByIndex[rowIndex] else { continue }
            let oldRow = current.rows[idx]
            var nextAiFixed = oldRow.aiFixedFrom

            for (field, newValue) in repaired.fields {
                let oldValue = oldRow.fields[field] ?? ""
                if oldValue != newValue {
                    // Preserve earliest original value if repaired more than once.
                    if nextAiFixed[field] == nil {
                        nextAiFixed[field] = oldValue
                    }
                }
            }

            current.rows[idx] = BatchImportRowPreview(
                rowIndex: rowIndex,
                valid: repaired.valid,
                fields: repaired.fields,
                fieldErrors: repaired.fieldErrors,
                defaultedFields: repaired.defaultedFields,
                aiFixedFrom: nextAiFixed
            )
            if repaired.valid {
                selectedRowIndices.insert(rowIndex)
                fixedCount += 1
            } else {
                selectedRowIndices.remove(rowIndex)
            }
        }

        parseResult = current
        infoBanner = "模型已尝试修复 \(repairedRows.count) 条异常行，其中 \(fixedCount) 条现已通过校验，请核对标注后导入。"
        errorBanner = nil
        highlightedFailingRowIndex = nil
    }

    /// Replace a single row after inline double-click manual edit + re-validation.
    /// Clears stale `aiFixedFrom` badge only for the field manually modified by the user.
    public mutating func applyManualRowRevalidation(
        _ updatedRow: BatchImportRowPreview,
        editedField: String
    ) {
        guard var current = parseResult,
              let idx = current.rows.firstIndex(where: { $0.rowIndex == updatedRow.rowIndex })
        else { return }

        var nextAiFixed = current.rows[idx].aiFixedFrom
        nextAiFixed.removeValue(forKey: editedField)

        current.rows[idx] = BatchImportRowPreview(
            rowIndex: updatedRow.rowIndex,
            valid: updatedRow.valid,
            fields: updatedRow.fields,
            fieldErrors: updatedRow.fieldErrors,
            defaultedFields: updatedRow.defaultedFields,
            aiFixedFrom: nextAiFixed
        )
        parseResult = current

        if updatedRow.valid {
            selectedRowIndices.insert(updatedRow.rowIndex)
        } else {
            selectedRowIndices.remove(updatedRow.rowIndex)
        }
        if highlightedFailingRowIndex == updatedRow.rowIndex && updatedRow.valid {
            highlightedFailingRowIndex = nil
        }
    }

    /// Record an atomic commit failure while preserving 100% of checked rows, edits, and diffs.
    public mutating func recordCommitFailure(_ error: BatchImportCommitError) {
        errorBanner = error.message
        highlightedFailingRowIndex = error.failingRowIndex
    }

    /// Toggle selection of a single row.
    public mutating func toggleSelection(for rowIndex: UInt32) {
        if selectedRowIndices.contains(rowIndex) {
            selectedRowIndices.remove(rowIndex)
        } else {
            selectedRowIndices.insert(rowIndex)
        }
    }

    /// Keep only valid rows selected.
    public mutating func selectOnlyValidRows() {
        guard let result = parseResult else {
            selectedRowIndices.removeAll()
            return
        }
        selectedRowIndices = Set(result.rows.filter(\.valid).map(\.rowIndex))
    }

    public var selectedRows: [BatchImportRowPreview] {
        guard let result = parseResult else { return [] }
        return result.rows.filter { selectedRowIndices.contains($0.rowIndex) }
    }

    public var selectedInvalidCount: Int {
        selectedRows.filter { !$0.valid }.count
    }

    public var totalInvalidCount: Int {
        parseResult?.invalidRows.count ?? 0
    }

    public var canCommit: Bool {
        !selectedRows.isEmpty && selectedInvalidCount == 0
    }

    /// Trigger transparent prompt when no model is selected, keeping all pasted/loaded state intact.
    public mutating func requireModelSelection() {
        needsModelSelectionPrompt = true
        infoBanner = nil
    }

    /// Clear missing-model banner after the user chooses a model and returns.
    public mutating func clearModelSelectionPrompt() {
        needsModelSelectionPrompt = false
    }

    /// Transparent 1-line disclosure describing what Channel 2A will send to the chosen model.
    public static func smartMappingDisclosure(
        columnCount: Int,
        sampleRowCount: Int,
        modelName: String
    ) -> String {
        "将仅发送 \(columnCount) 个列名与前 \(sampleRowCount) 行样例及字段定义给「\(modelName)」，不上传整份账单。"
    }

    /// Transparent 1-line disclosure describing what Channel 2B will send to the chosen model.
    public static func freeTextDisclosure(modelName: String) -> String {
        "将仅发送当前粘贴文本与目标字段定义给「\(modelName)」，不包含任何历史真实记录。"
    }

    /// Transparent 1-line disclosure describing what Channel 2C will send to the chosen model.
    public static func errorRepairDisclosure(
        invalidCount: Int,
        modelName: String
    ) -> String {
        "将仅发送这 \(invalidCount) 条异常行与目标字段定义给「\(modelName)」，其余合法行不会上传。"
    }

    /// Minimal RFC 4180 prefix reader used only to build the <=3-row sample for Channel 2A.
    private static func parsePreviewRows(_ text: String, delimiter: Character, maxRows: Int) -> [[String]] {
        var rows: [[String]] = []
        var row: [String] = []
        var field = ""
        var inQuotes = false
        let chars = Array(text)
        var i = 0

        while i < chars.count && rows.count < maxRows {
            let ch = chars[i]
            if inQuotes {
                if ch == "\"" {
                    if i + 1 < chars.count && chars[i + 1] == "\"" {
                        field.append("\"")
                        i += 1
                    } else {
                        inQuotes = false
                    }
                } else {
                    field.append(ch)
                }
            } else if ch == "\"" && field.isEmpty {
                inQuotes = true
            } else if ch == delimiter {
                row.append(field)
                field = ""
            } else if ch == "\r" || ch == "\n" {
                if ch == "\r" && i + 1 < chars.count && chars[i + 1] == "\n" {
                    i += 1
                }
                row.append(field)
                field = ""
                if row.contains(where: { !$0.isEmpty }) {
                    rows.append(row)
                }
                row = []
            } else {
                field.append(ch)
            }
            i += 1
        }

        if rows.count < maxRows && (!field.isEmpty || !row.isEmpty) {
            row.append(field)
            if row.contains(where: { !$0.isEmpty }) {
                rows.append(row)
            }
        }
        return rows
    }
}
