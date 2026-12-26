import XCTest

@testable import HolmKit

// Item 79: Today Space cross-island context isolation.
//
// These tests prove the real controller state transition (not just UI wiring):
// entering Today Space captures the current island and switches the controller
// to the global nil context; leaving restores it; picking an island from inside
// Today Space wins over the captured return island.
@MainActor
final class TodaySpaceContextIsolationTests: XCTestCase {

    private func makeController() -> AgentTalkController {
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: MockAgentTransport())
        return AgentTalkController(session: session, engine: engine)
    }

    private func waitUntilIdle(_ controller: AgentTalkController, timeout: TimeInterval = 6) async {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if !controller.isRunning { return }
            try? await Task.sleep(for: .milliseconds(20))
        }
        XCTAssertFalse(controller.isRunning, "controller should finish the scripted run")
    }

    func testEnterFromIslandAClearsContextAndLeaveRestoresA() async throws {
        let controller = makeController()

        await controller.switchIsland("island_a")
        XCTAssertEqual(controller.activeIslandId, "island_a")

        let captured = await controller.enterTodaySpaceContext()
        XCTAssertEqual(captured, "island_a")
        XCTAssertTrue(controller.isTodaySpaceContextActive)
        XCTAssertEqual(controller.todaySpaceReturnIslandId, "island_a")
        XCTAssertNil(controller.activeIslandId,
                     "Today Space requests must run in the global (nil) island context")

        await controller.leaveTodaySpaceContext()
        XCTAssertFalse(controller.isTodaySpaceContextActive)
        XCTAssertNil(controller.todaySpaceReturnIslandId)
        XCTAssertEqual(controller.activeIslandId, "island_a",
                       "leaving Today Space must restore the island captured on entry")
    }

    func testEnterFromNilContextRestoresNilOnLeave() async throws {
        let controller = makeController()
        // Fresh controller has no island selected.
        XCTAssertNil(controller.activeIslandId)

        await controller.enterTodaySpaceContext()
        XCTAssertNil(controller.activeIslandId)
        XCTAssertNil(controller.todaySpaceReturnIslandId)

        await controller.leaveTodaySpaceContext()
        XCTAssertNil(controller.activeIslandId)
    }

    func testSelectingIslandBFromTodaySpaceWinsOverCapturedA() async throws {
        let controller = makeController()
        await controller.switchIsland("island_a")
        await controller.enterTodaySpaceContext()
        XCTAssertNil(controller.activeIslandId)

        // The Today Space tile selection goes through the same selection path as
        // the root view: appModel.selectIsland("island_b") -> switchIsland.
        await controller.switchIsland("island_b")
        XCTAssertEqual(controller.activeIslandId, "island_b")

        // The sheet onDismiss / toggle onChange fires after the selection.
        await controller.leaveTodaySpaceContext()
        XCTAssertEqual(controller.activeIslandId, "island_b",
                       "an explicit island chosen inside Today Space must not be clobbered by restore-to-A")
    }

    func testRepeatedEnterKeepsOriginalReturnIsland() async throws {
        let controller = makeController()
        await controller.switchIsland("island_a")
        await controller.enterTodaySpaceContext()
        // A second enter while isolated must not overwrite the captured A with nil.
        await controller.enterTodaySpaceContext()
        XCTAssertEqual(controller.todaySpaceReturnIslandId, "island_a")
        XCTAssertNil(controller.activeIslandId)

        await controller.leaveTodaySpaceContext()
        XCTAssertEqual(controller.activeIslandId, "island_a")
    }

    func testLeaveWithoutEnterIsSafeNoOp() async throws {
        let controller = makeController()
        await controller.switchIsland("island_a")
        await controller.leaveTodaySpaceContext()
        XCTAssertEqual(controller.activeIslandId, "island_a")
        XCTAssertFalse(controller.isTodaySpaceContextActive)
    }

    func testLeaveIsIdempotentAfterDoubleDismissHook() async throws {
        let controller = makeController()
        await controller.switchIsland("island_a")
        await controller.enterTodaySpaceContext()
        await controller.leaveTodaySpaceContext()
        // Both onChange and sheet onDismiss can invoke leave.
        await controller.leaveTodaySpaceContext()
        XCTAssertEqual(controller.activeIslandId, "island_a")
    }

    func testSubmitFromIsolatedTodaySpaceResolvesToNilContext() async throws {
        let controller = makeController()
        await controller.switchIsland("island_a")
        await controller.enterTodaySpaceContext()

        // TodaySpaceView passes islandId: nil; the controller must resolve that
        // against the isolated activeIslandId (nil), not fall back to island A.
        controller.submit(islandId: nil, explicitPrompt: "today space global note")
        XCTAssertEqual(controller.activeIslandId, nil,
                       "submitting from Today Space must keep the global nil context")
        await waitUntilIdle(controller)
    }
}
