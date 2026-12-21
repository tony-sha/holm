import Foundation

/// Shared constants for local declarative reminders (matches Rust `holm_runtime::reminders`).
public enum ReminderConstants {
    public static let globalScopeId = "__global__"
    public static let identifierPrefix = "holm.rem."
    public static let thresholdIdentifierPrefix = "holm.rem.thr."
    public static let agentIdentifierPrefix = "holm.rem.agent."
    public static let routineIdentifierPrefix = "holm.rem.routine."
    public static let iosPendingQuota = 64
    public static let defaultHorizonDays: UInt32 = 7
    public static let maxHorizonDays: UInt32 = 90
    public static let deepLinkScheme = "holm"
    public static let deepLinkHost = "island"
    public static let userInfoDeepLinkKey = "deep_link_url"
    public static let userInfoIslandIdKey = "island_id"
    public static let userInfoViewIdKey = "view_id"
    public static let userInfoReminderIdKey = "reminder_id"
    public static let userInfoDedupKey = "dedup_key"
}

/// Comparison operator for `LocalThreshold` reminders.
public enum ThresholdReminderOperator: String, Sendable, Equatable, Codable {
    case gt
    case gte
    case lt
    case lte
}

/// A future local notification calculated by Rust Core (`compute_reminder_schedule`).
public struct ScheduledReminder: Sendable, Equatable, Identifiable {
    public var id: String { identifier }
    public let identifier: String
    public let dedupKey: String
    public let islandId: String
    public let reminderId: String
    public let title: String
    public let body: String
    public let targetViewId: String
    public let deepLinkURL: String
    public let fireAtMs: Int64
    public let windowBucket: String
    public let deferredByQuietHours: Bool
    public let recordId: String?

    public init(
        identifier: String,
        dedupKey: String,
        islandId: String,
        reminderId: String,
        title: String,
        body: String,
        targetViewId: String,
        deepLinkURL: String,
        fireAtMs: Int64,
        windowBucket: String,
        deferredByQuietHours: Bool = false,
        recordId: String? = nil
    ) {
        self.identifier = identifier
        self.dedupKey = dedupKey
        self.islandId = islandId
        self.reminderId = reminderId
        self.title = title
        self.body = body
        self.targetViewId = targetViewId
        self.deepLinkURL = deepLinkURL
        self.fireAtMs = fireAtMs
        self.windowBucket = windowBucket
        self.deferredByQuietHours = deferredByQuietHours
        self.recordId = recordId
    }
}

/// A threshold alert triggered synchronously after a mutation (`evaluate_threshold_reminders`).
public struct TriggeredReminder: Sendable, Equatable, Identifiable {
    public var id: String { identifier }
    public let identifier: String
    public let dedupKey: String
    public let islandId: String
    public let reminderId: String
    public let title: String
    public let body: String
    public let targetViewId: String
    public let deepLinkURL: String
    public let firedAtMs: Int64
    public let deliverAtMs: Int64
    public let windowBucket: String
    public let metricValue: Double
    public let threshold: Double
    public let operatorKind: ThresholdReminderOperator
    public let deferredByQuietHours: Bool

    public init(
        identifier: String,
        dedupKey: String,
        islandId: String,
        reminderId: String,
        title: String,
        body: String,
        targetViewId: String,
        deepLinkURL: String,
        firedAtMs: Int64,
        deliverAtMs: Int64,
        windowBucket: String,
        metricValue: Double,
        threshold: Double,
        operatorKind: ThresholdReminderOperator,
        deferredByQuietHours: Bool = false
    ) {
        self.identifier = identifier
        self.dedupKey = dedupKey
        self.islandId = islandId
        self.reminderId = reminderId
        self.title = title
        self.body = body
        self.targetViewId = targetViewId
        self.deepLinkURL = deepLinkURL
        self.firedAtMs = firedAtMs
        self.deliverAtMs = deliverAtMs
        self.windowBucket = windowBucket
        self.metricValue = metricValue
        self.threshold = threshold
        self.operatorKind = operatorKind
        self.deferredByQuietHours = deferredByQuietHours
    }
}

/// Local reminder preferences for `__global__` or a specific island.
public struct IslandReminderPrefs: Sendable, Equatable {
    public let scopeId: String
    public var enabled: Bool
    public var quietStartMin: Int32?
    public var quietEndMin: Int32?
    public var updatedAtMs: Int64

    public init(
        scopeId: String,
        enabled: Bool = true,
        quietStartMin: Int32? = nil,
        quietEndMin: Int32? = nil,
        updatedAtMs: Int64 = 0
    ) {
        self.scopeId = scopeId
        self.enabled = enabled
        self.quietStartMin = quietStartMin
        self.quietEndMin = quietEndMin
        self.updatedAtMs = updatedAtMs
    }
}

/// Summary of a reminder rule declared inside an island's head IR.
public struct ReminderSpecSummary: Sendable, Equatable, Identifiable {
    public var id: String { "\(islandId)::\(reminderId)" }
    public let islandId: String
    public let reminderId: String
    public let title: String
    public let body: String
    public let targetViewId: String
    public let enabled: Bool
    /// `"recurring_schedule" | "record_date_lead_time" | "local_threshold"`
    public let ruleKind: String
    public let ruleDetail: String

