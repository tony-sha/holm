import Foundation

/// One rejected preview row with its per-field validation reasons.
/// The messages are the same deterministic, user-facing strings produced by
/// `holm-runtime::import` (e.g. closed-enum mismatch with allowed values).
public struct BatchImportRejectedRowSummary: Equatable, Sendable, Identifiable {
    /// 1-based data row index.
    public let rowIndex: UInt32
    /// Target field name -> friendly validation message.
    public let fieldErrors: [String: String]

    public var id: UInt32 { rowIndex }
    public var reasonCount: Int { fieldErrors.count }

    public init(rowIndex: UInt32, fieldErrors: [String: String]) {
        self.rowIndex = rowIndex
        self.fieldErrors = fieldErrors
    }
}

/// Pure, testable pre-submit summary for the fixed-schema batch import sheet.
///
/// It computes the *effective* column mapping (parse result mappings plus user
/// overrides; an explicit empty-string override means "ignore this column") and
/// groups validation failures into row-level reasons. It never changes selection
/// or validation state, so `BatchImportSessionState.canCommit` keeps gating
/// invalid rows independently.
public struct BatchImportPreflightSummary: Equatable, Sendable {
    public let totalColumns: Int
    public let mappedColumns: [String]
    /// Source columns that will not be written to any target field.
    public let unmappedColumns: [String]
    /// Subset of `unmappedColumns` the user explicitly set to "忽略此列".
    public let explicitlyIgnoredColumns: [String]
    /// mapped / total in [0, 1]; 1 when there are no columns.
    public let mappingCoverage: Double

    public let totalRows: Int
    public let rejectedRows: [BatchImportRejectedRowSummary]

    public let selectedRowCount: Int
    public let selectedInvalidCount: Int

    public var mappedColumnCount: Int { mappedColumns.count }
    public var unmappedCount: Int { unmappedColumns.count }
    public var rejectedRowCount: Int { rejectedRows.count }
    public var explicitlyIgnoredCount: Int { explicitlyIgnoredColumns.count }

    /// D-SCHEMA-MAP-01: submitting while source columns are effectively dropped
    /// requires an explicit acknowledgement so users do not assume a full import.
    public var requiresMappingConfirmation: Bool { !unmappedColumns.isEmpty }

    public init(
        totalColumns: Int,
        mappedColumns: [String],
        unmappedColumns: [String],
        explicitlyIgnoredColumns: [String],
        mappingCoverage: Double,
        totalRows: Int,
        rejectedRows: [BatchImportRejectedRowSummary],
        selectedRowCount: Int,
        selectedInvalidCount: Int
    ) {
        self.totalColumns = totalColumns
        self.mappedColumns = mappedColumns
        self.unmappedColumns = unmappedColumns
        self.explicitlyIgnoredColumns = explicitlyIgnoredColumns
        self.mappingCoverage = mappingCoverage
        self.totalRows = totalRows
        self.rejectedRows = rejectedRows
        self.selectedRowCount = selectedRowCount
        self.selectedInvalidCount = selectedInvalidCount
    }
}

public enum BatchImportPreflight: Sendable {
    /// Build the pre-submit summary.
    /// - Parameters:
    ///   - result: latest deterministic parse result.
    ///   - columnOverrides: user picker overrides (`sourceColumn -> targetField`,
    ///     `""` explicitly ignores the column).
    ///   - selectedRowIndices: currently checked row indices.
    public static func summarize(
        result: BatchParseResult,
        columnOverrides: [String: String] = [:],
        selectedRowIndices: Set<UInt32> = []
    ) -> BatchImportPreflightSummary {
        var mapped: [String] = []
        var unmapped: [String] = []
        var explicitlyIgnored: [String] = []

        for sourceColumn in result.sourceColumns {
            // Mirror the sheet's active-target precedence exactly: an override,
            // including an explicit empty string, wins over the parse mapping.
            let effectiveTarget: String
            if let override = columnOverrides[sourceColumn] {
                effectiveTarget = override
            } else {
                effectiveTarget = result.columnMappings[sourceColumn] ?? ""
            }

            if effectiveTarget.isEmpty {
                unmapped.append(sourceColumn)
                if columnOverrides[sourceColumn] != nil {
                    explicitlyIgnored.append(sourceColumn)
                }
            } else {
                mapped.append(sourceColumn)
            }
        }

        let coverage: Double = result.sourceColumns.isEmpty
            ? 1
            : Double(mapped.count) / Double(result.sourceColumns.count)

        let rejected = result.rows
            .filter { !$0.valid }
            .map { row in
                BatchImportRejectedRowSummary(
                    rowIndex: row.rowIndex,
                    fieldErrors: row.fieldErrors
                )
            }

        let selectedRows = result.rows.filter { selectedRowIndices.contains($0.rowIndex) }
        let selectedInvalid = selectedRows.filter { !$0.valid }.count

        return BatchImportPreflightSummary(
            totalColumns: result.sourceColumns.count,
            mappedColumns: mapped,
            unmappedColumns: unmapped,
            explicitlyIgnoredColumns: explicitlyIgnored,
            mappingCoverage: coverage,
            totalRows: result.rows.count,
            rejectedRows: rejected,
            selectedRowCount: selectedRows.count,
            selectedInvalidCount: selectedInvalid
        )
    }
}
