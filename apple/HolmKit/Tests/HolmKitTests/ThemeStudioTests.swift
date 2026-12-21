import Foundation
import SwiftUI
import Testing
@testable import HolmKit

@Suite("WS-D Theme Engine & Theme Studio")
struct ThemeStudioTests {
    @Test("Twelve curated theme styles match Rust snake_case raw values")
    func styleRawValuesMatchRustIr() {
        #expect(HolmThemeStyle.allCases.count == 12)
        #expect(HolmThemeStyle.native.rawValue == "native")
        #expect(HolmThemeStyle.editorialPaper.rawValue == "editorial_paper")
        #expect(HolmThemeStyle.swissBrutal.rawValue == "swiss_brutal")
        #expect(HolmThemeStyle.cyberTelemetry.rawValue == "cyber_telemetry")
        #expect(HolmThemeStyle.bentoGlass.rawValue == "bento_glass")
        #expect(HolmThemeStyle.einkMono.rawValue == "eink_mono")
        #expect(HolmThemeStyle.washiJournal.rawValue == "washi_journal")
        #expect(HolmThemeStyle.retroArcade.rawValue == "retro_arcade")
        #expect(HolmThemeStyle.filmStudio.rawValue == "film_studio")
        #expect(HolmThemeStyle.botanicalZen.rawValue == "botanical_zen")
        #expect(HolmThemeStyle.blueprintArch.rawValue == "blueprint_arch")
        #expect(HolmThemeStyle.warmClay.rawValue == "warm_clay")
    }

