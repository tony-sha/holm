import Foundation
import Testing
@testable import HolmWidgetShared

@Suite("HolmWidgetShared")
struct HolmWidgetSharedTests {
    @Test("Snapshot round-trips atomically and stays within 64 KiB budget")
    func snapshotRoundTripAndBudget() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-widget-shared-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let largeMetrics = [
            WidgetMetricItem(label: "今日", value: "3", subtitle: "目标 4", toneName: "positive"),
            WidgetMetricItem(label: "连击", value: "12 天", subtitle: "稳定", toneName: "accent"),
            WidgetMetricItem(label: "被截断", value: "999", subtitle: "应丢弃", toneName: "neutral"),
        ]
        let actions = (0..<5).map { idx in
            WidgetQuickAction(
                id: "act_\(idx)",
                label: "动作 \(idx)",
                actionId: "quick_log",
                icon: "plus.circle"
            )
        }
        let pinned = WidgetIslandSummary(
            id: "habit_pulse",
            name: "习惯脉搏",
            icon: "sparkles",
            accent: "teal",
            pillText: "3/4",
            metrics: largeMetrics,
            progress: WidgetProgressItem(label: "进度", ratio: 1.8, subtitle: "100%"),
            quickActions: actions
        )
        let recent = (0..<6).map { idx in
            WidgetIslandSummary(
                id: "island_\(idx)",
                name: String(repeating: "岛", count: 80),
                pillText: String(repeating: "x", count: 40)
            )
        }

        let snapshot = WidgetSnapshot(
            updatedAtMs: 1_765_000_000_000,
            pinnedIsland: pinned,
            recentIslands: recent
        )

        #expect(snapshot.pinnedIsland?.metrics.count == 2)
        #expect(snapshot.pinnedIsland?.quickActions.count == 3)
        #expect(snapshot.pinnedIsland?.progress?.ratio == 1.0)
        #expect(snapshot.recentIslands.count == 3)

        let written = WidgetSnapshotWriter.writeSnapshot(
            snapshot,
            to: dir,
            reloadTimelines: false
        )
        #expect(written)

        let loaded = WidgetSnapshotWriter.readSnapshot(from: dir)
        #expect(loaded == snapshot)

        let encoded = try snapshot.fittingByteBudget()
        #expect(encoded.count <= WidgetSnapshot.maxEncodedBytes)
    }

    @Test("Pending action queue is idempotent by opId and drains cleanly")
    func pendingActionQueueIdempotency() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-widget-queue-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let first = PendingWidgetAction(
            opId: "op-1",
            islandId: "daily_ledger",
            actionId: "quick_add",
            args: ["amount": "32"],
            quickNote: "美式 32 元",
            createdAtMs: 100
        )
        let duplicate = PendingWidgetAction(
            opId: "op-1",
            islandId: "daily_ledger",
            actionId: "quick_add",
            quickNote: "重复项",
            createdAtMs: 101
        )
        let second = PendingWidgetAction(
            opId: "op-2",
            islandId: "habit_pulse",
            actionId: "check_in",
            createdAtMs: 102
        )

        #expect(WidgetSnapshotWriter.enqueuePendingAction(first, in: dir))
        #expect(WidgetSnapshotWriter.enqueuePendingAction(duplicate, in: dir))
        #expect(WidgetSnapshotWriter.enqueuePendingAction(second, in: dir))

        let drained = WidgetSnapshotWriter.drainPendingActions(from: dir)
        #expect(drained.count == 2)
        #expect(drained[0].opId == "op-1")
        #expect(drained[0].quickNote == "美式 32 元")
        #expect(drained[1].opId == "op-2")

        // Second drain returns empty.
        #expect(WidgetSnapshotWriter.drainPendingActions(from: dir).isEmpty)
    }

    @Test("Missing App Group gracefully returns nil/false without throwing")
    func missingContainerGracefulFallback() {
        let nonexistent = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-missing-\(UUID().uuidString)", isDirectory: true)
        #expect(WidgetSnapshotWriter.readSnapshot(from: nonexistent) == nil)
        #expect(WidgetSnapshotWriter.drainPendingActions(from: nonexistent).isEmpty)
    }

    @Test("Progress item clamps NaN and infinity safely")
    func progressClamping() {
        #expect(WidgetProgressItem(ratio: .nan).ratio == 0)
        #expect(WidgetProgressItem(ratio: .infinity).ratio == 0)
        #expect(WidgetProgressItem(ratio: -0.5).ratio == 0)
        #expect(WidgetProgressItem(ratio: 2.5).ratio == 1)
    }

    @Test("Deep link URLs encode island and quick-log parameters")
    func deepLinkBuilders() {
        let openURL = WidgetDeepLink.openIslandURL(islandId: "habit_pulse")
        #expect(openURL?.absoluteString == "holm://island/habit_pulse")

        let viewURL = WidgetDeepLink.openIslandURL(islandId: "habit_pulse", viewId: "stats")
        #expect(viewURL?.absoluteString == "holm://island/habit_pulse?view=stats")

        let quickURL = WidgetDeepLink.quickLogURL(islandId: "daily_ledger", actionId: "add", note: "咖啡 28")
        #expect(quickURL?.scheme == "holm")
        #expect(quickURL?.host == "island")
        #expect(quickURL?.path == "/daily_ledger/quick-log")
    }

    @Test("P1-3: Quick-note-only pending action persists and drains intact for replay")
    func quickNoteOnlyActionPersistsAndDrains() {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-widget-qn-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let noteAction = PendingWidgetAction(
            opId: "qn-001",
            islandId: "caffeine_tracker",
            actionId: nil,
            args: [:],
            quickNote: "冰美式 120mg"
        )
        #expect(WidgetSnapshotWriter.enqueuePendingAction(noteAction, in: dir))
        let drained = WidgetSnapshotWriter.drainPendingActions(from: dir)
        #expect(drained.count == 1)
        #expect(drained.first?.actionId == nil)
        #expect(drained.first?.quickNote == "冰美式 120mg")
        #expect(drained.first?.islandId == "caffeine_tracker")
    }
}
