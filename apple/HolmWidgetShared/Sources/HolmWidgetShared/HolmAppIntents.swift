#if canImport(AppIntents)
import AppIntents
import Foundation

/// Quick-log an action or short note to an island without launching the Rust engine in the widget process.
@available(iOS 18.0, macOS 15.0, *)
public struct QuickLogIslandIntent: AppIntent {
    public static let title: LocalizedStringResource = "快速记录到小岛"
    public static let description = IntentDescription("在桌面小组件或快捷指令中向指定小岛快速记一笔。")
    public static let openAppWhenRun: Bool = false

    @Parameter(title: "小岛编号")
    public var islandId: String

    @Parameter(title: "快捷动作")
    public var actionId: String?

    @Parameter(title: "记录内容")
    public var quickNote: String?

    public init() {
        self.islandId = ""
        self.actionId = nil
        self.quickNote = nil
    }

    public init(islandId: String, actionId: String? = nil, quickNote: String? = nil) {
        self.islandId = islandId
        self.actionId = actionId
        self.quickNote = quickNote
    }

    public func perform() async throws -> some IntentResult & ProvidesDialog {
        let trimmedId = islandId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedId.isEmpty else {
            return .result(dialog: "请先选择要记录的小岛。")
        }

        let trimmedNote = quickNote?.trimmingCharacters(in: .whitespacesAndNewlines)
        let action = PendingWidgetAction(
            islandId: trimmedId,
            actionId: actionId,
            quickNote: (trimmedNote?.isEmpty == false) ? trimmedNote : nil
        )
        let queued = WidgetSnapshotWriter.enqueuePendingAction(action)
        if queued {
            WidgetSnapshotWriter.markSnapshotOptimisticallyUpdated()
            return .result(dialog: "已加入记录队列，打开 Holm 后立即同步。")
        }
        WidgetSnapshotWriter.reloadTimelinesIfAvailable()
        return .result(dialog: "请打开 Holm 完成本次记录。")
    }
}

/// Opens a specific island directly inside Holm.
@available(iOS 18.0, macOS 15.0, *)
public struct OpenIslandIntent: AppIntent {
    public static let title: LocalizedStringResource = "打开 Holm 小岛"
    public static let description = IntentDescription("直接打开指定小岛主页。")
    public static let openAppWhenRun: Bool = true

    @Parameter(title: "小岛编号")
    public var islandId: String

    public init() {
        self.islandId = ""
    }

    public init(islandId: String) {
        self.islandId = islandId
    }

    public func perform() async throws -> some IntentResult & ProvidesDialog {
        let trimmedId = islandId.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmedId.isEmpty {
            return .result(dialog: "正在打开 Holm。")
        }
        if let url = WidgetDeepLink.openIslandURL(islandId: trimmedId) {
            return .result(dialog: "正在打开小岛：\(url.lastPathComponent)")
        }
        return .result(dialog: "正在打开 Holm。")
    }
}

/// Reads the top metric of the pinned (or specified) island for Siri and Apple Shortcuts.
@available(iOS 18.0, macOS 15.0, *)
public struct GetIslandMetricIntent: AppIntent {
    public static let title: LocalizedStringResource = "查询小岛指标"
    public static let description = IntentDescription("读取置顶或指定小岛的最新核心数字。")
    public static let openAppWhenRun: Bool = false

    @Parameter(title: "小岛编号（留空则读取置顶小岛）")
    public var islandId: String?

    public init() {
        self.islandId = nil
    }

    public init(islandId: String?) {
        self.islandId = islandId
    }

    public func perform() async throws -> some IntentResult & ReturnsValue<String> & ProvidesDialog {
        let snapshot = WidgetSnapshotWriter.readSnapshot()
        let target: WidgetIslandSummary? = {
            guard let snapshot else { return nil }
            let trimmed = islandId?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if trimmed.isEmpty {
                return snapshot.pinnedIsland ?? snapshot.recentIslands.first
            }
            if snapshot.pinnedIsland?.id == trimmed {
                return snapshot.pinnedIsland
            }
            return snapshot.recentIslands.first { $0.id == trimmed }
        }()

        guard let target else {
            let msg = "暂时没有可读取的小岛摘要，请先打开一次 Holm。"
            return .result(value: msg, dialog: IntentDialog(stringLiteral: msg))
        }

        let summary: String
        if let metric = target.metrics.first {
            summary = "\(target.name)：\(metric.label) \(metric.value)"
        } else {
            summary = "\(target.name)：\(target.pillText)"
        }
        return .result(value: summary, dialog: IntentDialog(stringLiteral: summary))
    }
}

@available(iOS 18.0, macOS 15.0, *)
public struct HolmAppShortcuts: AppShortcutsProvider {
    public static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: GetIslandMetricIntent(),
            phrases: [
                "查看 \(.applicationName) 小岛指标",
                "Check my \(.applicationName) metric",
            ],
            shortTitle: "查看小岛指标",
            systemImageName: "chart.bar.fill"
        )
        AppShortcut(
            intent: QuickLogIslandIntent(),
            phrases: [
                "在 \(.applicationName) 快速记一笔",
                "Quick log in \(.applicationName)",
            ],
            shortTitle: "快速记一笔",
            systemImageName: "plus.circle.fill"
        )
    }
}
#endif
