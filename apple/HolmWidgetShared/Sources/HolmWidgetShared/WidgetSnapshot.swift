import Foundation

/// Lightweight, zero-Rust snapshot shared between `HolmKit` and `HolmWidgetExtension`.
/// Enforces the 64 KiB cap and carries zero raw record rows or image binaries.
public struct WidgetSnapshot: Codable, Sendable, Equatable {
    public static let currentSchemaVersion = 1
    public static let maxEncodedBytes = 64 * 1024
    public static let maxRecentIslands = 3
    public static let maxMetricsPerIsland = 2
    public static let maxQuickActionsPerIsland = 3

    public let schemaVersion: Int
    public let updatedAtMs: Int64
    public let pinnedIsland: WidgetIslandSummary?
    public let recentIslands: [WidgetIslandSummary]

    public init(
        schemaVersion: Int = Self.currentSchemaVersion,
        updatedAtMs: Int64,
        pinnedIsland: WidgetIslandSummary?,
        recentIslands: [WidgetIslandSummary] = []
    ) {
        self.schemaVersion = schemaVersion
        self.updatedAtMs = updatedAtMs
        self.pinnedIsland = pinnedIsland
        self.recentIslands = Array(recentIslands.prefix(Self.maxRecentIslands))
    }

    /// Returns a copy whose UTF-8 JSON representation fits within `maxEncodedBytes`.
    public func fittingByteBudget(encoder: JSONEncoder = JSONEncoder()) throws -> Data {
        var candidate = self
        var data = try encoder.encode(candidate)
        while data.count > Self.maxEncodedBytes && !candidate.recentIslands.isEmpty {
            candidate = WidgetSnapshot(
                schemaVersion: candidate.schemaVersion,
                updatedAtMs: candidate.updatedAtMs,
                pinnedIsland: candidate.pinnedIsland,
                recentIslands: Array(candidate.recentIslands.dropLast())
            )
            data = try encoder.encode(candidate)
        }
        if data.count > Self.maxEncodedBytes, let pinned = candidate.pinnedIsland {
            let trimmedPinned = WidgetIslandSummary(
                id: pinned.id,
                name: String(pinned.name.prefix(40)),
                icon: pinned.icon,
                accent: pinned.accent,
                pillText: String(pinned.pillText.prefix(24)),
                metrics: Array(pinned.metrics.prefix(1)),
                progress: pinned.progress,
                quickActions: Array(pinned.quickActions.prefix(2))
            )
            candidate = WidgetSnapshot(
                schemaVersion: candidate.schemaVersion,
                updatedAtMs: candidate.updatedAtMs,
                pinnedIsland: trimmedPinned,
                recentIslands: []
            )
            data = try encoder.encode(candidate)
        }
        return data
    }

    /// Placeholder displayed when no snapshot has been written yet.
    public static func empty(nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) -> WidgetSnapshot {
        WidgetSnapshot(updatedAtMs: nowMs, pinnedIsland: nil, recentIslands: [])
    }

    /// Friendly preview snapshot for WidgetKit gallery previews only.
    public static let placeholder = WidgetSnapshot(
        updatedAtMs: 0,
        pinnedIsland: WidgetIslandSummary(
            id: "habit_pulse",
            name: "习惯脉搏",
            icon: "sparkles",
            accent: "teal",
            pillText: "今日 3/4",
            metrics: [
                WidgetMetricItem(label: "今日完成", value: "3", subtitle: "目标 4 项", toneName: "positive"),
                WidgetMetricItem(label: "连续坚持", value: "12 天", subtitle: "保持节奏", toneName: "accent"),
            ],
            progress: WidgetProgressItem(label: "今日进度", ratio: 0.75, subtitle: "75%"),
            quickActions: [
                WidgetQuickAction(id: "log_water", label: "喝水", actionId: "quick_log", icon: "drop.fill"),
                WidgetQuickAction(id: "log_walk", label: "散步", actionId: "quick_log", icon: "figure.walk"),
            ]
        ),
        recentIslands: []
    )
}

