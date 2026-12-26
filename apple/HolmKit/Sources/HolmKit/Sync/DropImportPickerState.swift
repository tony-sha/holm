import UniformTypeIdentifiers

/// Single-host state machine for a view that offers both data-file and notes-folder
/// picking (the "data -> island" sheet).
///
/// Two stacked `.fileImporter` modifiers on the same view replace each other's
/// presenter on macOS (documented workaround in `SyncSettingsView`): the second
/// host can override the first. The sheet therefore hosts exactly one importer and
/// reconfigures `allowedContentTypes` through `kind`.
///
/// The kind is deliberately retained after dismissal: SwiftUI clears
/// `isPresented` before delivering the selection to the completion handler, so the
/// completion must still be able to read the kind that opened the panel.
public struct DropImportPickerState: Sendable, Equatable {
    public enum Kind: Sendable, Equatable {
        case dataFile
        case notesFolder

        public var contentTypes: [UTType] {
            switch self {
            case .dataFile:
                var types: [UTType] = [
                    .commaSeparatedText,
                    .tabSeparatedText,
                    .json,
                    .plainText,
                ]
                if let markdown = UTType(filenameExtension: "md") {
                    types.append(markdown)
                }
                return types
            case .notesFolder:
                return [.folder]
            }
        }

        /// The folder importer only yields directories; this also forces folder
        /// handling when filesystem metadata is unavailable.
        public var forcedFolder: Bool {
            self == .notesFolder
        }
    }

    public private(set) var kind: Kind
    public var isPresented: Bool

    public init(kind: Kind = .dataFile, isPresented: Bool = false) {
        self.kind = kind
        self.isPresented = isPresented
    }

    /// Switch the single host to `kind` and present it. Re-entrant taps while a
    /// panel is already up are ignored so the host kind cannot be swapped mid-session.
    public mutating func present(_ kind: Kind) {
        guard !isPresented else { return }
        self.kind = kind
        isPresented = true
    }
}
