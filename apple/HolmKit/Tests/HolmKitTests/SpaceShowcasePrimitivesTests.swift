import Foundation
@testable import HolmKit
import SwiftUI
import XCTest

final class SpaceShowcasePrimitivesTests: XCTestCase {
    func testAttachmentIdValidatorAcceptsOnlyStrictLowercaseHex64() {
        let valid = String(repeating: "a", count: 64)
        XCTAssertTrue(SpaceShowcaseMath.isValidAttachmentId(valid))
        XCTAssertFalse(SpaceShowcaseMath.isValidAttachmentId("holm-media://\(valid)"))
        XCTAssertFalse(SpaceShowcaseMath.isValidAttachmentId(String(repeating: "A", count: 64)))
        XCTAssertFalse(SpaceShowcaseMath.isValidAttachmentId("abc123"))
    }

    func testDeterministicCoverRecipeIsStableAcrossCallsAndThemes() {
        let light = DesignTokens.resolveTheme(HolmThemeSpec(style: .bentoGlass), isDark: false)
        let r1 = SpaceShowcaseMath.coverRecipe(title: "Kind of Blue", seed: "Kind of Blue:Miles Davis", theme: light)
        let r2 = SpaceShowcaseMath.coverRecipe(title: "Kind of Blue", seed: "Kind of Blue:Miles Davis", theme: light)
        XCTAssertEqual(r1, r2)
        XCTAssertEqual(r1.monogram, "K")

        let mono = DesignTokens.resolveTheme(HolmThemeSpec(style: .einkMono), isDark: false)
        let rm = SpaceShowcaseMath.coverRecipe(title: "黑胶唱片", seed: "黑胶唱片:vinyl", theme: mono)
        XCTAssertTrue(rm.isVinylStyle)
        XCTAssertEqual(rm.primaryHex, mono.cardHex)
        XCTAssertEqual(rm.foregroundHex, mono.textPrimaryHex)
    }

    func testKanbanGroupingPreservesEmptyColumnsAndUnexpectedKeys() {
        let cols = [
            KanbanColumnModel(key: "todo", label: "想读", count: 0),
            KanbanColumnModel(key: "reading", label: "在读", count: 0),
            KanbanColumnModel(key: "done", label: "已读", count: 0),
        ]
        let items = [
            KanbanItemModel(columnKey: "reading", recordId: "r1", title: "Book A"),
            KanbanItemModel(columnKey: "archived", recordId: "r2", title: "Book B"),
        ]
        let grouped = SpaceShowcaseMath.groupKanbanItems(columns: cols, items: items)
        XCTAssertEqual(grouped.map(\.column.key), ["todo", "reading", "done", "archived"])
        XCTAssertEqual(grouped[0].items.count, 0)
        XCTAssertEqual(grouped[1].items.count, 1)
        XCTAssertEqual(grouped[1].column.count, 1)
        XCTAssertEqual(grouped[3].items.count, 1)
    }

    func testMakeKanbanMoveInvocationInjectsRecordAndTargetGroup() {
        let base = ActionInvocation(
            actionId: "advance_project",
            args: ["extra": .bool(true), "status": .text("")]
        )
        let moved = SpaceShowcaseMath.makeKanbanMoveInvocation(
            base: base,
            recordId: "rec_42",
            targetGroup: "已完成",
            groupField: "status"
        )
        XCTAssertEqual(moved.actionId, "advance_project")
        XCTAssertEqual(moved.args["record_id"], .text("rec_42"))
        XCTAssertEqual(moved.args["status"], .text("已完成"))
        XCTAssertEqual(moved.args["target_group"], .text("已完成"))
        XCTAssertEqual(moved.args["to_group"], .text("已完成"))
        XCTAssertEqual(moved.args["extra"], .bool(true))

        // Heatmap 365-day switching regression: days=90 with 365 cells shows 28/90/365.
        let cells = (0..<365).map { idx in
            HeatmapCellModel(dateIso: "2026-\(String(format: "%03d", idx))", count: 1, value: 1.0, level: 2)
        }
        let props = HeatmapGridProps(title: "Focus", days: 90, scaleMax: 4.0, cells: cells)
        XCTAssertEqual(props.visibleCells(for: .days28).count, 28)
        XCTAssertEqual(props.visibleCells(for: .days90).count, 90)
        XCTAssertEqual(props.visibleCells(for: .year).count, 365)
    }

    func testQuadrantProjectionClampsNonFiniteAndInvertsY() {
        let size = CGSize(width: 244, height: 244)
        let center = SpaceShowcaseMath.projectQuadrantPoint(xNorm: .nan, yNorm: .infinity, in: size, padding: 22)
        XCTAssertEqual(center.x, 122, accuracy: 0.01)
        XCTAssertEqual(center.y, 122, accuracy: 0.01)

        let topRight = SpaceShowcaseMath.projectQuadrantPoint(xNorm: 1.5, yNorm: 2.0, in: size, padding: 22)
        XCTAssertEqual(topRight.x, 222, accuracy: 0.01)
        XCTAssertEqual(topRight.y, 22, accuracy: 0.01)
    }

    func testAllTwelveThemesResolveCleanlyForCoverRecipes() {
        for style in HolmThemeStyle.allCases {
            for isDark in [false, true] {
                let theme = DesignTokens.resolveTheme(HolmThemeSpec(style: style), isDark: isDark)
                let recipe = SpaceShowcaseMath.coverRecipe(title: "Album", seed: "Album:Artist", theme: theme)
                XCTAssertFalse(recipe.primaryHex.isEmpty)
                XCTAssertFalse(recipe.foregroundHex.isEmpty)
            }
        }
    }

    @MainActor
    func testViewsInstantiateCleanlyWithEmptyAndPopulatedData() {
        let cover = HolmCoverShelfView(columns: 4, items: [
            CoverItemModel(recordId: "1", title: "Kind of Blue", subtitle: "Miles Davis", badge: "5.0★", progress: 0.8),
        ])
        XCTAssertNotNil(cover.body)

        let kanban = HolmKanbanBoardView(
            columns: [KanbanColumnModel(key: "todo", label: "待办", count: 1)],
            items: [KanbanItemModel(columnKey: "todo", recordId: "1", title: "整理黑胶")],
            onMove: ActionInvocation(actionId: "move_status")
        )
        XCTAssertNotNil(kanban.body)

        let quadrant = HolmQuadrantBoardView(
            label: "情绪四象限",
            points: [QuadrantPointModel(recordId: "1", label: "早间咖啡", xNorm: 0.8, yNorm: 0.7, rawX: 80, rawY: 70)]
        )
        XCTAssertNotNil(quadrant.body)
    }
}
