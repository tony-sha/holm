import Foundation

/// Privacy mode for single-file offline HTML export, aligned with Rust `FfiHtmlExportMode`.
public enum HtmlExportMode: String, CaseIterable, Sendable, Equatable, Hashable, Codable, Identifiable {
    /// Default share/template mode: zero real user records, synthetic sample data only.
    case templateSynthetic = "template_synthetic"
    /// Optional archive mode: renders active (non-deleted) records statically in HTML.
    case fullArchive = "full_archive"

    public var id: String { rawValue }

    /// Whether exporting in this mode includes real user records in the rendered HTML output.
    public var includesRealRecords: Bool {
        self == .fullArchive
    }
}

/// User-selectable export formats in `IslandShareExportSheet`.
/// Defaults to `.htmlTemplate` to guarantee zero accidental data leaks.
public enum IslandShareFormat: String, CaseIterable, Sendable, Equatable, Hashable, Identifiable {
    case htmlTemplate
    case htmlFullArchive
    case packageJson
    case rawJsonBackup

    public var id: String { rawValue }

    /// Default format always excludes real user records.
    public static let defaultFormat: IslandShareFormat = .htmlTemplate

    /// Whether this format embeds real user records and requires an explicit privacy confirmation.
    public var requiresPrivacyConfirmation: Bool {
        switch self {
        case .htmlTemplate, .packageJson:
            return false
        case .htmlFullArchive, .rawJsonBackup:
            return true
        }
    }

    public var isHtml: Bool {
        switch self {
        case .htmlTemplate, .htmlFullArchive:
            return true
        case .packageJson, .rawJsonBackup:
            return false
        }
    }

    public var suggestedFileExtension: String {
        isHtml ? "html" : "json"
    }
}

/// Output returned by offline HTML export, aligned with Rust `FfiHtmlExportResult`.
public struct HtmlExportResult: Sendable, Equatable, Hashable, Codable {
    public let suggestedFileName: String
    public let htmlContent: String
    public let mode: HtmlExportMode
    public let byteLen: UInt64
    public let includedRecordCount: UInt64

    public init(
        suggestedFileName: String,
        htmlContent: String,
        mode: HtmlExportMode,
        byteLen: UInt64,
        includedRecordCount: UInt64
    ) {
        self.suggestedFileName = suggestedFileName
        self.htmlContent = htmlContent
        self.mode = mode
        self.byteLen = byteLen
        self.includedRecordCount = includedRecordCount
    }

    /// Formats a byte count cleanly for tabular display (e.g. `42.1 KB`).
    public static func formatByteCount(_ bytes: UInt64) -> String {
        let kb = 1024.0
        let mb = kb * 1024.0
        let value = Double(bytes)
        if value >= mb {
            return String(format: "%.1f MB", value / mb)
        } else if value >= kb {
            return String(format: "%.1f KB", value / kb)
        } else {
            return "\(bytes) B"
        }
    }
}

/// Validation and conflict-rename preview returned before committing an imported `.html` or `.holm.json` file.
/// Aligned with Rust `FfiImportPreview`.
public struct IslandImportPreview: Sendable, Equatable, Hashable, Codable {
    public let originalIslandId: String
    public let resolvedIslandId: String
    public let renamedDueToConflict: Bool
    public let islandName: String
    public let entityCount: UInt32
    public let viewCount: UInt32
    public let diagnostics: [DiagnosticError]

    public var isValid: Bool {
        diagnostics.isEmpty
    }

    public init(
        originalIslandId: String,
        resolvedIslandId: String,
        renamedDueToConflict: Bool,
        islandName: String,
        entityCount: UInt32,
        viewCount: UInt32,
        diagnostics: [DiagnosticError]
    ) {
        self.originalIslandId = originalIslandId
        self.resolvedIslandId = resolvedIslandId
        self.renamedDueToConflict = renamedDueToConflict
        self.islandName = islandName
        self.entityCount = entityCount
        self.viewCount = viewCount
        self.diagnostics = diagnostics
    }
}

/// Pure closure-based bridge decoupling `IslandShareExportSheet` from concrete UniFFI engine clients.
public struct IslandShareExportHandlers: Sendable {
    public let exportHtml: @Sendable (HtmlExportMode, String) async throws -> HtmlExportResult
    public let exportPackageJson: @Sendable () async throws -> String
    public let exportRawJsonBackup: @Sendable () async throws -> String

    public init(
        exportHtml: @escaping @Sendable (HtmlExportMode, String) async throws -> HtmlExportResult,
        exportPackageJson: @escaping @Sendable () async throws -> String,
        exportRawJsonBackup: @escaping @Sendable () async throws -> String
    ) {
        self.exportHtml = exportHtml
        self.exportPackageJson = exportPackageJson
        self.exportRawJsonBackup = exportRawJsonBackup
    }
}

/// Pure closure-based bridge for previewing and committing `.html` / `.holm.json` imports.
public struct IslandImportHandlers: Sendable {
    public let previewImport: @Sendable (String) async throws -> IslandImportPreview
    public let commitImport: @Sendable (String) async throws -> IslandSummary

    public init(
        previewImport: @escaping @Sendable (String) async throws -> IslandImportPreview,
        commitImport: @escaping @Sendable (String) async throws -> IslandSummary
    ) {
        self.previewImport = previewImport
        self.commitImport = commitImport
    }
}
