import Foundation
import OSLog
import UserNotifications

/// Platform-neutral notification authorization state.
public enum ReminderPermissionStatus: String, Sendable, Equatable {
    case notDetermined
    case authorized
    case denied
    case provisional
    case unavailable
}

/// Flat notification payload passed into `LocalNotificationCentering`.
public struct LocalNotificationRequest: Sendable, Equatable, Identifiable {
    public var id: String { identifier }
    public let identifier: String
    public let title: String
    public let body: String
    public let fireAtMs: Int64
    public let userInfo: [String: String]
    public let deepLinkURL: String

    public init(
        identifier: String,
        title: String,
        body: String,
        fireAtMs: Int64,
        userInfo: [String: String],
        deepLinkURL: String
    ) {
        self.identifier = identifier
        self.title = title
        self.body = body
        self.fireAtMs = fireAtMs
        self.userInfo = userInfo
        self.deepLinkURL = deepLinkURL
    }

    public static func from(scheduled: ScheduledReminder) -> LocalNotificationRequest {
        LocalNotificationRequest(
            identifier: scheduled.identifier,
            title: scheduled.title,
            body: scheduled.body,
            fireAtMs: scheduled.fireAtMs,
            userInfo: [
                ReminderConstants.userInfoDeepLinkKey: scheduled.deepLinkURL,
                ReminderConstants.userInfoIslandIdKey: scheduled.islandId,
                ReminderConstants.userInfoViewIdKey: scheduled.targetViewId,
                ReminderConstants.userInfoReminderIdKey: scheduled.reminderId,
                ReminderConstants.userInfoDedupKey: scheduled.dedupKey,
            ],
            deepLinkURL: scheduled.deepLinkURL
        )
    }

    public static func from(triggered: TriggeredReminder, nowMs: Int64) -> LocalNotificationRequest {
        let effectiveFireMs = triggered.deferredByQuietHours
            ? triggered.deliverAtMs
            : max(triggered.deliverAtMs, nowMs + 1_000)
        // Use a dedicated threshold prefix carrying `islandId` so scheduled-plan reconciliation
        // never cancels deferred threshold notifications, while island deletion removes them cleanly.
        let thresholdId = triggered.identifier.hasPrefix(ReminderConstants.thresholdIdentifierPrefix)
            ? triggered.identifier
            : "\(ReminderConstants.thresholdIdentifierPrefix)\(triggered.islandId).\(triggered.dedupKey)"
        return LocalNotificationRequest(
            identifier: thresholdId,
            title: triggered.title,
            body: triggered.body,
            fireAtMs: effectiveFireMs,
            userInfo: [
                ReminderConstants.userInfoDeepLinkKey: triggered.deepLinkURL,
                ReminderConstants.userInfoIslandIdKey: triggered.islandId,
                ReminderConstants.userInfoViewIdKey: triggered.targetViewId,
                ReminderConstants.userInfoReminderIdKey: triggered.reminderId,
                ReminderConstants.userInfoDedupKey: triggered.dedupKey,
            ],
            deepLinkURL: triggered.deepLinkURL
        )
    }
}

/// Testable abstraction over `UNUserNotificationCenter`.
public protocol LocalNotificationCentering: Sendable {
    var isAvailable: Bool { get }
    func authorizationStatus() async -> ReminderPermissionStatus
    func requestAuthorization() async -> Bool
    func pendingIdentifiers() async -> [String]
    func add(_ request: LocalNotificationRequest) async throws
    func removePending(identifiers: [String]) async
    func removeDelivered(identifiers: [String]) async
}

/// Safe bundle-guard helpers preventing `NSInternalInconsistencyException` outside `.app` bundles.
public enum NotificationBundleGuard {
    private static let logger = Logger(subsystem: "app.holm.reminders", category: "BundleGuard")

    /// Returns `true` only when the process runs inside a real `.app` bundle with a non-empty bundle ID.
    ///
    /// In `swift test`, `swift run HolmMacApp`, and CLI binaries, calling `UNUserNotificationCenter.current()`
    /// raises an uncatchable `NSInternalInconsistencyException` (`bundleProxyForCurrentProcess is nil`).
    public static func isAppBundleEnvironment(bundle: Bundle = .main) -> Bool {
        isAppBundleEnvironment(
            bundleURL: bundle.bundleURL,
            bundleIdentifier: bundle.bundleIdentifier
        )
    }

