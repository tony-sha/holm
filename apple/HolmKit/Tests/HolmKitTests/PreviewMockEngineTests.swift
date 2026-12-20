import Foundation
import Testing
@testable import HolmKit

@Suite("PreviewMockEngineClient & Seed Island Integration Tests")
struct PreviewMockEngineTests {
    @Test("3 seed islands render with distinct renderIds sharing irNodeId on list rows")
    func testSeedIslandsAndRenderIdSeparation() async throws {
        let engine = PreviewMockEngineClient()
        let islands = try await engine.listIslands()
        #expect(islands.map(\.islandId) == ["caffeine_tracker", "daily_ledger", "habit_pulse"])

        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tz = Int32(TimeZone.current.secondsFromGMT())

        let arena = try await engine.loadIslandSnapshot(
            islandId: "caffeine_tracker",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: nowMs,
            tzOffsetSecs: tz
        )
        let rowNodes = arena.nodes.filter {
            if case .recordRow = $0.kind { return true }
            return false
        }
        #expect(rowNodes.count == 3)
        #expect(Set(rowNodes.map(\.irNodeId)) == ["caffeine_row"])
        #expect(Set(rowNodes.map(\.renderId)).count == 3)
    }

    @Test("Caffeine form validation rejects invalid input and accepts valid submission")
    func testCaffeineFormValidationAndInsert() async throws {
        let engine = PreviewMockEngineClient()
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tz = Int32(TimeZone.current.secondsFromGMT())

        let invalid = try await engine.executeAction(
            islandId: "caffeine_tracker",
            actionId: "save_intake",
            args: [:],
            formDraft: ["drink": .text(""), "mg": .int(0)],
            viewId: "add_intake",
            params: [:],
            viewState: [:],
            nowMs: nowMs,
            tzOffsetSecs: tz
        )
        #expect(invalid.fieldErrors.count == 2)
        #expect(invalid.navigation == nil)

        let valid = try await engine.executeAction(
            islandId: "caffeine_tracker",
            actionId: "save_intake",
            args: [:],
            formDraft: ["drink": .text("冷萃咖啡"), "mg": .int(180)],
            viewId: "add_intake",
            params: [:],
            viewState: [:],
            nowMs: nowMs,
            tzOffsetSecs: tz
        )
        #expect(valid.fieldErrors.isEmpty)
        #expect(valid.navigation == .dismiss)
        #expect(try await engine.listIslands().first { $0.islandId == "caffeine_tracker" }?.recordCount == 4)
    }

    @Test("Habit pulse toggles today checkin and Time Machine rollback preserves records")
    func testHabitToggleAndTimeMachineRollback() async throws {
        let engine = PreviewMockEngineClient()
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tz = Int32(TimeZone.current.secondsFromGMT())

        let checkedIn = try await engine.executeAction(
            islandId: "habit_pulse",
            actionId: "toggle_today_checkin",
            args: [:],
            formDraft: [:],
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: nowMs,
            tzOffsetSecs: tz
        )
        #expect(checkedIn.toast?.message.contains("成功") == true)

        let revisionsBefore = try await engine.listRevisions(islandId: "caffeine_tracker")
        #expect(revisionsBefore.count == 2)

        let rollbackRev = try await engine.rollbackToRevision(islandId: "caffeine_tracker", revId: "rev_caf_001")
        #expect(rollbackRev.schemaRev == 3)
        #expect(rollbackRev.isHead)

        let json = try await engine.exportIslandJson(islandId: "caffeine_tracker")
        #expect(json.contains("手冲美式"))
        #expect(json.contains("rev_caf_001"))
    }
}