public struct WidgetIslandSummary: Codable, Sendable, Equatable, Hashable, Identifiable {
    public let id: String
    public let name: String
    public let icon: String
    public let accent: String
    public let pillText: String
    public let metrics: [WidgetMetricItem]
    public let progress: WidgetProgressItem?
    public let quickActions: [WidgetQuickAction]

    public init(
        id: String,
        name: String,
        icon: String = "circle.hexagongrid.fill",
        accent: String = "indigo",
        pillText: String,
        metrics: [WidgetMetricItem] = [],
        progress: WidgetProgressItem? = nil,
        quickActions: [WidgetQuickAction] = []
    ) {
        self.id = id
        self.name = name
        self.icon = icon
        self.accent = accent
        self.pillText = pillText
        self.metrics = Array(metrics.prefix(WidgetSnapshot.maxMetricsPerIsland))
        self.progress = progress
        self.quickActions = Array(quickActions.prefix(WidgetSnapshot.maxQuickActionsPerIsland))
    }
}

public struct WidgetMetricItem: Codable, Sendable, Equatable, Hashable {
    public let label: String
    public let value: String
    public let subtitle: String?
    public let toneName: String

    public init(
        label: String,
        value: String,
        subtitle: String? = nil,
        toneName: String = "accent"
    ) {
        self.label = label
        self.value = value
        self.subtitle = subtitle
        self.toneName = toneName
    }
}

public struct WidgetProgressItem: Codable, Sendable, Equatable, Hashable {
    public let label: String?
    public let ratio: Double
    public let subtitle: String?

    public init(label: String? = nil, ratio: Double, subtitle: String? = nil) {
        self.label = label
        if ratio.isFinite {
            self.ratio = min(max(ratio, 0), 1)
        } else {
            self.ratio = 0
        }
        self.subtitle = subtitle
    }
}

public struct WidgetQuickAction: Codable, Sendable, Equatable, Hashable, Identifiable {
    public let id: String
    public let label: String
    public let actionId: String
    public let icon: String?
    public let args: [String: String]

    public init(
        id: String,
        label: String,
        actionId: String,
        icon: String? = nil,
        args: [String: String] = [:]
    ) {
        self.id = id
        self.label = label
        self.actionId = actionId
        self.icon = icon
        self.args = args
    }
}

/// Idempotent quick-log request written by WidgetKit / AppIntents and replayed by the host app.
public struct PendingWidgetAction: Codable, Sendable, Equatable, Identifiable {
    public var id: String { opId }
    public let opId: String
    public let islandId: String
    public let actionId: String?
    public let args: [String: String]
    public let quickNote: String?
    public let createdAtMs: Int64

    public init(
        opId: String = UUID().uuidString.lowercased(),
        islandId: String,
        actionId: String? = nil,
        args: [String: String] = [:],
        quickNote: String? = nil,
        createdAtMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) {
        self.opId = opId
        self.islandId = islandId
        self.actionId = actionId
        self.args = args
        self.quickNote = quickNote
        self.createdAtMs = createdAtMs
    }
}

/// Deep-link URL builders shared between widgets, intents, and host apps.
public enum WidgetDeepLink {
    public static func openIslandURL(islandId: String, viewId: String? = nil) -> URL? {
        var components = URLComponents()
        components.scheme = "holm"
        components.host = "island"
        components.path = "/\(islandId)"
        if let viewId, !viewId.isEmpty, viewId != "home" {
            components.queryItems = [URLQueryItem(name: "view", value: viewId)]
        }
        return components.url
    }

    public static func quickLogURL(
        islandId: String,
        actionId: String? = nil,
        note: String? = nil
    ) -> URL? {
        var components = URLComponents()
        components.scheme = "holm"
        components.host = "island"
        components.path = "/\(islandId)/quick-log"
        var items: [URLQueryItem] = []
        if let actionId, !actionId.isEmpty {
            items.append(URLQueryItem(name: "action", value: actionId))
        }
        if let note, !note.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            items.append(URLQueryItem(name: "note", value: note))
        }
        if !items.isEmpty {
            components.queryItems = items
        }
        return components.url
    }
}
