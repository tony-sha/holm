import Foundation
import Observation

/// Zero-token reactive state container backing `ThemeStudioView`.
///
/// Edits update `draft` at 60fps for instant preview; invoking `save()` commits the final
/// `HolmThemeSpec` through the caller-provided closure (persisted as a new island revision
/// so users can roll back anytime via Time Machine).
@MainActor
@Observable
public final class ThemeStudioStore {
    public let original: HolmThemeSpec
    public var draft: HolmThemeSpec
    /// `nil` follows the system color scheme inside the live preview pane.
    public var previewIsDarkOverride: Bool?
    public var isSaving: Bool = false
    public var lastError: String?

    public var isDirty: Bool {
        draft != original
    }

    public init(initial: HolmThemeSpec = .default) {
        self.original = initial
        self.draft = initial
    }

    public func selectStyle(_ style: HolmThemeStyle) {
        draft.style = style
        // Switching to any curated preset clears Agent custom theme overrides & pack palette (Design v2 A8).
        draft.customDesign = nil
        draft.packPalette = nil
        // Keep E-Ink Mono strictly zero-color by clearing any explicit chromatic accent.
        if style == .einkMono {
            draft.accent = nil
        }
    }

    public func clearCustomDesign() {
        draft.customDesign = nil
        draft.packPalette = nil
    }

    public func updateCustomDesign(_ mutate: (inout HolmCustomThemeDesign) -> Void) {
        var current = draft.customDesign ?? HolmCustomThemeDesign()
        mutate(&current)
        draft.customDesign = current.isEmpty ? nil : current
    }

    public func setAccent(_ accent: String?) {
        guard draft.style != .einkMono else { return }
        draft.accent = HolmThemeSpec.sanitizeAccent(accent)
    }

    public func setSurface(_ surface: HolmThemeSurface) {
        draft.surface = surface
    }

    public func setTypography(_ typography: HolmThemeTypography) {
        draft.typography = typography
    }

    public func setDensity(_ density: HolmThemeDensity) {
        draft.density = density
    }

    public func setBanner(_ banner: HolmThemeBanner) {
        draft.banner = banner
    }

    public func resetToOriginal() {
        draft = original
        lastError = nil
    }

    public func resetToDefault() {
        draft = .default
        lastError = nil
    }

    public func commit(using onSave: @MainActor (HolmThemeSpec) async throws -> Void) async -> Bool {
        guard !isSaving else { return false }
        isSaving = true
        lastError = nil
        defer { isSaving = false }
        do {
            try await onSave(draft)
            return true
        } catch {
            lastError = error.localizedDescription
            return false
        }
    }
}