    public init(
        islandId: String,
        reminderId: String,
        title: String,
        body: String,
        targetViewId: String,
        enabled: Bool,
        ruleKind: String,
        ruleDetail: String
    ) {
        self.islandId = islandId
        self.reminderId = reminderId
        self.title = title
        self.body = body
        self.targetViewId = targetViewId
        self.enabled = enabled
        self.ruleKind = ruleKind
        self.ruleDetail = ruleDetail
    }
}

/// Entry from `reminder_fire_log` for deduplication history display.
public struct ReminderFireLogRecord: Sendable, Equatable, Identifiable {
    public var id: String { dedupKey }
    public let dedupKey: String
    public let islandId: String
    public let reminderId: String
    public let firedAtMs: Int64
    public let windowBucket: String

    public init(
        dedupKey: String,
        islandId: String,
        reminderId: String,
        firedAtMs: Int64,
        windowBucket: String
    ) {
        self.dedupKey = dedupKey
        self.islandId = islandId
        self.reminderId = reminderId
        self.firedAtMs = firedAtMs
        self.windowBucket = windowBucket
    }
}

/// Deep-link target parsed from `holm://island/<island_id>?view=<view_id>`.
public struct ReminderDeepLink: Sendable, Equatable {
    public let islandId: String
    public let viewId: String

    public init(islandId: String, viewId: String = "home") {
        self.islandId = islandId
        self.viewId = viewId
    }

    public var url: URL? {
        var components = URLComponents()
        components.scheme = ReminderConstants.deepLinkScheme
        components.host = ReminderConstants.deepLinkHost
        let encodedIsland = islandId.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? islandId
        components.percentEncodedPath = "/\(encodedIsland)"
        components.queryItems = [URLQueryItem(name: "view", value: viewId)]
        return components.url
    }

    public static func parse(_ url: URL) -> ReminderDeepLink? {
        guard let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              components.scheme?.lowercased() == ReminderConstants.deepLinkScheme,
              components.host?.lowercased() == ReminderConstants.deepLinkHost else {
            return nil
        }

        let trimmedPath = components.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard !trimmedPath.isEmpty,
              !trimmedPath.contains("/"),
              let decodedIsland = trimmedPath.removingPercentEncoding,
              !decodedIsland.isEmpty else {
            return nil
        }

        let rawView = components.queryItems?.first(where: { $0.name == "view" })?.value
        let viewId = (rawView?.isEmpty == false) ? rawView! : "home"
        return ReminderDeepLink(islandId: decodedIsland, viewId: viewId)
    }

    public static func parse(userInfo: [AnyHashable: Any]) -> ReminderDeepLink? {
        if let rawURL = userInfo[ReminderConstants.userInfoDeepLinkKey] as? String,
           let url = URL(string: rawURL),
           let parsed = parse(url) {
            return parsed
        }
        if let islandId = userInfo[ReminderConstants.userInfoIslandIdKey] as? String,
           !islandId.isEmpty {
            let rawView = userInfo[ReminderConstants.userInfoViewIdKey] as? String
            let viewId = (rawView?.isEmpty == false) ? rawView! : "home"
            return ReminderDeepLink(islandId: islandId, viewId: viewId)
        }
        return nil
    }
}

/// Reason why a reminder reconciliation pass ran.
public enum ReminderReconcileReason: Sendable, Equatable {
    case manual
    case appLaunch
    case islandDeleted(String)
    case rulesChanged(String)
    case routineChanged(String)
    case prefsChanged(String)
    case timeZoneChanged
}

/// Summary of actions applied during a reconciliation pass.
public struct ReminderReconcileReport: Sendable, Equatable {
    public let reason: ReminderReconcileReason
    public let totalDesiredCount: Int
    public let scheduledCount: Int
    public let addedCount: Int
    public let updatedCount: Int
    public let removedIdentifiers: [String]
    public let truncatedByQuota: Int

    public init(
        reason: ReminderReconcileReason,
        totalDesiredCount: Int,
        scheduledCount: Int,
        addedCount: Int,
        updatedCount: Int,
        removedIdentifiers: [String],
        truncatedByQuota: Int
    ) {
        self.reason = reason
        self.totalDesiredCount = totalDesiredCount
        self.scheduledCount = scheduledCount
        self.addedCount = addedCount
        self.updatedCount = updatedCount
        self.removedIdentifiers = removedIdentifiers
        self.truncatedByQuota = truncatedByQuota
    }
}

/// Thin protocol bridged by Integrator onto `LiveHolmEngineClient` / `PreviewMockEngineClient`
/// without coupling WS-C to `HolmEngineClient.swift`.
public protocol ReminderEngineProtocol: Sendable {
    func computeReminderSchedule(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        horizonDays: UInt32
    ) async throws -> [ScheduledReminder]

    func evaluateThresholdReminders(
        islandId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [TriggeredReminder]

    func getReminderPrefs(scopeId: String) async throws -> IslandReminderPrefs

    func setReminderPrefs(
        scopeId: String,
        enabled: Bool,
        quietStartMin: Int32?,
        quietEndMin: Int32?,
        nowMs: Int64
    ) async throws

    func listIslandReminders(islandId: String) async throws -> [ReminderSpecSummary]

    func listReminderFireLog(islandId: String, limit: UInt32) async throws -> [ReminderFireLogRecord]
}

/// Localized EN / zh-Hans helper local to WS-C (uses `HolmKitL10n.isEnglish()`).
enum ReminderL10n {
    static func string(
        en: String,
        zh: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard
    ) -> String {
        HolmKitL10n.isEnglish(language: language, defaults: defaults) ? en : zh
    }
}
