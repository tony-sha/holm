import Foundation
import Testing
@testable import HolmKit

@Suite("Theme Preview Policy Tests")
struct ThemePreviewPolicyTests {
    @Test("Sandbox preview overrides active theme and restores when comparing original or dismissed")
    func previewThemeOverridesAndRestores() {
        let active = HolmThemeSpec(style: .native, accent: "blue", typography: .sans, banner: .none)
        let preview = HolmThemeSpec(style: .retroArcade, accent: "amber", typography: .mono, banner: .grid)

        #expect(
            HolmThemePreviewPolicy.resolveDisplayTheme(
                activeTheme: active,
                previewTheme: preview,
                isPreviewVisible: true,
                isComparingOriginal: false
            ) == preview
        )
        #expect(
            HolmThemePreviewPolicy.resolveDisplayTheme(
                activeTheme: active,
                previewTheme: preview,
                isPreviewVisible: true,
                isComparingOriginal: true
            ) == active
        )
        #expect(
            HolmThemePreviewPolicy.resolveDisplayTheme(
                activeTheme: active,
                previewTheme: preview,
                isPreviewVisible: false,
                isComparingOriginal: false
            ) == active
        )
        #expect(
            HolmThemePreviewPolicy.resolveDisplayTheme(
                activeTheme: active,
                previewTheme: nil,
                isPreviewVisible: true,
                isComparingOriginal: false
            ) == active
        )
    }

    @Test("ResolvedArena.withSnapshotSeq preserves preview theme")
    func resolvedArenaPreservesThemeAcrossSnapshotSeq() {
        let preview = HolmThemeSpec(style: .retroArcade, typography: .mono, banner: .grid)
        let arena = ResolvedArena(
            snapshotSeq: 1,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [],
            theme: preview
        )
        let bumped = arena.withSnapshotSeq(42)
        #expect(bumped.snapshotSeq == 42)
        #expect(bumped.theme == preview)
    }
}
