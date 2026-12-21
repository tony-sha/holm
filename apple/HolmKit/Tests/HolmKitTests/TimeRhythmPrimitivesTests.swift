import Foundation
import SwiftUI
import Testing
@testable import HolmKit

@Suite("WS-B Time & Rhythm Primitives")
struct TimeRhythmPrimitivesTests {
    @Test("HeatmapGrid filters visible cells for 28d, 90d, and year ranges")
    func heatmapRangeFiltering() {
        let cells: [HeatmapCellModel] = (0..<120).map { (idx: Int) -> HeatmapCellModel in
            let day = (idx % 28) + 1
            let level = UInt8(idx % 5)
            return HeatmapCellModel(
                dateIso: String(format: "2026-01-%02d", day),
                count: UInt32(level),
                value: Double(level),
                level: level
            )
        }
        let props = HeatmapGridProps(title: "Mood", days: 90, scaleMax: 4.0, tone: .accent, cells: cells)
        #expect(props.visibleCells(for: .days28).count == 28)
        #expect(props.visibleCells(for: .days90).count == 90)
        #expect(props.visibleCells(for: .year).count == 120)
    }

    @Test("LiveTimer clamps durations and formats MM:SS cleanly")
    func liveTimerFormattingAndBounds() {
        let clamped = LiveTimerProps(title: "Focus", mode: .countdown, defaultSeconds: 99_999, presetSeconds: [0, 300, 1_500, 20_000])
        #expect(clamped.defaultSeconds == 14_400)
        #expect(clamped.presetSeconds == [300, 1_500])
        #expect(LiveTimerProps.formatClock(seconds: 0) == "00:00")
        #expect(LiveTimerProps.formatClock(seconds: 65) == "01:05")
        #expect(LiveTimerProps.formatClock(seconds: 1_500) == "25:00")
        #expect(LiveTimerProps.formatClock(seconds: -5) == "00:00")
    }

    @Test("New 6 themes expose signature texture and heatmap palettes")
    func sixNewThemesExposeVisualTraits() {
        let washi = DesignTokens.resolveTheme(HolmThemeSpec(style: .washiJournal), isDark: false)
        #expect(washi.usesGridPaper)
        #expect(washi.usesTapeBadges)
        #expect(washi.heatmapLevelColors.count == 5)

        let arcade = DesignTokens.resolveTheme(HolmThemeSpec(style: .retroArcade), isDark: true)
        #expect(arcade.usesPixelDots)
        #expect(arcade.heatmapCellCornerRadius == 0)

        let film = DesignTokens.resolveTheme(HolmThemeSpec(style: .filmStudio), isDark: true)
        #expect(film.usesFilmSprockets)

        let zen = DesignTokens.resolveTheme(HolmThemeSpec(style: .botanicalZen), isDark: false)
        #expect(zen.usesPaperDots)

        let blueprint = DesignTokens.resolveTheme(HolmThemeSpec(style: .blueprintArch), isDark: true)
        #expect(blueprint.usesBlueprintGrid)
        #expect(blueprint.heatmapCellCornerRadius == 0)

        let clay = DesignTokens.resolveTheme(HolmThemeSpec(style: .warmClay), isDark: false)
        #expect(clay.usesClayShadow)
        #expect(clay.heatmapCellCornerRadius == 6)

        let eink = DesignTokens.resolveTheme(HolmThemeSpec(style: .einkMono), isDark: false)
        #expect(eink.heatmapLevelColors.count == 5)
    }

    @Test("Time & Rhythm SwiftUI views mount cleanly on macOS")
    @MainActor
    func viewsMountCleanly() async {
        #if os(macOS)
        let heatmap = HolmHeatmapGridView(
            props: HeatmapGridProps(
                title: "Mood",
                days: 28,
                scaleMax: 4,
                cells: [
                    HeatmapCellModel(dateIso: "2026-12-19", count: 1, value: 2, level: 2),
                    HeatmapCellModel(dateIso: "2026-12-20", count: 3, value: 4, level: 4),
                ]
            )
        )
        let timer = HolmLiveTimerView(
            props: LiveTimerProps(title: "Pomodoro", mode: .countdown, defaultSeconds: 1_500)
        )
        let timeline = HolmTimelineView(
            props: TimelineProps(
                dateField: "logged_at",
                entries: [
                    TimelineEntryModel(
                        recordId: "r1",
                        dateLabel: "2026-12-20",
                        title: "Milestone",
                        subtitle: "Notes",
                        badge: "Done",
                        attachmentId: String(repeating: "a", count: 64)
                    )
                ]
            )
        )

        let host = VStack(spacing: 12) {
            heatmap
            timer
            timeline
        }
        .holmTheme(HolmThemeSpec(style: .warmClay))

        let (window, _) = mountForRendering(host, size: CGSize(width: 480, height: 720))
        await pumpRunLoop(0.05)
        window.close()
        #endif
    }
}
