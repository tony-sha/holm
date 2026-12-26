import Foundation

/// Shared classification for SwiftUI `.fileImporter` / `.fileExporter` results.
public enum ImportPickerPolicy: Sendable {
    /// The system file panel delivers a user cancellation as a `.failure` wrapping
    /// `CocoaError.userCancelled` (code 3072). Cancellation is not a product error
    /// and must never produce an error banner.
    public static func isUserCancellation(_ error: Error) -> Bool {
        (error as? CocoaError)?.code == .userCancelled
    }
}
