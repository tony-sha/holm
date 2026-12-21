import Foundation
import Testing
@testable import HolmKit

private actor MockReminderEngine: ReminderEngineProtocol {
    var scheduled: [ScheduledReminder] = []
    var triggered: [TriggeredReminder] = []
    var prefs: [String: IslandReminderPrefs] = [:]
    var summaries: [String: [ReminderSpecSummary]] = [:]
    var fireLogs: [String: [ReminderFireLogRecord]] = [:]
    var lastTZOffsetSecs: Int32?
    var lastNowMs: Int64?

    func setScheduled(_ items: [ScheduledReminder]) {
        scheduled = items
    }

    func setTriggered(_ items: [TriggeredReminder]) {
        triggered = items
    }

    func computeReminderSchedule(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        horizonDays: UInt32
    ) async throws -> [ScheduledReminder] {
        lastNowMs = nowMs
        lastTZOffsetSecs = tzOffsetSecs
        return scheduled
    }

    func evaluateThresholdReminders(
        islandId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [TriggeredReminder] {
        lastNowMs = nowMs
        lastTZOffsetSecs = tzOffsetSecs
        return triggered.filter { $0.islandId == islandId }
    }

    func getReminderPrefs(scopeId: String) async throws -> IslandReminderPrefs {
        prefs[scopeId] ?? IslandReminderPrefs(scopeId: scopeId)
    }

    func setReminderPrefs(
        scopeId: String,
        enabled: Bool,
        quietStartMin: Int32?,
        quietEndMin: Int32?,
        nowMs: Int64
    ) async throws {
        prefs[scopeId] = IslandReminderPrefs(
            scopeId: scopeId,
            enabled: enabled,
            quietStartMin: quietStartMin,
            quietEndMin: quietEndMin,
            updatedAtMs: nowMs
        )
    }

    func listIslandReminders(islandId: String) async throws -> [ReminderSpecSummary] {
        summaries[islandId] ?? []
    }

    func listReminderFireLog(islandId: String, limit: UInt32) async throws -> [ReminderFireLogRecord] {
        Array((fireLogs[islandId] ?? []).prefix(Int(limit)))
    }
}

private actor MockLocalNotificationCenter: LocalNotificationCentering {
    nonisolated let isAvailable: Bool = true
    var status: ReminderPermissionStatus = .authorized
    var requestAuthorizationCalls = 0
    var requestsByID: [String: LocalNotificationRequest] = [:]
    var removedPendingIDs: [[String]] = []
    var nonHolmPendingIDs: Set<String> = []

    func seedPending(identifier: String, fireAtMs: Int64 = 1_000) {
        if identifier.hasPrefix(ReminderConstants.identifierPrefix) {
            requestsByID[identifier] = LocalNotificationRequest(
                identifier: identifier,
                title: "Seed",
                body: "",
                fireAtMs: fireAtMs,
                userInfo: [:],
                deepLinkURL: ""
            )
        } else {
            nonHolmPendingIDs.insert(identifier)
        }
    }

    func authorizationStatus() async -> ReminderPermissionStatus {
        status
    }

    func requestAuthorization() async -> Bool {
        requestAuthorizationCalls += 1
        status = .authorized
        return true
    }

    func pendingIdentifiers() async -> [String] {
        Array(requestsByID.keys).sorted() + Array(nonHolmPendingIDs).sorted()
    }

    func add(_ request: LocalNotificationRequest) async throws {
        requestsByID[request.identifier] = request
    }

    func removePending(identifiers: [String]) async {
        removedPendingIDs.append(identifiers)
        for id in identifiers {
            requestsByID.removeValue(forKey: id)
        }
    }

    func removeDelivered(identifiers: [String]) async {}
}

@Suite("Local Reminders (WS-C)")
struct RemindersTests {
    @Test("Bundle guard safely skips UNUserNotificationCenter outside .app bundles")
    func bundleGuardPreventsCrashInSwiftTest() async {
        #expect(!NotificationBundleGuard.isAppBundleEnvironment(
            bundleURL: URL(fileURLWithPath: "/usr/bin/swift-test"),
            bundleIdentifier: "app.holm.tests"
        ))
        #expect(!NotificationBundleGuard.isAppBundleEnvironment(
            bundleURL: URL(fileURLWithPath: "/Applications/Holm.app"),
            bundleIdentifier: nil
        ))
        #expect(!NotificationBundleGuard.isAppBundleEnvironment(
            bundleURL: URL(fileURLWithPath: "/Applications/Holm.app"),
            bundleIdentifier: "   "
        ))
        #expect(NotificationBundleGuard.isAppBundleEnvironment(
            bundleURL: URL(fileURLWithPath: "/Applications/Holm.app"),
            bundleIdentifier: "app.holm.macos"
        ))

        let defaultCenter = NotificationBundleGuard.makeDefaultCenter()
        #expect(!defaultCenter.isAvailable)
        #expect(await defaultCenter.authorizationStatus() == .unavailable)
        #expect(await defaultCenter.requestAuthorization() == false)
        #expect(await defaultCenter.pendingIdentifiers().isEmpty)

        // Direct initialization must also remain safe in non-.app test processes.
        let systemCenter = SystemLocalNotificationCenter()
        #expect(!systemCenter.isAvailable)
        #expect(await systemCenter.authorizationStatus() == .unavailable)
    }

    @Test("Deep link round-trip parses island and view with encoding")
    func deepLinkRoundTrip() {
        let link = ReminderDeepLink(islandId: "reading notes", viewId: "stats")
        let url = link.url
        #expect(url != nil)
        #expect(ReminderDeepLink.parse(url!) == link)

        let defaultHome = ReminderDeepLink.parse(URL(string: "holm://island/habits")!)
        #expect(defaultHome == ReminderDeepLink(islandId: "habits", viewId: "home"))

        #expect(ReminderDeepLink.parse(URL(string: "https://example.com/island/habits")!) == nil)
        #expect(ReminderDeepLink.parse(URL(string: "holm://other/habits")!) == nil)
        #expect(ReminderDeepLink.parse(URL(string: "holm://island/")!) == nil)

        let fromUserInfo = ReminderDeepLink.parse(userInfo: [
            ReminderConstants.userInfoIslandIdKey: "budget",
            ReminderConstants.userInfoViewIdKey: "detail",
        ])
        #expect(fromUserInfo == ReminderDeepLink(islandId: "budget", viewId: "detail"))
    }

    @Test("Reconcile adds new reminders, removes deleted-island stale IDs, and keeps non-Holm IDs")
    @MainActor
    func reconcileDiffAndCleanup() async {
        let engine = MockReminderEngine()
        let center = MockLocalNotificationCenter()
        await center.seedPending(identifier: "holm.rem.stale_deleted_island")
        await center.seedPending(identifier: "other.app.keep_me")

        let itemA = ScheduledReminder(
            identifier: "holm.rem.aaa",
            dedupKey: "aaa",
            islandId: "habits",
            reminderId: "morning",
            title: "Morning",
            body: "Check in",
            targetViewId: "home",
            deepLinkURL: "holm://island/habits?view=home",
            fireAtMs: 2_000_000,
            windowBucket: "recurring:2026-12-22T09:00"
        )
        await engine.setScheduled([itemA])

        let scheduler = ReminderScheduler(
            engine: engine,
            notificationCenter: center,
            clock: { Date(timeIntervalSince1970: 1_000) },
            timeZoneProvider: { TimeZone(secondsFromGMT: 8 * 3600)! },
            isIOSQuotaEnforced: false
        )

        let report1 = await scheduler.reconcile(reason: .appLaunch)
        #expect(report1.addedCount == 1)
        #expect(report1.removedIdentifiers == ["holm.rem.stale_deleted_island"])
        #expect(await center.requestAuthorizationCalls == 0)

        let pendingAfterAdd = await center.pendingIdentifiers()
        #expect(pendingAfterAdd.contains("holm.rem.aaa"))
        #expect(pendingAfterAdd.contains("other.app.keep_me"))
        #expect(!pendingAfterAdd.contains("holm.rem.stale_deleted_island"))

        // Simulate deleting the island -> empty schedule clears `holm.rem.aaa`.
        await engine.setScheduled([])
        let report2 = await scheduler.handleIslandDeleted(islandId: "habits")
        #expect(report2.scheduledCount == 0)
        #expect(report2.removedIdentifiers == ["holm.rem.aaa"])
        let pendingAfterDelete = await center.pendingIdentifiers()
        #expect(pendingAfterDelete == ["other.app.keep_me"])
    }

    @Test("Reconcile updates fire time on timezone shift and enforces iOS 64-item quota")
    @MainActor
    func reconcileTimeZoneUpdateAndIOSQuota() async {
        let engine = MockReminderEngine()
        let center = MockLocalNotificationCenter()

        // Seed 70 reminders; iOS quota should keep only the 64 soonest.
        let many = (0..<70).map { idx in
            ScheduledReminder(
                identifier: String(format: "holm.rem.%03d", idx),
                dedupKey: String(format: "%03d", idx),
                islandId: "habits",
                reminderId: "r\(idx)",
                title: "R\(idx)",
                body: "",
                targetViewId: "home",
                deepLinkURL: "holm://island/habits?view=home",
                fireAtMs: Int64(10_000 + (69 - idx) * 1_000),
                windowBucket: "recurring:idx-\(idx)"
            )
        }
        await engine.setScheduled(many)

        final class MutableTZBox: @unchecked Sendable {
            var tz: TimeZone = TimeZone(secondsFromGMT: 8 * 3600)!
        }
        let tzBox = MutableTZBox()
        let scheduler = ReminderScheduler(
            engine: engine,
            notificationCenter: center,
            clock: { Date(timeIntervalSince1970: 1) },
            timeZoneProvider: { tzBox.tz },
            isIOSQuotaEnforced: true
        )

        let first = await scheduler.reconcile(reason: .manual)
        #expect(first.totalDesiredCount == 70)
        #expect(first.scheduledCount == 64)
        #expect(first.truncatedByQuota == 6)
        #expect(first.addedCount == 64)
        #expect(scheduler.scheduledReminders.first?.fireAtMs == 10_000)

        // Shift TZ and update fireAtMs for the first item -> triggers update, not duplicate add.
        tzBox.tz = TimeZone(secondsFromGMT: 9 * 3600)!
        let shifted = many.map { item in
            ScheduledReminder(
                identifier: item.identifier,
                dedupKey: item.dedupKey,
                islandId: item.islandId,
                reminderId: item.reminderId,
                title: item.title,
                body: item.body,
                targetViewId: item.targetViewId,
                deepLinkURL: item.deepLinkURL,
                fireAtMs: item.fireAtMs - 3_600,
                windowBucket: item.windowBucket
            )
        }
        await engine.setScheduled(shifted)
        let second = await scheduler.reconcile(reason: .timeZoneChanged)
        #expect(second.updatedCount == 64)
        #expect(second.addedCount == 0)
        #expect(await engine.lastTZOffsetSecs == 9 * 3600)
    }

    @Test("Mutation threshold evaluation schedules deferred quiet-hour alerts and handles deep-link tap")
    @MainActor
    func thresholdAndDeepLinkNavigation() async {
        let engine = MockReminderEngine()
        let center = MockLocalNotificationCenter()
        await engine.setTriggered([
            TriggeredReminder(
                identifier: "holm.rem.th1",
                dedupKey: "th1",
                islandId: "budget",
                reminderId: "cap",
                title: "Over Budget",
                body: "Reached 850",
                targetViewId: "summary",
                deepLinkURL: "holm://island/budget?view=summary",
                firedAtMs: 5_000,
                deliverAtMs: 50_000,
                windowBucket: "threshold:2026-12-21",
                metricValue: 850,
                threshold: 800,
                operatorKind: .gte,
                deferredByQuietHours: true
            )
        ])

        var navigated: ReminderDeepLink?
        let scheduler = ReminderScheduler(
            engine: engine,
            notificationCenter: center,
            clock: { Date(timeIntervalSince1970: 5) },
            timeZoneProvider: { TimeZone(secondsFromGMT: 0)! },
            onNavigate: { navigated = $0 }
        )

        let triggered = await scheduler.handleMutation(islandId: "budget")
        #expect(triggered.count == 1)
        let thresholdId = "\(ReminderConstants.thresholdIdentifierPrefix)budget.th1"
        let stored = await center.requestsByID[thresholdId]
        #expect(stored?.fireAtMs == 50_000)

        // Deferred threshold notification must survive scheduled-plan reconciliation.
        _ = await scheduler.reconcile(reason: .manual)
        let stillPending = await center.pendingIdentifiers()
        #expect(stillPending.contains(thresholdId))

        // Deleting an unrelated island keeps budget's threshold alert intact.
        _ = await scheduler.handleIslandDeleted(islandId: "habits")
        let afterOtherDelete = await center.pendingIdentifiers()
        #expect(afterOtherDelete.contains(thresholdId))

        // Deleting budget removes both scheduled and deferred threshold alerts for budget.
        _ = await scheduler.handleIslandDeleted(islandId: "budget")
        let afterBudgetDelete = await center.pendingIdentifiers()
        #expect(!afterBudgetDelete.contains(thresholdId))

        let parsed = scheduler.handleNotificationResponse(userInfo: [
            ReminderConstants.userInfoDeepLinkKey: "holm://island/budget?view=summary"
        ])
        #expect(parsed == ReminderDeepLink(islandId: "budget", viewId: "summary"))
        #expect(navigated == parsed)
        #expect(scheduler.consumePendingDeepLink() == parsed)
        #expect(scheduler.pendingDeepLink == nil)
    }

    @Test("ReminderSettingsView constructs cleanly in EN and zh-Hans")
    @MainActor
    func reminderSettingsViewSmoke() {
        let engine = MockReminderEngine()
        let scheduler = ReminderScheduler(engine: engine)
        _ = ReminderSettingsView(
            engine: engine,
            scheduler: scheduler,
            islandId: "habits",
            islandName: "Habits",
            language: .en
        )
        _ = ReminderSettingsView(
            engine: engine,
            scheduler: scheduler,
            islandId: nil,
            islandName: nil,
            language: .zhHans
        )
    }
}
