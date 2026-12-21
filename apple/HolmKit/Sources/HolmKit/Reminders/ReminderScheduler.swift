import Foundation
import Observation
import OSLog

/// Coordinates local declarative reminder scheduling, threshold alerts, full-diff reconciliation,
/// timezone change rescheduling, and deep-link navigation.
@MainActor
@Observable
public final class ReminderScheduler {
    private static let logger = Logger(subsystem: "app.holm.reminders", category: "ReminderScheduler")

    public private(set) var permissionStatus: ReminderPermissionStatus = .notDetermined
    public private(set) var scheduledReminders: [ScheduledReminder] = []
    public private(set) var lastReconcileReport: ReminderReconcileReport?
    public private(set) var pendingDeepLink: ReminderDeepLink?
    public private(set) var lastErrorMessage: String?

    public var onNavigate: ((ReminderDeepLink) -> Void)?

    private let engine: any ReminderEngineProtocol
    private let notificationCenter: any LocalNotificationCentering
    private let clock: @Sendable () -> Date
    private let timeZoneProvider: @Sendable () -> TimeZone
    private let isIOSQuotaEnforced: Bool
    private let horizonDays: UInt32
    private var lastScheduledFireTimes: [String: Int64] = [:]
    private var thresholdIdentifiersByIsland: [String: Set<String>] = [:]
    private var routineIdentifiersByIsland: [String: Set<String>] = [:]
    private var timeZoneObserver: (any NSObjectProtocol)?

    #if os(iOS)
    public static let defaultIOSQuotaEnforced = true
    #else
    public static let defaultIOSQuotaEnforced = false
    #endif

    public init(
        engine: any ReminderEngineProtocol,
        notificationCenter: any LocalNotificationCentering = NotificationBundleGuard.makeDefaultCenter(),
        clock: @escaping @Sendable () -> Date = { Date() },
        timeZoneProvider: @escaping @Sendable () -> TimeZone = { TimeZone.current },
        isIOSQuotaEnforced: Bool = ReminderScheduler.defaultIOSQuotaEnforced,
        horizonDays: UInt32 = ReminderConstants.defaultHorizonDays,
        onNavigate: ((ReminderDeepLink) -> Void)? = nil
    ) {
        self.engine = engine
        self.notificationCenter = notificationCenter
        self.clock = clock
        self.timeZoneProvider = timeZoneProvider
        self.isIOSQuotaEnforced = isIOSQuotaEnforced
        self.horizonDays = min(max(horizonDays, 1), ReminderConstants.maxHorizonDays)
        self.onNavigate = onNavigate
    }

    public var isNotificationCenterAvailable: Bool {
        notificationCenter.isAvailable
    }

    /// Refreshes the cached notification permission state without prompting the user.
    public func refreshPermissionStatus() async {
        permissionStatus = await notificationCenter.authorizationStatus()
    }

    /// Requests notification authorization on demand (only call from explicit user action).
    @discardableResult
    public func requestAuthorizationIfNeeded() async -> Bool {
        let current = await notificationCenter.authorizationStatus()
        permissionStatus = current
        if current == .authorized || current == .provisional {
            return true
        }
        if current == .denied || current == .unavailable {
            return false
        }
        let granted = await notificationCenter.requestAuthorization()
        permissionStatus = await notificationCenter.authorizationStatus()
        return granted
    }

