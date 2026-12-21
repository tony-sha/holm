import Foundation
import Testing
@testable import HolmKit
import HolmCoreFFI

/// Integration Gate (design §4): the regenerated UniFFI surface carries the Direction 3
/// primitives (`progressBar`, `segmentedControl`) and chart forms (`area`, `pie`,
/// `horizontalBar`). These tests prove `LiveHolmEngineClient` maps every new FFI variant onto
/// the pure-Swift `HolmModels` types with values intact (no dropped fields / options).
@Suite("LiveHolmEngineClient Direction 3 primitive mapping")
struct LivePrimitiveMappingTests {
    @Test("Maps all five chart forms including area, pie and horizontal bar")
    func mapsAllChartForms() {
        #expect(LiveHolmEngineClient.mapChartType(.bar) == .bar)
        #expect(LiveHolmEngineClient.mapChartType(.line) == .line)
        #expect(LiveHolmEngineClient.mapChartType(.area) == .area)
        #expect(LiveHolmEngineClient.mapChartType(.pie) == .pie)
        #expect(LiveHolmEngineClient.mapChartType(.horizontalBar) == .horizontalBar)
    }

    @Test("Maps ProgressBar FFI node onto ProgressBarProps with clamped ratio and tone")
    func mapsProgressBar() {
        let ffi = FfiFlatResolvedNode(
            irNodeId: "progress_water",
            renderId: "progress_water",
            desktopColumn: nil,
            kind: .progressBar(
                label: "今日饮水",
                current: 1500,
                target: 2000,
                ratio: 0.75,
                subtitle: "目标 2000ml",
                showPercentage: true,
                tone: .positive
            ),
            childrenIndices: [],
            diffStatus: nil,
            nodeStyle: nil
        )

        let mapped = LiveHolmEngineClient.mapFlatNode(ffi)
        #expect(mapped.irNodeId == "progress_water")
        guard case let .progressBar(props) = mapped.kind else {
            Issue.record("Expected .progressBar, got \(mapped.kind)")
            return
        }
        #expect(props.label == "今日饮水")
        #expect(props.current == 1500)
        #expect(props.target == 2000)
        #expect(props.ratio == 0.75)
        #expect(props.safeRatio == 0.75)
        #expect(props.subtitle == "目标 2000ml")
        #expect(props.showPercentage == true)
        #expect(props.tone == .positive)
    }

    @Test("Maps an out-of-range ProgressBar ratio through the defensive safeRatio")
    func progressBarSafeRatioDefendsNonFiniteAndOverflow() {
        let overflow = LiveHolmEngineClient.mapFlatNode(
            FfiFlatResolvedNode(
                irNodeId: "p", renderId: "p", desktopColumn: nil,
                kind: .progressBar(
                    label: nil, current: 9, target: 1, ratio: 9,
                    subtitle: nil, showPercentage: false, tone: nil
                ),
                childrenIndices: [], diffStatus: nil, nodeStyle: nil
            )
        )
        guard case let .progressBar(props) = overflow.kind else {
            Issue.record("expected progressBar")
            return
        }
        #expect(props.safeRatio == 1)
        #expect(props.tone == .accent)
        #expect(props.showPercentage == false)
    }

    @Test("Maps SegmentedControl FFI node including every option and current value")
    func mapsSegmentedControl() {
        let ffi = FfiFlatResolvedNode(
            irNodeId: "kind_filter",
            renderId: "kind_filter",
            desktopColumn: nil,
            kind: .segmentedControl(
                stateKey: "kind_filter",
                label: "类型",
                currentValue: "expense",
                options: [
                    FfiSegmentedOption(value: "all", label: "全部", icon: nil),
                    FfiSegmentedOption(value: "expense", label: "支出", icon: "arrow.down"),
                    FfiSegmentedOption(value: "income", label: "收入", icon: nil),
                ]
            ),
            childrenIndices: [],
            diffStatus: nil,
            nodeStyle: nil
        )

        let mapped = LiveHolmEngineClient.mapFlatNode(ffi)
        guard case let .segmentedControl(props) = mapped.kind else {
            Issue.record("Expected .segmentedControl, got \(mapped.kind)")
            return
        }
        #expect(props.stateKey == "kind_filter")
        #expect(props.label == "类型")
        #expect(props.currentValue == "expense")
        #expect(props.options.count == 3)
        #expect(props.options.map(\.value) == ["all", "expense", "income"])
        #expect(props.options[1].label == "支出")
        #expect(props.options[1].icon == "arrow.down")
    }

    @Test("Maps a chart node carrying area/pie/horizontalBar type end to end")
    func mapsNewChartKindsThroughFlatNode() {
        for (ffiType, expected) in [
            (FfiChartType.area, ChartType.area),
            (FfiChartType.pie, ChartType.pie),
            (FfiChartType.horizontalBar, ChartType.horizontalBar),
        ] {
            let node = FfiFlatResolvedNode(
                irNodeId: "chart_x",
                renderId: "chart_x",
                desktopColumn: nil,
                kind: .chart(
                    chartType: ffiType,
                    title: "趋势",
                    yLabel: "金额",
                    thresholdLine: nil,
                    tone: nil,
                    points: []
                ),
                childrenIndices: [],
                diffStatus: nil,
                nodeStyle: nil
            )
            let mapped = LiveHolmEngineClient.mapFlatNode(node)
            guard case let .chart(props) = mapped.kind else {
                Issue.record("expected chart for \(ffiType)")
                continue
            }
            #expect(props.chartType == expected)
        }
    }
}
