import UniformTypeIdentifiers

/// One presenter serves both settings actions. Keep the kind after dismissal because SwiftUI
/// clears `isPresented` before delivering a successful selection to `onCompletion`.
struct SyncFileImportState {
    enum Kind {
        case folder
        case qrImage

        var contentTypes: [UTType] {
            switch self {
            case .folder: [.folder]
            case .qrImage: [.image]
            }
        }
    }

    private(set) var kind: Kind = .folder
    var isPresented = false

    mutating func present(_ kind: Kind) {
        guard !isPresented else { return }
        self.kind = kind
        isPresented = true
    }
}

/// Pure, testable shortcut-suppression policy shared by main view, pushed views, form sheets,
/// Shaper Inspector, and app menu commands so sync modals and file panels block underlying mutations.
public enum SyncShortcutSuppressionPolicy: Sendable {
    public static func shouldSuppressOverlayShortcuts(
        isShaperPreviewReady: Bool,
        isFormSheetPresented: Bool,
        isConfirmationPresented: Bool,
        isCommandPalettePresented: Bool,
        isModelSettingsPresented: Bool,
        isTimeMachinePresented: Bool,
        isJsonExportPresented: Bool,
        isShaperPresented: Bool,
        isSyncOverlayPresented: Bool,
        isBatchImportPresented: Bool = false,
        isIslandImportPresented: Bool = false
    ) -> Bool {
        isShaperPreviewReady
            || isFormSheetPresented
            || isConfirmationPresented
            || isCommandPalettePresented
            || isModelSettingsPresented
            || isTimeMachinePresented
            || isJsonExportPresented
            || isShaperPresented
            || isSyncOverlayPresented
            || isBatchImportPresented
            || isIslandImportPresented
    }

    /// Shortcut suppression for Point-to-Edit (`⌘⇧↵` and `Esc`).
    /// Explicitly excludes `isShaperPresented` so keeping the macOS right-side Shaper Inspector open
    /// never kills Point-to-Edit selection shortcuts.
    public static func shouldSuppressPointToEditShortcuts(
        isShaperPreviewReady: Bool,
        isFormSheetPresented: Bool,
        isConfirmationPresented: Bool,
        isCommandPalettePresented: Bool,
        isModelSettingsPresented: Bool,
        isTimeMachinePresented: Bool,
        isJsonExportPresented: Bool,
        isSyncOverlayPresented: Bool,
        isBatchImportPresented: Bool = false,
        isIslandImportPresented: Bool = false
    ) -> Bool {
        isShaperPreviewReady
            || isFormSheetPresented
            || isConfirmationPresented
            || isCommandPalettePresented
            || isModelSettingsPresented
            || isTimeMachinePresented
            || isJsonExportPresented
            || isSyncOverlayPresented
            || isBatchImportPresented
            || isIslandImportPresented
    }

    public static func shouldSuppressBaseShortcuts(
        isOverlaySuppressed: Bool,
        hasPushedDestination: Bool
    ) -> Bool {
        isOverlaySuppressed || hasPushedDestination
    }

    public static func shouldSuppressFormSheetShortcuts(
        isConfirmationPresented: Bool,
        isCommandPalettePresented: Bool,
        isModelSettingsPresented: Bool,
        isTimeMachinePresented: Bool,
        isJsonExportPresented: Bool,
        isSyncOverlayPresented: Bool,
        isBatchImportPresented: Bool = false,
        isIslandImportPresented: Bool = false
    ) -> Bool {
        isConfirmationPresented
            || isCommandPalettePresented
            || isModelSettingsPresented
            || isTimeMachinePresented
            || isJsonExportPresented
            || isSyncOverlayPresented
            || isBatchImportPresented
            || isIslandImportPresented
    }
}