    /// Recomputes the full desired reminder plan from Rust Core and diffs it against pending OS
    /// notifications, removing every stale Holm identifier (deleted islands, disabled rules,
    /// changed switches, quiet-hours shifts, or timezone changes).
    @discardableResult
    public func reconcile(reason: ReminderReconcileReason = .manual) async -> ReminderReconcileReport {
        let now = clock()
        let nowMs = Int64(now.timeIntervalSince1970 * 1000.0)
        let tzOffsetSecs = Int32(timeZoneProvider().secondsFromGMT(for: now))

        let desiredAll: [ScheduledReminder]
        do {
            desiredAll = try await engine.computeReminderSchedule(
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                horizonDays: horizonDays
            )
            lastErrorMessage = nil
        } catch {
            Self.logger.error("Failed to compute reminder schedule: \(error.localizedDescription, privacy: .public)")
            lastErrorMessage = error.localizedDescription
            let emptyReport = ReminderReconcileReport(
                reason: reason,
                totalDesiredCount: 0,
                scheduledCount: scheduledReminders.count,
                addedCount: 0,
                updatedCount: 0,
                removedIdentifiers: [],
                truncatedByQuota: 0
            )
            lastReconcileReport = emptyReport
            return emptyReport
        }

        let sortedDesired = desiredAll.sorted { lhs, rhs in
            if lhs.fireAtMs != rhs.fireAtMs { return lhs.fireAtMs < rhs.fireAtMs }
            return lhs.identifier < rhs.identifier
        }

        // Deduplicate by identifier keeping the earliest upcoming fire time.
        // Rust's `compute_reminder_schedule` emits recurring `holm.rem.routine.<id>` entries
        // with a shared identifier across days in the horizon, so deduplicating here prevents
        // duplicate-key traps while ensuring the next scheduled run stays intact.
        var seenDesiredIdentifiers: Set<String> = []
        var uniqueDesired: [ScheduledReminder] = []
        uniqueDesired.reserveCapacity(sortedDesired.count)
        for item in sortedDesired {
            if seenDesiredIdentifiers.insert(item.identifier).inserted {
                uniqueDesired.append(item)
            }
        }

        let quota = isIOSQuotaEnforced ? ReminderConstants.iosPendingQuota : uniqueDesired.count
        let desired = Array(uniqueDesired.prefix(quota))
        let truncated = max(0, uniqueDesired.count - desired.count)
        let desiredByID = Dictionary(uniqueKeysWithValues: desired.map { ($0.identifier, $0) })

        let existingPending = await notificationCenter.pendingIdentifiers()
        // Exclude dedicated threshold identifiers (`holm.rem.thr.`) so scheduled-plan reconciliation
        // never cancels deferred quiet-hours threshold alerts; island deletion cleans them explicitly.
        // Routine reminders (`holm.rem.routine.*`) are intentionally included here because Rust's
        // `list_scheduled_reminders` / `compute_reminder_schedule` merges all enabled schedule
        // routines into `desiredAll` — active routines are preserved and deleted-island/disabled
        // routines are automatically removed.
        let existingHolm = existingPending.filter {
            $0.hasPrefix(ReminderConstants.identifierPrefix)
                && !$0.hasPrefix(ReminderConstants.thresholdIdentifierPrefix)
        }
        let existingHolmSet = Set(existingHolm)

        let removed = existingHolm.filter { desiredByID[$0] == nil }.sorted()
        if !removed.isEmpty {
            await notificationCenter.removePending(identifiers: removed)
            for id in removed {
                lastScheduledFireTimes.removeValue(forKey: id)
                if id.hasPrefix(ReminderConstants.routineIdentifierPrefix) {
                    for (islandId, var set) in routineIdentifiersByIsland where set.contains(id) {
                        set.remove(id)
                        routineIdentifiersByIsland[islandId] = set.isEmpty ? nil : set
                    }
                }
            }
        }

        var addedCount = 0
        var updatedCount = 0
        for item in desired {
            if item.identifier.hasPrefix(ReminderConstants.routineIdentifierPrefix),
               item.islandId != ReminderConstants.globalScopeId {
                routineIdentifiersByIsland[item.islandId, default: []].insert(item.identifier)
            }
            let isExisting = existingHolmSet.contains(item.identifier)
            let previousFireAt = lastScheduledFireTimes[item.identifier]
            let needsSchedule = !isExisting || previousFireAt != item.fireAtMs

            guard needsSchedule else { continue }
            do {
                try await notificationCenter.add(.from(scheduled: item))
                lastScheduledFireTimes[item.identifier] = item.fireAtMs
                if isExisting {
                    updatedCount += 1
                } else {
                    addedCount += 1
                }
            } catch {
                Self.logger.error("Failed to schedule reminder \(item.identifier, privacy: .public): \(error.localizedDescription, privacy: .public)")
                lastErrorMessage = error.localizedDescription
            }
        }

        scheduledReminders = desired
        let report = ReminderReconcileReport(
            reason: reason,
            totalDesiredCount: uniqueDesired.count,
            scheduledCount: desired.count,
            addedCount: addedCount,
            updatedCount: updatedCount,
            removedIdentifiers: removed,
            truncatedByQuota: truncated
        )
        lastReconcileReport = report
        return report
    }