    /// Pure testable predicate used by both production code and unit tests.
    public static func isAppBundleEnvironment(
        bundleURL: URL,
        bundleIdentifier: String?
    ) -> Bool {
        guard bundleURL.pathExtension == "app",
              let id = bundleIdentifier?.trimmingCharacters(in: .whitespacesAndNewlines),
              !id.isEmpty else {
            return false
        }
        return true
    }

    /// Builds the platform-appropriate notification center adapter, safely falling back to
    /// `NoOpLocalNotificationCenter` when outside an `.app` bundle.
    public static func makeDefaultCenter(bundle: Bundle = .main) -> any LocalNotificationCentering {
        guard isAppBundleEnvironment(bundle: bundle) else {
            logger.debug("Skipping UNUserNotificationCenter outside .app bundle (\(bundle.bundleURL.lastPathComponent, privacy: .public)).")
            return NoOpLocalNotificationCenter()
        }
        return SystemLocalNotificationCenter(bundle: bundle)
    }
}

/// No-op notification center used in `swift test`, `swift run`, and unbundled CLI environments.
public struct NoOpLocalNotificationCenter: LocalNotificationCentering, Sendable {
    public let isAvailable: Bool = false

    public init() {}

    public func authorizationStatus() async -> ReminderPermissionStatus {
        .unavailable
    }

    public func requestAuthorization() async -> Bool {
        false
    }

    public func pendingIdentifiers() async -> [String] {
        []
    }

    public func add(_ request: LocalNotificationRequest) async throws {
        // Intentionally no-op outside `.app` bundles.
    }

    public func removePending(identifiers: [String]) async {
        // Intentionally no-op outside `.app` bundles.
    }

    public func removeDelivered(identifiers: [String]) async {
        // Intentionally no-op outside `.app` bundles.
    }
}

/// Production adapter wrapping `UNUserNotificationCenter.current()`, strictly guarded against
/// non-`.app` bundle execution.
public final class SystemLocalNotificationCenter: LocalNotificationCentering, @unchecked Sendable {
    private static let logger = Logger(subsystem: "app.holm.reminders", category: "SystemNotificationCenter")
    private let center: UNUserNotificationCenter?

    public var isAvailable: Bool {
        center != nil
    }

    public init(bundle: Bundle = .main) {
        if NotificationBundleGuard.isAppBundleEnvironment(bundle: bundle) {
            self.center = UNUserNotificationCenter.current()
        } else {
            Self.logger.warning("Refused to call UNUserNotificationCenter.current() outside an .app bundle.")
            self.center = nil
        }
    }

    public func authorizationStatus() async -> ReminderPermissionStatus {
        guard let center else { return .unavailable }
        let settings = await center.notificationSettings()
        switch settings.authorizationStatus {
        case .notDetermined:
            return .notDetermined
        case .authorized:
            return .authorized
        case .denied:
            return .denied
        case .provisional:
            return .provisional
        case .ephemeral:
            return .provisional
        @unknown default:
            return .notDetermined
        }
    }

    public func requestAuthorization() async -> Bool {
        guard let center else { return false }
        do {
            return try await center.requestAuthorization(options: [.alert, .sound, .badge])
        } catch {
            Self.logger.error("Failed to request notification authorization: \(error.localizedDescription, privacy: .public)")
            return false
        }
    }

    public func pendingIdentifiers() async -> [String] {
        guard let center else { return [] }
        let requests = await center.pendingNotificationRequests()
        return requests.map(\.identifier)
    }

    public func add(_ request: LocalNotificationRequest) async throws {
        guard let center else { return }

        let content = UNMutableNotificationContent()
        content.title = request.title
        content.body = request.body
        content.sound = .default
        content.userInfo = request.userInfo

        let fireDate = Date(timeIntervalSince1970: Double(request.fireAtMs) / 1000.0)
        let components = Calendar.current.dateComponents(
            [.year, .month, .day, .hour, .minute, .second],
            from: fireDate
        )
        let trigger = UNCalendarNotificationTrigger(dateMatching: components, repeats: false)
        let unRequest = UNNotificationRequest(
            identifier: request.identifier,
            content: content,
            trigger: trigger
        )
        try await center.add(unRequest)
    }

    public func removePending(identifiers: [String]) async {
        guard let center, !identifiers.isEmpty else { return }
        center.removePendingNotificationRequests(withIdentifiers: identifiers)
    }

    public func removeDelivered(identifiers: [String]) async {
        guard let center, !identifiers.isEmpty else { return }
        center.removeDeliveredNotifications(withIdentifiers: identifiers)
    }
}