    @Test("HolmThemeSpec sanitizes untrusted accents and round-trips Codable")
    func specSanitizationAndCodable() throws {
        let untrusted = HolmThemeSpec(
            style: .swissBrutal,
            accent: "#ff0000; background: url(evil)",
            surface: .flat,
            typography: .mono,
            density: .compact,
            banner: .grid
        )
        #expect(untrusted.accent == nil)

        let rawJSON = Data(#"{"style":"editorial_paper","accent":"AMBER","banner":"horizon"}"#.utf8)
        let decoded = try JSONDecoder().decode(HolmThemeSpec.self, from: rawJSON)
        #expect(decoded.style == .editorialPaper)
        #expect(decoded.accent == "amber")
        #expect(decoded.surface == .auto)
        #expect(decoded.typography == .auto)
        #expect(decoded.density == .comfortable)
        #expect(decoded.banner == .horizon)

        let encoded = try JSONEncoder().encode(decoded)
        let roundTripped = try JSONDecoder().decode(HolmThemeSpec.self, from: encoded)
        #expect(roundTripped == decoded)

        let sparse = HolmThemeSpec.default.toSparseJSONDictionary()
        #expect(sparse.isEmpty)
    }

    @Test("All 12 (style x light/dark) theme modes satisfy WCAG AA >= 4.5:1")
    func allTwelveThemeModesMeetWcagAA() {
        for style in HolmThemeStyle.allCases {
            for isDark in [false, true] {
                let theme = DesignTokens.resolveTheme(HolmThemeSpec(style: style), isDark: isDark)
                let label = "\(style.rawValue)/\(isDark ? "dark" : "light")"
                let checks: [(String, HolmRGB, HolmRGB)] = [
                    ("pri/surface", theme.textPrimaryRGB, theme.surfaceRGB),
                    ("pri/card", theme.textPrimaryRGB, theme.effectiveCardRGB),
                    ("sec/surface", theme.textSecondaryRGB, theme.surfaceRGB),
                    ("sec/card", theme.textSecondaryRGB, theme.effectiveCardRGB),
                    ("tert/surface", theme.textTertiaryRGB, theme.surfaceRGB),
                    ("tert/card", theme.textTertiaryRGB, theme.effectiveCardRGB),
                    ("accent/surface", theme.accentRGB, theme.surfaceRGB),
                    ("accent/card", theme.accentRGB, theme.effectiveCardRGB),
                    ("accentFg/accent", theme.accentForegroundRGB, theme.accentRGB),
                ]
                for (name, fg, bg) in checks {
                    let ratio = HolmRGB.contrastRatio(fg, bg)
                    #expect(ratio >= 4.5, "\(label) \(name) contrast \(ratio) < 4.5")
                }
            }
        }
    }

    @Test("All 16 curated accent overrides keep >= 4.5:1 button text contrast")
    func curatedAccentsHaveAccessibleForeground() {
        for accent in HolmThemeSpec.curatedAccents {
            for isDark in [false, true] {
                let pair = DesignTokens.curatedAccentHexPair(named: accent, isDark: isDark)
                let ratio = HolmRGB.contrastRatio(HolmRGB(hex: pair.fg), HolmRGB(hex: pair.accent))
                #expect(ratio >= 4.5, "\(accent)/\(isDark ? "dark" : "light") contrast \(ratio) < 4.5")
            }
        }
    }

    @Test("E-Ink Mono stays strictly monochrome and knobs override deterministically")
    func einkLockAndTuningKnobs() {
        let einkWithAccent = HolmThemeSpec(style: .einkMono, accent: "amber")
        let lightEink = DesignTokens.resolveTheme(einkWithAccent, isDark: false)
        let darkEink = DesignTokens.resolveTheme(einkWithAccent, isDark: true)
        #expect(lightEink.isMonochrome)
        #expect(lightEink.accentHex == "#000000")
        #expect(darkEink.accentHex == "#F5F5F0")
        #expect(lightEink.chart.usesMonochromeInk)

        let compact = DesignTokens.resolveTheme(
            HolmThemeSpec(style: .editorialPaper, surface: .glass, typography: .mono, density: .compact, banner: .wash),
            isDark: false
        )
        #expect(compact.usesGlassBackdrop)
        #expect(compact.bodyFontDesign == .monospaced)
        #expect(compact.cardPadding < 14)
        #expect(compact.spec.banner == .wash)

        let brutal = DesignTokens.resolveTheme(HolmThemeSpec(style: .swissBrutal), isDark: false)
        #expect(brutal.hardShadowOffset == 3)
        #expect(brutal.chart.usesSteppedLine)
        #expect(brutal.chart.pieInnerRadiusRatio == 0.0)

        let cyberDark = DesignTokens.resolveTheme(HolmThemeSpec(style: .cyberTelemetry), isDark: true)
        #expect(cyberDark.chart.usesGlowingLine)
        #expect(cyberDark.usesTelemetryGrid)
    }

    @Test("ThemeStudioStore manages draft edits, monochrome guard, reset, and save")
    @MainActor
    func themeStudioStoreLifecycle() async {
        let store = ThemeStudioStore(initial: HolmThemeSpec(style: .native, accent: "blue"))
        #expect(!store.isDirty)

        store.selectStyle(.cyberTelemetry)
        store.setDensity(.compact)
        store.setBanner(.dots)
        #expect(store.isDirty)

        store.selectStyle(.einkMono)
        #expect(store.draft.accent == nil)
        store.setAccent("emerald")
        #expect(store.draft.accent == nil)

        store.resetToOriginal()
        #expect(!store.isDirty)
        #expect(store.draft.style == .native)

        store.selectStyle(.bentoGlass)
        var saved: HolmThemeSpec?
        let ok = await store.commit { spec in
            saved = spec
        }
        #expect(ok)
        #expect(saved?.style == .bentoGlass)

        struct DummyError: LocalizedError {
            var errorDescription: String? { "Save failed" }
        }
        let failed = await store.commit { _ in
            throw DummyError()
        }
        #expect(!failed)
        #expect(store.lastError == "Save failed")
    }

    @Test("ThemeStudioView initializes and mounts cleanly on macOS")
    @MainActor
    func themeStudioViewMounts() async {
        #if os(macOS)
        let view = ThemeStudioView(
            islandName: "Caffeine Radar",
            initialTheme: HolmThemeSpec(style: .editorialPaper, banner: .horizon),
            onSave: { _ in }
        )
        let (window, _) = mountForRendering(view, size: CGSize(width: 640, height: 680))
        await pumpRunLoop(0.05)
        window.close()
        #endif
    }
}