    /// Evaluates local threshold reminders immediately after a successful, non-dry-run island mutation.
    @discardableResult
    public func handleMutation(islandId: String) async -> [TriggeredReminder] {
        let now = clock()
        let nowMs = Int64(now.timeIntervalSince1970 * 1000.0)
        let tzOffsetSecs = Int32(timeZoneProvider().secondsFromGMT(for: now))

        do {
            let triggered = try await engine.evaluateThresholdReminders(
                islandId: islandId,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            for item in triggered {
                let req = LocalNotificationRequest.from(triggered: item, nowMs: nowMs)
                try await notificationCenter.add(req)
                lastScheduledFireTimes[req.identifier] = req.fireAtMs
                thresholdIdentifiersByIsland[item.islandId, default: []].insert(req.identifier)
            }
            lastErrorMessage = nil
            return triggered
        } catch {
            Self.logger.error("Failed to evaluate threshold reminders for \(islandId, privacy: .public): \(error.localizedDescription, privacy: .public)")
            lastErrorMessage = error.localizedDescription
            return []
        }
    }

    /// Reconciles pending notifications immediately after creating, toggling, updating, or deleting
    /// a local proactive agent routine so OS notifications match Rust's `list_scheduled_reminders`.
    @discardableResult
    public func handleRoutineChanged(routineId: String) async -> ReminderReconcileReport {
        await reconcile(reason: .routineChanged(routineId))
    }

    /// Reconciles pending notifications after an island is deleted, clearing scheduled
    /// (`holm.rem.`), island-scoped routine (`holm.rem.routine.*`), and deferred threshold
    /// (`holm.rem.thr.<islandId>.`) reminders for that island while preserving global routines.
    @discardableResult
    public func handleIslandDeleted(islandId: String) async -> ReminderReconcileReport {
        let prefix = "\(ReminderConstants.thresholdIdentifierPrefix)\(islandId)."
        let existingPending = await notificationCenter.pendingIdentifiers()
        var explicitToRemove = Set(existingPending.filter { $0.hasPrefix(prefix) })
        if let tracked = thresholdIdentifiersByIsland.removeValue(forKey: islandId) {
            explicitToRemove.formUnion(tracked)
        }
        if let trackedRoutines = routineIdentifiersByIsland.removeValue(forKey: islandId) {
            explicitToRemove.formUnion(trackedRoutines)
        }
        if !explicitToRemove.isEmpty {
            let sortedIds = explicitToRemove.sorted()
            await notificationCenter.removePending(identifiers: sortedIds)
            await notificationCenter.removeDelivered(identifiers: sortedIds)
            for id in sortedIds {
                lastScheduledFireTimes.removeValue(forKey: id)
            }
        }
        return await reconcile(reason: .islandDeleted(islandId))
    }

    /// Starts observing `NSSystemTimeZoneDidChange` so wall-clock reminders are recomputed across
    /// timezone and DST transitions.
    public func startTimeZoneObserver(notificationCenter nc: NotificationCenter = .default) {
        stopTimeZoneObserver(notificationCenter: nc)
        timeZoneObserver = nc.addObserver(
            forName: NSNotification.Name.NSSystemTimeZoneDidChange,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                await self?.reconcile(reason: .timeZoneChanged)
            }
        }
    }

    /// Stops observing `NSSystemTimeZoneDidChange`.
    public func stopTimeZoneObserver(notificationCenter nc: NotificationCenter = .default) {
        if let observer = timeZoneObserver {
            nc.removeObserver(observer)
            timeZoneObserver = nil
        }
    }

    /// Handles a tapped notification response by parsing its deep link and notifying `onNavigate`.
    @discardableResult
    public func handleNotificationResponse(userInfo: [AnyHashable: Any]) -> ReminderDeepLink? {
        guard let target = ReminderDeepLink.parse(userInfo: userInfo) else {
            return nil
        }
        pendingDeepLink = target
        onNavigate?(target)
        return target
    }

    /// Handles a `holm://island/<id>?view=<view_id>` deep link URL directly.
    @discardableResult
    public func handleDeepLinkURL(_ url: URL) -> ReminderDeepLink? {
        guard let target = ReminderDeepLink.parse(url) else {
            return nil
        }
        pendingDeepLink = target
        onNavigate?(target)
        return target
    }

    /// Clears the pending deep link after navigation completes.
    public func consumePendingDeepLink() -> ReminderDeepLink? {
        defer { pendingDeepLink = nil }
        return pendingDeepLink
    }
}
