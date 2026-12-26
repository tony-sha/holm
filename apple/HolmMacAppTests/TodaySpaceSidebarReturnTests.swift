#if os(macOS)
import Foundation
import HolmKit
import Testing
@testable import HolmMacApp

/// Thread-safe recorder for the sidebar exit callbacks. The selection binding
/// performs its navigation inside a `Task`, so the counters are lock-guarded.
private final class TodaySidebarExitRecorder: @unchecked Sendable {
    private let lock = NSLock()
    private var selectIslandIDs: [String] = []
    private var leaveTodayCount = 0

    var selectedIDs: [String] { lock.withLock { selectIslandIDs } }
    var leaveCount: Int { lock.withLock { leaveTodayCount } }

    func recordSelectIsland(_ id: String) {
        lock.withLock { selectIslandIDs.append(id) }
    }

    func recordLeaveToday() {
        lock.withLock { leaveTodayCount += 1 }
    }
}

private struct TodayReturnTimeout: Error {}

@Suite("Today Space sidebar exit regression", .serialized)
@MainActor
struct TodaySpaceSidebarReturnTests {
    private func makeSeededModel() async throws -> HolmAppModel {
        let engine = try LiveHolmEngineClient.inMemory()
        _ = try await engine.installBundledSeedsIfEmpty()
        let model = HolmAppModel(
            engineClient: engine,
            shaperLlmClient: SidebarTestLlmClient(responses: [])
        )
        await model.store.loadIslands()
        return model
    }

    private func waitFor(
        timeout: Duration = .seconds(3),
        _ predicate: @MainActor () -> Bool
    ) async throws {
        let deadline = ContinuousClock.now + timeout
        while !predicate() {
            if ContinuousClock.now >= deadline {
                throw TodayReturnTimeout()
            }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    @Test("进入今日空间后点击当前岛行可返回该岛")
    func testClickCurrentIslandWhileTodayActiveReturns() async throws {
        let model = try await makeSeededModel()
        let currentID = try #require(model.store.currentIslandId)
        #expect(model.sidebarSelection == .island(currentID))

        let recorder = TodaySidebarExitRecorder()
        let view = HolmHubListView(
            appModel: model,
            isTodaySpaceActive: true,
            onSelectIsland: { recorder.recordSelectIsland($0) },
            onLeaveTodaySpace: { recorder.recordLeaveToday() }
        )

        // While Today Space is active the getter reports nil even though the model
        // keeps the captured island as current. This is the state that let the old
        // equal-selection guard swallow the deliberate return click.
        #expect(view.macOSSidebarSelection.wrappedValue == nil)

        view.macOSSidebarSelection.wrappedValue = .island(currentID)

        try await waitFor { recorder.selectedIDs == [currentID] }
        #expect(model.store.currentIslandId == currentID)
        #expect(model.sidebarSelection == .island(currentID))
        // Island navigation exits through onSelectIsland; the generic leave hook is
        // not additionally invoked on that branch.
        #expect(recorder.leaveCount == 0)
    }

    @Test("今日空间激活时点击另一座岛会切换并退出")
    func testClickDifferentIslandWhileTodayActiveSwitches() async throws {
        let model = try await makeSeededModel()
        let currentID = try #require(model.store.currentIslandId)
        let otherID = try #require(model.store.islands.map(\.islandId).first { $0 != currentID })

        let recorder = TodaySidebarExitRecorder()
        let view = HolmHubListView(
            appModel: model,
            isTodaySpaceActive: true,
            onSelectIsland: { recorder.recordSelectIsland($0) }
        )

        view.macOSSidebarSelection.wrappedValue = .island(otherID)

        try await waitFor { recorder.selectedIDs.contains(otherID) }
        #expect(model.store.currentIslandId == otherID)
        #expect(model.sidebarSelection == .island(otherID))
    }

    @Test("今日空间未激活时点击当前岛仍为无操作")
    func testClickCurrentIslandWithoutTodayIsNoOp() async throws {
        let model = try await makeSeededModel()
        let currentID = try #require(model.store.currentIslandId)

        let recorder = TodaySidebarExitRecorder()
        let view = HolmHubListView(
            appModel: model,
            isTodaySpaceActive: false,
            onSelectIsland: { recorder.recordSelectIsland($0) },
            onLeaveTodaySpace: { recorder.recordLeaveToday() }
        )

        #expect(view.macOSSidebarSelection.wrappedValue == .island(currentID))
        view.macOSSidebarSelection.wrappedValue = .island(currentID)

        // Allow any erroneously spawned navigation task to run.
        try await Task.sleep(for: .milliseconds(150))
        #expect(recorder.selectedIDs.isEmpty)
        #expect(recorder.leaveCount == 0)
        #expect(model.store.currentIslandId == currentID)
    }

    @Test("今日空间激活时点击新岛草稿行会退出今日空间")
    func testSelectDraftWhileTodayActiveLeavesToday() async throws {
        let model = try await makeSeededModel()
        await model.openShaperForNewIsland()
        let draftID = try #require(model.activeNewIslandDraftId)

        let recorder = TodaySidebarExitRecorder()
        let view = HolmHubListView(
            appModel: model,
            isTodaySpaceActive: true,
            onLeaveTodaySpace: { recorder.recordLeaveToday() }
        )

        view.macOSSidebarSelection.wrappedValue = .newIslandDraft(draftID)

        try await waitFor { recorder.leaveCount == 1 }
    }

    @Test("今日空间激活时绑定到 newIsland 会退出今日空间")
    func testSelectNewIslandBindingWhileTodayActiveLeavesToday() async throws {
        let model = try await makeSeededModel()

        let recorder = TodaySidebarExitRecorder()
        let view = HolmHubListView(
            appModel: model,
            isTodaySpaceActive: true,
            onLeaveTodaySpace: { recorder.recordLeaveToday() }
        )

        view.macOSSidebarSelection.wrappedValue = .newIsland

        try await waitFor { recorder.leaveCount == 1 }
        #expect(model.activeNewIslandDraftId != nil)
    }

    @Test("侧栏新建小岛按钮动作在今日空间激活时退出")
    func testStartNewIslandButtonLeavesToday() async throws {
        let model = try await makeSeededModel()

        let recorder = TodaySidebarExitRecorder()
        let view = HolmHubListView(
            appModel: model,
            isTodaySpaceActive: true,
            onLeaveTodaySpace: { recorder.recordLeaveToday() }
        )

        await view.startNewIslandFromSidebar()

        #expect(recorder.leaveCount == 1)
        #expect(model.activeNewIslandDraftId != nil)
    }

    @Test("非今日空间时新建小岛按钮动作不触发退出回调")
    func testStartNewIslandWithoutTodayDoesNotLeave() async throws {
        let model = try await makeSeededModel()

        let recorder = TodaySidebarExitRecorder()
        let view = HolmHubListView(
            appModel: model,
            isTodaySpaceActive: false,
            onLeaveTodaySpace: { recorder.recordLeaveToday() }
        )

        await view.startNewIslandFromSidebar()

        #expect(recorder.leaveCount == 0)
        #expect(model.activeNewIslandDraftId != nil)
    }
}
#endif
