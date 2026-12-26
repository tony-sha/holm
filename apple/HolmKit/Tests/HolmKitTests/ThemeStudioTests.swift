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

    // MARK: - A8: Agent Custom Theme Rendering, JSON Round-Trip & Theme Studio

    @Test("HolmThemeSpec decodes custom_design, legacy custom alias, and pack_palette with full JSON round-trip")
    func customThemeSpecJsonRoundTripAndAlias() throws {
        // 1. Decode using `"custom"` alias & `"name"` alias (matching Agent set_theme payload)
        let aliasJSON = Data(
            """
            {
              "style": "washi_journal",
              "typography": "serif",
              "custom": {
                "name": "京都抹茶手账",
                "appearance": "light",
                "canvas_bg": "#f4f6ee",
                "card_bg": "#fbfcf7",
                "ink_primary": "#1f2b1e",
                "ink_secondary": "#4c5c4a",
                "accent": "#3e6b4f",
                "accent_secondary": "#b83b2a",
                "border_color": "#c9d4c0",
                "card_radius": 14,
                "border_width": 2,
                "shadow_style": "soft",
                "surface_pattern": "paper_grain"
              }
            }
            """.utf8
        )
        let decoded = try JSONDecoder().decode(HolmThemeSpec.self, from: aliasJSON)
        #expect(decoded.style == .washiJournal)
        #expect(decoded.typography == .serif)
        #expect(decoded.hasCustomDesign)
        let design = try #require(decoded.customDesign)
        #expect(design.customThemeName == "京都抹茶手账")
        #expect(design.appearance == .light)
        #expect(design.canvasBg == "#F4F6EE")
        #expect(design.cardBg == "#FBFCF7")
        #expect(design.accent == "#3E6B4F")
        #expect(design.accentSecondary == "#B83B2A")
        #expect(design.cardRadius == 14)
        #expect(design.borderWidth == 2)
        #expect(design.shadowStyle == "soft")
        #expect(design.surfacePattern == "paper_grain")

        // 2. Patch JSON preserves nested custom_design & pack_palette
        var withPack = decoded
        withPack.packPalette = HolmThemePackPalette(
            light: HolmThemePackModePalette(
                bgSurface: "#F8F7F2",
                bgCard: "#FFFFFF",
                textPrimary: "#1B1B18",
                textSecondary: "#4D4D46",
                accent: "#2D5A3D",
                accentFg: "#FFFFFF"
            ),
            dark: HolmThemePackModePalette(
                bgSurface: "#141714",
                bgCard: "#1E221E",
                textPrimary: "#F0F2EC",
                textSecondary: "#B7C0B5",
                accent: "#7CC49A",
                accentFg: "#0E1C13"
            )
        )
        let patchStr = try withPack.toPatchJSONString()
        #expect(patchStr.contains("custom_design"))
        #expect(patchStr.contains("pack_palette"))
        let reparsed = try JSONDecoder().decode(HolmThemeSpec.self, from: Data(patchStr.utf8))
        #expect(reparsed == withPack)

        // 3. Rejects CSS injection & clamps out-of-range numeric values
        let hostile = HolmCustomThemeDesign(
            customThemeName: "<script>Matcha</script>",
            canvasBg: "#fff; background: url(evil)",
            cardBg: "#abc",
            cardRadius: 99,
            borderWidth: 9,
            shadowStyle: "invalid_shadow",
            surfacePattern: "url(evil)"
        )
        #expect(hostile.customThemeName == "scriptMatcha/script")
        #expect(hostile.canvasBg == nil)
        #expect(hostile.cardBg == "#AABBCC")
        #expect(hostile.cardRadius == 24)
        #expect(hostile.borderWidth == 3)
        #expect(hostile.shadowStyle == nil)
        #expect(hostile.surfacePattern == nil)
    }

    @Test("DesignTokens.resolveTheme overlays custom design tokens, enforces WCAG AA healing, respects appearance lock & dark safety, and guards E-Ink Mono")
    func customThemeResolutionAndWcagHealing() {
        // 1. Kyoto Matcha light-locked custom theme renders exact tokens even in system dark mode
        let matcha = HolmThemeSpec(
            style: .washiJournal,
            typography: .serif,
            customDesign: HolmCustomThemeDesign(
                customThemeName: "京都抹茶手账",
                appearance: .light,
                canvasBg: "#F4F6EE",
                cardBg: "#FBFCF7",
                inkPrimary: "#1F2B1E",
                inkSecondary: "#4A5948",
                accent: "#3E6B4F",
                accentSecondary: "#B83B2A",
                borderColor: "#C9D4C0",
                cardRadius: 16,
                borderWidth: 2,
                shadowStyle: "hard",
                surfacePattern: "paper_grain"
            )
        )
        let resolvedMatcha = DesignTokens.resolveTheme(matcha, isDark: true)
        #expect(!resolvedMatcha.isDark)
        #expect(resolvedMatcha.surfaceHex == "#F4F6EE")
        #expect(resolvedMatcha.cardHex == "#FBFCF7")
        #expect(resolvedMatcha.accentSecondaryHex == "#B83B2A")
        #expect(resolvedMatcha.radiusMD == 16)
        #expect(resolvedMatcha.borderWidth == 2)
        #expect(resolvedMatcha.hardShadowOffset >= 3)
        #expect(resolvedMatcha.customSurfacePattern == "paper_grain")
        #expect(resolvedMatcha.morphology.elevationModel == .hardOffset)

        // 2. Deliberately low-contrast custom theme (white bg + pale yellow ink) gets deterministically healed >= 4.5:1
        let lowContrast = HolmThemeSpec(
            style: .native,
            customDesign: HolmCustomThemeDesign(
                customThemeName: "Low Contrast Test",
                appearance: .light,
                canvasBg: "#FFFFFF",
                cardBg: "#FFFFFF",
                inkPrimary: "#FFEE88",
                inkSecondary: "#FFF2AA",
                accent: "#FFE866"
            )
        )
        let healed = DesignTokens.resolveTheme(lowContrast, isDark: false)
        #expect(HolmRGB.contrastRatio(healed.textPrimaryRGB, healed.surfaceRGB) >= 4.5)
        #expect(HolmRGB.contrastRatio(healed.textSecondaryRGB, healed.effectiveCardRGB) >= 4.5)
        #expect(HolmRGB.contrastRatio(healed.accentRGB, healed.effectiveCardRGB) >= 4.5)
        #expect(HolmRGB.contrastRatio(healed.accentForegroundRGB, healed.accentRGB) >= 4.5)

        // 3. System appearance with light-only custom canvas stays dark-safe in dark mode
        let systemLightCanvas = HolmThemeSpec(
            style: .native,
            customDesign: HolmCustomThemeDesign(
                customThemeName: "Daylight Note",
                appearance: .system,
                canvasBg: "#FAF8F2",
                accent: "#2D7A4F"
            )
        )
        let darkSafe = DesignTokens.resolveTheme(systemLightCanvas, isDark: true)
        #expect(darkSafe.isDark)
        #expect(darkSafe.surfaceRGB.relativeLuminance < 0.15)
        #expect(HolmRGB.contrastRatio(darkSafe.textPrimaryRGB, darkSafe.surfaceRGB) >= 4.5)

        // 4. E-Ink Mono ignores chromatic custom accent overrides
        let einkCustom = HolmThemeSpec(
            style: .einkMono,
            customDesign: HolmCustomThemeDesign(
                customThemeName: "Chromatic Attempt",
                accent: "#FF00AA",
                accentSecondary: "#00FFAA",
                cardRadius: 8
            )
        )
        let resolvedEink = DesignTokens.resolveTheme(einkCustom, isDark: false)
        #expect(resolvedEink.isMonochrome)
        #expect(resolvedEink.accentHex == "#000000")
        #expect(resolvedEink.accentSecondaryHex == nil)
        #expect(resolvedEink.radiusMD == 8)
    }

    @Test("ThemeStudioStore clears customDesign on preset selection and ThemeStudioView mounts with custom badge")
    @MainActor
    func themeStudioCustomThemeBadgeAndPresetSwitch() async {
        let customSpec = HolmThemeSpec(
            style: .washiJournal,
            typography: .serif,
            customDesign: HolmCustomThemeDesign(
                customThemeName: "京都抹茶手账",
                appearance: .light,
                canvasBg: "#F4F6EE",
                accent: "#3E6B4F",
                cardRadius: 12
            )
        )
        let store = ThemeStudioStore(initial: customSpec)
        #expect(store.draft.hasCustomDesign)
        #expect(!store.isDirty)

        // Switching to any curated preset clears customDesign
        store.selectStyle(.editorialPaper)
        #expect(!store.draft.hasCustomDesign)
        #expect(store.draft.style == .editorialPaper)
        #expect(store.isDirty)

        // Reset restores original customDesign
        store.resetToOriginal()
        #expect(store.draft.hasCustomDesign)
        #expect(store.draft.customDesign?.customThemeName == "京都抹茶手账")
        #expect(!store.isDirty)

        // Explicit clearCustomDesign works cleanly
        store.clearCustomDesign()
        #expect(!store.draft.hasCustomDesign)

        #if os(macOS)
        let view = ThemeStudioView(
            islandName: "Matcha Journal",
            initialTheme: customSpec,
            onRefineWithAI: {},
            onSave: { _ in }
        )
        let (window, _) = mountForRendering(view, size: CGSize(width: 640, height: 680))
        await pumpRunLoop(0.05)
        window.close()
        #endif
    }
}
