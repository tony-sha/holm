import Foundation
import Observation
import SwiftUI

// MARK: - Routine Trigger Specs (Matches Local SQLite v8 `trigger_json`)

public struct RoutineScheduleTrigger: Sendable, Equatable, Codable {
    public var hour: Int
    public var minute: Int
    /// ISO weekday numbers `1` (Mon) ... `7` (Sun). Empty means every day.
    public var weekdays: [Int]
    /// Optional specialized trigger kind (e.g. `"decision_checkin"`).
    public var kind: String?
    /// Optional exact UTC epoch ms for one-shot check-in routines (`cooldown_bucket == "once"`).
    public var dueAtMs: Int64?
    /// Incremented on each "Ask me later" snooze so `expected_key` becomes `once:s<n>`.
    public var snoozeCount: Int?
    public var entity: String?
    public var recordId: String?
    public var decisionTitle: String?
    public var originalThesis: String?
    public var decidedAtMs: Int64?
    public var horizonDays: Int?

    public init(
        hour: Int = 9,
        minute: Int = 0,
        weekdays: [Int] = [],
        kind: String? = nil,
        dueAtMs: Int64? = nil,
        snoozeCount: Int? = nil,
        entity: String? = nil,
        recordId: String? = nil,
        decisionTitle: String? = nil,
        originalThesis: String? = nil,
        decidedAtMs: Int64? = nil,
        horizonDays: Int? = nil
    ) {
        self.hour = min(max(hour, 0), 23)
        self.minute = min(max(minute, 0), 59)
        self.weekdays = weekdays.filter { (1...7).contains($0) }.sorted()
        self.kind = kind
        self.dueAtMs = dueAtMs
        self.snoozeCount = snoozeCount
        self.entity = entity
        self.recordId = recordId
        self.decisionTitle = decisionTitle
        self.originalThesis = originalThesis
        self.decidedAtMs = decidedAtMs
        self.horizonDays = horizonDays
    }

    public var isDecisionCheckin: Bool {
        kind == "decision_checkin" && !(recordId ?? "").isEmpty
    }

    public func encodedJson() -> String {
        var obj: [String: Any] = [
            "hour": hour,
            "minute": minute,
            "weekdays": weekdays,
        ]
        if let kind, !kind.isEmpty { obj["kind"] = kind }
        if let dueAtMs { obj["due_at_ms"] = dueAtMs }
        if let snoozeCount { obj["snooze_count"] = snoozeCount }
        if let entity, !entity.isEmpty { obj["entity"] = entity }
        if let recordId, !recordId.isEmpty { obj["record_id"] = recordId }
        if let decisionTitle, !decisionTitle.isEmpty { obj["decision_title"] = decisionTitle }
        if let originalThesis, !originalThesis.isEmpty { obj["original_thesis"] = originalThesis }
        if let decidedAtMs { obj["decided_at_ms"] = decidedAtMs }
        if let horizonDays { obj["horizon_days"] = horizonDays }
        guard let data = try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys]),
              let str = String(data: data, encoding: .utf8)
        else {
            return "{\"hour\":9,\"minute\":0,\"weekdays\":[]}"
        }
        return str
    }

    public static func decode(from json: String) -> RoutineScheduleTrigger {
        guard let data = json.data(using: .utf8),
              let dict = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return RoutineScheduleTrigger()
        }
        let hour = (dict["hour"] as? NSNumber)?.intValue ?? 9
        let minute = (dict["minute"] as? NSNumber)?.intValue ?? 0
        let weekdays = (dict["weekdays"] as? [Int]) ?? []
        let kind = dict["kind"] as? String
        let dueAtMs = (dict["due_at_ms"] as? NSNumber)?.int64Value
        let snoozeCount = (dict["snooze_count"] as? NSNumber)?.intValue
        let entity = dict["entity"] as? String
        let recordId = dict["record_id"] as? String
        let decisionTitle = dict["decision_title"] as? String
        let originalThesis = dict["original_thesis"] as? String
        let decidedAtMs = (dict["decided_at_ms"] as? NSNumber)?.int64Value
        let horizonDays = (dict["horizon_days"] as? NSNumber)?.intValue
        return RoutineScheduleTrigger(
            hour: hour,
            minute: minute,
            weekdays: weekdays,
            kind: kind,
            dueAtMs: dueAtMs,
            snoozeCount: snoozeCount,
            entity: entity,
            recordId: recordId,
            decisionTitle: decisionTitle,
            originalThesis: originalThesis,
            decidedAtMs: decidedAtMs,
            horizonDays: horizonDays
        )
    }

    public func humanDescription(isEnglish: Bool) -> String {
        if kind == "decision_checkin", let dueAtMs, dueAtMs > 0 {
            let date = Date(timeIntervalSince1970: TimeInterval(dueAtMs) / 1000.0)
            let formatter = DateFormatter()
            formatter.dateStyle = .medium
            formatter.timeStyle = .none
            formatter.locale = Locale(identifier: isEnglish ? "en_US" : "zh_CN")
            let dateStr = formatter.string(from: date)
            return isEnglish ? "Check-in on \(dateStr)" : "\(dateStr) 约定回访"
        }
        let timeStr = String(format: "%02d:%02d", hour, minute)
        if weekdays.isEmpty || weekdays.count == 7 {
            return isEnglish ? "Daily at \(timeStr)" : "每天 \(timeStr)"
        }
        let zhNames = ["", "周一", "周二", "周三", "周四", "周五", "周六", "周日"]
        let enNames = ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        let names = weekdays.compactMap { d -> String? in
            guard (1...7).contains(d) else { return nil }
            return isEnglish ? enNames[d] : zhNames[d]
        }
        let sep = isEnglish ? ", " : "、"
        return isEnglish ? "\(names.joined(separator: sep)) at \(timeStr)" : "\(names.joined(separator: sep)) \(timeStr)"
    }
}

public struct RoutineThresholdTrigger: Sendable, Equatable, Codable {
    public var metricLabel: String
    public var op: String
    public var threshold: Double

    public init(metricLabel: String = "", op: String = "gt", threshold: Double = 0) {
        self.metricLabel = metricLabel
        self.op = ["gt", "gte", "lt", "lte"].contains(op) ? op : "gt"
        self.threshold = threshold.isFinite ? threshold : 0
    }

    public func encodedJson() -> String {
        let obj: [String: Any] = [
            "metric": metricLabel,
            "op": op,
            "threshold": threshold,
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys]),
              let str = String(data: data, encoding: .utf8)
        else {
            return "{\"metric\":\"\",\"op\":\"gt\",\"threshold\":0}"
        }
        return str
    }

    public static func decode(from json: String) -> RoutineThresholdTrigger {
        guard let data = json.data(using: .utf8),
              let dict = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return RoutineThresholdTrigger()
        }
        let metric = (dict["metric"] as? String) ?? ""
        let op = (dict["op"] as? String) ?? "gt"
        let threshold = (dict["threshold"] as? NSNumber)?.doubleValue ?? 0
        return RoutineThresholdTrigger(metricLabel: metric, op: op, threshold: threshold)
    }

    public func humanDescription(isEnglish: Bool) -> String {
        let symbol: String = switch op {
        case "gte": "≥"
        case "lt": "<"
        case "lte": "≤"
        default: ">"
        }
        let numStr = MiniWidgetPayload.formatCompactNumber(threshold)
        let subject = metricLabel.trimmingCharacters(in: .whitespacesAndNewlines)
        if subject.isEmpty {
            return isEnglish ? "When value \(symbol) \(numStr)" : "当数值 \(symbol) \(numStr)"
        }
        return isEnglish ? "When \(subject) \(symbol) \(numStr)" : "当\(subject) \(symbol) \(numStr)"
    }
}

// MARK: - Human-Friendly Category Badges (Derived Deterministically — Zero Schema Changes)

public enum RoutineRunCategory: String, Sendable, Equatable, CaseIterable {
    /// Regular scheduled reminder.
    case reminder
    /// Decision follow-up check-in or User Manual preference waiting for confirmation.
    case needsYourTake
    /// Threshold alert worth checking.
    case worthALook
    /// Weekly or monthly periodic recap.
    case weeklyRecap

    public func label(isEnglish: Bool) -> String {
        switch self {
        case .reminder:
            return isEnglish ? "Reminder" : "提醒"
        case .needsYourTake:
            return isEnglish ? "Needs your take" : "待你确认"
        case .worthALook:
            return isEnglish ? "Worth a look" : "串门看看"
        case .weeklyRecap:
            return isEnglish ? "Weekly recap" : "每周小结"
        }
    }

    public var tone: SemanticTone {
        switch self {
        case .reminder: .accent
        case .needsYourTake: .warning
        case .worthALook: .positive
        case .weeklyRecap: .neutral
        }
    }

    public var systemImage: String {
        switch self {
        case .reminder: "bell"
        case .needsYourTake: "bubble.and.pencil"
        case .worthALook: "eye"
        case .weeklyRecap: "calendar.badge.clock"
        }
    }

    /// Deterministically derives the capsule category from the parent routine and run metadata.
    public static func classify(
        run: AgentRoutineRunModel,
        routine: AgentRoutineModel?
    ) -> RoutineRunCategory {
        if let routine {
            let schedule = RoutineScheduleTrigger.decode(from: routine.triggerJson)
            if schedule.isDecisionCheckin || routine.islandId == "user_manual" {
                return .needsYourTake
            }
            if routine.triggerKind == "threshold" {
                return .worthALook
            }
            if routine.cooldownBucket == "week" || routine.cooldownBucket == "month" {
                return .weeklyRecap
            }
        }
        if run.islandId == "decision_journal" || run.islandId == "user_manual" {
            return .needsYourTake
        }
        return .reminder
    }
}

public enum RoutineInboxTab: String, Sendable, Equatable, CaseIterable, Identifiable {
    case recent
    case rules

    public var id: String { rawValue }
}

// MARK: - Observable Routine Inbox Store

@Observable
@MainActor
public final class RoutineInboxStore {
    public private(set) var routines: [AgentRoutineModel] = []
    public private(set) var runs: [AgentRoutineRunModel] = []
    public private(set) var isLoading: Bool = false
    public private(set) var submittingRunIds: Set<String> = []
    public private(set) var statusMessage: String?

    public var onDecisionOutcomeWritten: (@MainActor (_ islandId: String) -> Void)?

    private let engine: any HolmEngineClient
    private let reminderScheduler: ReminderScheduler?
    private let nowMsProvider: @Sendable () -> Int64
    private let tzOffsetProvider: @Sendable () -> Int32

    public init(
        engine: any HolmEngineClient,
        reminderScheduler: ReminderScheduler? = nil,
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
        tzOffsetProvider: @escaping @Sendable () -> Int32 = { Int32(TimeZone.current.secondsFromGMT()) }
    ) {
        self.engine = engine
        self.reminderScheduler = reminderScheduler
        self.nowMsProvider = nowMsProvider
        self.tzOffsetProvider = tzOffsetProvider
    }

    public var unreadRuns: [AgentRoutineRunModel] {
        runs.filter { $0.status == "unread" }
    }

    public var unreadCount: Int {
        unreadRuns.count
    }

    public var enabledRulesCount: Int {
        routines.filter(\.enabled).count
    }

    public func routine(for run: AgentRoutineRunModel) -> AgentRoutineModel? {
        routines.first { $0.routineId == run.routineId }
    }

    public func decisionCheckinTrigger(for run: AgentRoutineRunModel) -> RoutineScheduleTrigger? {
        guard let matched = routine(for: run) else { return nil }
        let trigger = RoutineScheduleTrigger.decode(from: matched.triggerJson)
        return trigger.isDecisionCheckin ? trigger : nil
    }

    public func refresh(islandId: String? = nil, evaluateDue: Bool = true) async {
        isLoading = true
        defer { isLoading = false }
        if evaluateDue {
            let locale = HolmKitL10n.isEnglish() ? "en" : "zh-Hans"
            _ = try? await engine.evaluateDueRoutines(
                nowMs: nowMsProvider(),
                tzOffsetSecs: tzOffsetProvider(),
                locale: locale
            )
        }
        async let fetchedRoutines = engine.listAgentRoutines(islandId: islandId, enabledOnly: false)
        async let fetchedRuns = engine.listAgentRoutineRuns(status: nil, limit: 60)
        do {
            routines = try await fetchedRoutines
            runs = try await fetchedRuns
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    /// Schedules a one-shot follow-up check-in in `Routines` for a `decision_journal` entry.
    @discardableResult
    public func scheduleDecisionCheckin(
        recordId: String,
        decisionTitle: String,
        originalThesis: String,
        horizonDays: Int,
        decidedAtMs: Int64? = nil
    ) async -> AgentRoutineModel? {
        guard horizonDays > 0 else { return nil }
        let trimmedId = recordId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedId.isEmpty else { return nil }

        let nowMs = nowMsProvider()
        let decidedMs = decidedAtMs ?? nowMs
        let dueAtMs = decidedMs + Int64(horizonDays) * 86_400_000
        let cleanTitle = decisionTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        let displayTitle = cleanTitle.isEmpty
            ? (HolmKitL10n.isEnglish() ? "Untitled decision" : "未命名选择")
            : cleanTitle
        let cleanThesis = originalThesis.trimmingCharacters(in: .whitespacesAndNewlines)
        let routineId = "followup_dj_\(String(trimmedId.prefix(12)))"

        let trigger = RoutineScheduleTrigger(
            hour: 20,
            minute: 0,
            weekdays: [],
            kind: "decision_checkin",
            dueAtMs: dueAtMs,
            snoozeCount: 0,
            entity: "decision_entry",
            recordId: trimmedId,
            decisionTitle: displayTitle,
            originalThesis: cleanThesis,
            decidedAtMs: decidedMs,
            horizonDays: horizonDays
        )
        let isEn = HolmKitL10n.isEnglish()
        let input = UpsertAgentRoutineInput(
            routineId: routineId,
            islandId: "decision_journal",
            title: isEn ? "Check-in: \(displayTitle)" : "回访选择：\(displayTitle)",
            promptText: cleanThesis,
            triggerKind: "schedule",
            triggerJson: trigger.encodedJson(),
            cooldownBucket: "once",
            enabled: true
        )
        do {
            let saved = try await engine.upsertAgentRoutine(input)
            if let idx = routines.firstIndex(where: { $0.routineId == saved.routineId }) {
                routines[idx] = saved
            } else {
                routines.insert(saved, at: 0)
            }
            await reminderScheduler?.handleRoutineChanged(routineId: saved.routineId)
            return saved
        } catch {
            statusMessage = error.localizedDescription
            return nil
        }
    }

    /// Writes the user's follow-up outcome back to the original `decision_entry` via real `executeAction`
    /// (`record_checkin_outcome`), automatically falling back to `dispatchAgentTool("update_record")`
    /// for pre-upgrade `decision_journal` seeds.
    @discardableResult
    public func submitDecisionCheckinOutcome(
        run: AgentRoutineRunModel,
        actualOutcome: String,
        reflection: String = ""
    ) async -> Bool {
        let trimmedOutcome = actualOutcome.trimmingCharacters(in: .whitespacesAndNewlines)
        let isEn = HolmKitL10n.isEnglish()
        guard !trimmedOutcome.isEmpty else {
            statusMessage = isEn ? "Please write what actually happened first." : "请先写下实际发生的结果。"
            return false
        }
        guard let parentRoutine = routine(for: run),
              let trigger = decisionCheckinTrigger(for: run),
              let recordId = trigger.recordId, !recordId.isEmpty
        else {
            statusMessage = isEn ? "Could not locate the original decision entry." : "未找到对应的选择记录。"
            return false
        }

        guard !submittingRunIds.contains(run.runId) else { return false }
        submittingRunIds.insert(run.runId)
        defer { submittingRunIds.remove(run.runId) }

        let trimmedReflection = reflection.trimmingCharacters(in: .whitespacesAndNewlines)
        let nowMs = nowMsProvider()
        let tzOffset = tzOffsetProvider()
        let locale = isEn ? "en" : "zh-Hans"

        var wroteRecord = false

        // Primary path: dedicated partial update action `record_checkin_outcome` on `decision_journal`.
        if let outcome = try? await engine.executeAction(
            islandId: "decision_journal",
            actionId: "record_checkin_outcome",
            args: [
                "record_id": .text(recordId),
                "actual_outcome": .text(trimmedOutcome),
                "reflection": .text(trimmedReflection),
            ],
            formDraft: [:],
            viewId: "home",
            params: [:],
            viewState: [:],
            snapshotSeq: 0,
            nowMs: nowMs,
            tzOffsetSecs: tzOffset
        ), outcome.succeeded {
            wroteRecord = true
        }

        // Legacy fallback path: existing `dispatchAgentTool("update_record")` for older seeds without `record_checkin_outcome`.
        if !wroteRecord {
            let updatePayload: [String: Any] = [
                "island_id": "decision_journal",
                "entity": trigger.entity ?? "decision_entry",
                "record_id": recordId,
                "fields": [
                    "actual_outcome": trimmedOutcome,
                    "reflection": trimmedReflection,
                    "status": "reviewed",
                ],
            ]
            if let data = try? JSONSerialization.data(withJSONObject: updatePayload, options: [.sortedKeys]),
               let argsJson = String(data: data, encoding: .utf8)
            {
                let ctx = AgentToolContextModel(
                    activeIslandId: "decision_journal",
                    nowMs: nowMs,
                    tzOffsetSecs: tzOffset,
                    locale: locale
                )
                if let toolOut = try? await engine.dispatchAgentTool(
                    context: ctx,
                    toolName: "update_record",
                    argsJson: argsJson
                ), toolOut.ok {
                    wroteRecord = true
                }
            }
        }

        guard wroteRecord else {
            statusMessage = isEn
                ? "Couldn't write back right now. You can open Decision Journal to edit directly."
                : "暂时未能写回，可以点右上角前往「选择日志」直接记录。"
            return false
        }

        _ = try? await engine.updateAgentRoutineRunStatus(runId: run.runId, status: "read")
        _ = try? await engine.setAgentRoutineEnabled(routineId: parentRoutine.routineId, enabled: false)
        await reminderScheduler?.handleRoutineChanged(routineId: parentRoutine.routineId)
        onDecisionOutcomeWritten?("decision_journal")
        statusMessage = isEn ? "Saved to Decision Journal" : "已写回选择日志"
        await refresh(evaluateDue: false)
        return true
    }

    /// Snoozes a decision check-in by `days` (default +7 days) by incrementing `snooze_count` so
    /// `expected_key` becomes `once:s<n>` without modifying `local_v8.rs`.
    @discardableResult
    public func snoozeDecisionCheckin(
        run: AgentRoutineRunModel,
        days: Int = 7
    ) async -> Bool {
        let isEn = HolmKitL10n.isEnglish()
        guard let parentRoutine = routine(for: run) else { return false }
        let snoozeDays = max(1, days)
        var trigger = RoutineScheduleTrigger.decode(from: parentRoutine.triggerJson)
        let nextSnoozeCount = max(0, trigger.snoozeCount ?? 0) + 1
        trigger.snoozeCount = nextSnoozeCount
        trigger.dueAtMs = nowMsProvider() + Int64(snoozeDays) * 86_400_000

        let input = UpsertAgentRoutineInput(
            routineId: parentRoutine.routineId,
            islandId: parentRoutine.islandId,
            title: parentRoutine.title,
            promptText: parentRoutine.promptText,
            triggerKind: parentRoutine.triggerKind,
            triggerJson: trigger.encodedJson(),
            cooldownBucket: "once",
            enabled: true
        )
        do {
            _ = try await engine.upsertAgentRoutine(input)
            _ = try await engine.updateAgentRoutineRunStatus(runId: run.runId, status: "dismissed")
            await reminderScheduler?.handleRoutineChanged(routineId: parentRoutine.routineId)
            statusMessage = isEn
                ? "Got it — I'll ask again in \(snoozeDays) days"
                : "好的，\(snoozeDays) 天后再来轻声问你"
            await refresh(evaluateDue: false)
            return true
        } catch {
            statusMessage = error.localizedDescription
            return false
        }
    }

    @discardableResult
    public func createRoutine(
        title: String,
        promptText: String,
        islandId: String?,
        triggerKind: String,
        triggerJson: String,
        cooldownBucket: String = "day",
        enabled: Bool = true
    ) async -> Bool {
        let trimmedTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedTitle.isEmpty else { return false }
        let routineId = "rt_\(UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(12))"
        let input = UpsertAgentRoutineInput(
            routineId: routineId,
            islandId: islandId,
            title: trimmedTitle,
            promptText: promptText.trimmingCharacters(in: .whitespacesAndNewlines),
            triggerKind: triggerKind == "threshold" ? "threshold" : "schedule",
            triggerJson: triggerJson,
            cooldownBucket: cooldownBucket,
            enabled: enabled
        )
        do {
            let saved = try await engine.upsertAgentRoutine(input)
            routines.insert(saved, at: 0)
            statusMessage = HolmKitL10n.isEnglish() ? "Rule added" : "已添加自动规则"
            await reminderScheduler?.handleRoutineChanged(routineId: saved.routineId)
            return true
        } catch {
            statusMessage = error.localizedDescription
            return false
        }
    }

    public func toggleRoutine(_ routine: AgentRoutineModel, enabled: Bool) async {
        do {
            let ok = try await engine.setAgentRoutineEnabled(routineId: routine.routineId, enabled: enabled)
            if ok {
                await refresh(evaluateDue: false)
                await reminderScheduler?.handleRoutineChanged(routineId: routine.routineId)
            }
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    public func deleteRoutine(_ routine: AgentRoutineModel) async {
        do {
            let ok = try await engine.deleteAgentRoutine(routineId: routine.routineId)
            if ok {
                routines.removeAll { $0.routineId == routine.routineId }
                runs.removeAll { $0.routineId == routine.routineId }
                statusMessage = HolmKitL10n.isEnglish() ? "Rule deleted" : "已删除规则"
                await reminderScheduler?.handleRoutineChanged(routineId: routine.routineId)
            }
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    public func markRunStatus(_ run: AgentRoutineRunModel, status: String) async {
        do {
            let ok = try await engine.updateAgentRoutineRunStatus(runId: run.runId, status: status)
            if ok {
                await refresh(evaluateDue: false)
            }
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    @discardableResult
    public func convertRunToTodo(_ run: AgentRoutineRunModel) async -> Bool {
        let nowMs = nowMsProvider()
        do {
            _ = try await engine.createAgentTodo(
                title: run.title,
                note: run.summaryMarkdown,
                islandId: run.islandId,
                dueAtMs: nil,
                nowMs: nowMs
            )
            _ = try? await engine.updateAgentRoutineRunStatus(runId: run.runId, status: "read")
            statusMessage = HolmKitL10n.isEnglish() ? "Added to your to-do list" : "已转为待办"
            await refresh(evaluateDue: false)
            return true
        } catch {
            statusMessage = error.localizedDescription
            return false
        }
    }

    public func clearStatusMessage() {
        statusMessage = nil
    }
}

// MARK: - Routines Dual-Tab View (Zero Engineering Jargon, Full Accessibility)

public struct RoutineInboxView: View {
    @Bindable public var store: RoutineInboxStore
    public let islands: [IslandSummary]
    public let onPreviewAdjustment: ((AgentRoutineRunModel) -> Void)?
    public let onOpenIsland: ((String) -> Void)?
    public let onClose: (() -> Void)?
    public let onDecisionOutcomeWritten: (@MainActor (String) -> Void)?

    @State private var selectedTab: RoutineInboxTab = .recent
    @State private var isCreateSheetPresented: Bool = false
    @State private var showHistoryRuns: Bool = false
    @State private var pendingDeleteRoutine: AgentRoutineModel?
    @State private var outcomeDraftsByRunId: [String: String] = [:]
    @State private var reflectionDraftsByRunId: [String: String] = [:]

    public init(
        store: RoutineInboxStore,
        islands: [IslandSummary] = [],
        onPreviewAdjustment: ((AgentRoutineRunModel) -> Void)? = nil,
        onOpenIsland: ((String) -> Void)? = nil,
        onClose: (() -> Void)? = nil,
        onDecisionOutcomeWritten: (@MainActor (String) -> Void)? = nil
    ) {
        self.store = store
        self.islands = islands
        self.onPreviewAdjustment = onPreviewAdjustment
        self.onOpenIsland = onOpenIsland
        self.onClose = onClose
        self.onDecisionOutcomeWritten = onDecisionOutcomeWritten
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    private var islandNames: [String: String] {
        Dictionary(uniqueKeysWithValues: islands.map { ($0.islandId, $0.name) })
    }

    private var displayedRuns: [AgentRoutineRunModel] {
        showHistoryRuns ? store.runs : store.unreadRuns
    }

    public var body: some View {
        NavigationStack {
            List {
                quietAssuranceSection

                Section {
                    Picker(isEnglish ? "View" : "分区", selection: $selectedTab) {
                        Text(recentTabTitle).tag(RoutineInboxTab.recent)
                        Text(rulesTabTitle).tag(RoutineInboxTab.rules)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .accessibilityLabel(isEnglish ? "Routines section" : "自动任务分区")
                }

                if let msg = store.statusMessage, !msg.isEmpty {
                    Section {
                        HStack(spacing: DesignTokens.Spacing.sm) {
                            Image(systemName: "checkmark.circle.fill")
                                .foregroundStyle(DesignTokens.toneColor(.positive))
                            Text(msg)
                                .font(.caption)
                                .foregroundStyle(.primary)
                            Spacer()
                            Button {
                                store.clearStatusMessage()
                            } label: {
                                Image(systemName: "xmark")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(isEnglish ? "Dismiss notice" : "关闭提示")
                        }
                    }
                }

                if selectedTab == .recent {
                    recentSection
                } else {
                    rulesSection
                }
            }
            .navigationTitle(isEnglish ? "Routines" : "自动任务")
            .toolbar {
                if let onClose {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(isEnglish ? "Done" : "完成") {
                            onClose()
                        }
                    }
                }
                ToolbarItem(placement: .primaryAction) {
                    Button {
                        isCreateSheetPresented = true
                    } label: {
                        Label(isEnglish ? "New Rule" : "新建规则", systemImage: "plus")
                    }
                }
            }
            .task {
                if let onDecisionOutcomeWritten, store.onDecisionOutcomeWritten == nil {
                    store.onDecisionOutcomeWritten = onDecisionOutcomeWritten
                }
                await store.refresh()
            }
            .sheet(isPresented: $isCreateSheetPresented) {
                RoutineCreateSheet(
                    islands: islands,
                    onSave: { title, prompt, islandId, kind, triggerJson, bucket in
                        let ok = await store.createRoutine(
                            title: title,
                            promptText: prompt,
                            islandId: islandId,
                            triggerKind: kind,
                            triggerJson: triggerJson,
                            cooldownBucket: bucket
                        )
                        if ok {
                            isCreateSheetPresented = false
                            selectedTab = .rules
                        }
                    },
                    onCancel: {
                        isCreateSheetPresented = false
                    }
                )
            }
            .confirmationDialog(
                isEnglish ? "Delete this rule?" : "删除这条规则？",
                isPresented: Binding(
                    get: { pendingDeleteRoutine != nil },
                    set: { if !$0 { pendingDeleteRoutine = nil } }
                ),
                titleVisibility: .visible,
                presenting: pendingDeleteRoutine
            ) { target in
                Button(isEnglish ? "Delete Rule" : "确认删除", role: .destructive) {
                    pendingDeleteRoutine = nil
                    Task { await store.deleteRoutine(target) }
                }
                Button(isEnglish ? "Cancel" : "保留", role: .cancel) {
                    pendingDeleteRoutine = nil
                }
            } message: { target in
                Text(
                    isEnglish
                        ? "“\(target.title)” will stop reminding you and its history cards will be cleared."
                        : "删除「\(target.title)」后，将不再触发提醒并清理它的动态卡片。"
                )
            }
        }
    }

    private var recentTabTitle: String {
        if store.unreadCount > 0 {
            return isEnglish ? "Recent (\(store.unreadCount))" : "刚刚发生（\(store.unreadCount)）"
        }
        return isEnglish ? "Recent" : "刚刚发生"
    }

    private var rulesTabTitle: String {
        if !store.routines.isEmpty {
            return isEnglish ? "My Rules (\(store.routines.count))" : "我的规则（\(store.routines.count)）"
        }
        return isEnglish ? "My Rules" : "我的规则"
    }

    private var quietAssuranceSection: some View {
        Section {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "repeat.circle")
                    .font(.title3)
                    .foregroundStyle(DesignTokens.toneColor(.accent))
                Text(
                    isEnglish
                        ? "Runs locally and waits for your go-ahead before changing anything."
                        : "只在本地帮你留意，所有改动都会等你点头。"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.vertical, 2)
        }
    }

    // MARK: - Tab 1: Recent (刚刚发生)

    private var recentSection: some View {
        Section {
            if displayedRuns.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text(
                        showHistoryRuns
                            ? (isEnglish ? "Nothing happened yet" : "还没有新的动态")
                            : (isEnglish ? "All caught up" : "待查看的动态已全部看完")
                    )
                    .font(.subheadline.weight(.medium))
                    Text(
                        isEnglish
                            ? "Decision check-ins, gentle reminders, and weekly recaps will appear here."
                            : "约定回访、提醒、阈值留意和每周小结触发后会出现在这里。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                .padding(.vertical, 6)
            } else {
                ForEach(displayedRuns) { run in
                    if let trigger = store.decisionCheckinTrigger(for: run) {
                        decisionCheckinCard(run, trigger: trigger)
                    } else {
                        recentRunRow(run)
                    }
                }
            }
        } header: {
            HStack {
                Text(isEnglish ? "Recent" : "刚刚发生")
                Spacer()
                Button(showHistoryRuns ? (isEnglish ? "Unread Only" : "只看未读") : (isEnglish ? "Show All" : "查看全部")) {
                    showHistoryRuns.toggle()
                }
                .font(.caption)
                .textCase(nil)
            }
        }
    }

    private func categoryCapsule(_ category: RoutineRunCategory) -> some View {
        let color = DesignTokens.toneColor(category.tone)
        return HStack(spacing: 4) {
            Image(systemName: category.systemImage)
                .font(.caption2)
            Text(category.label(isEnglish: isEnglish))
                .font(.caption2.weight(.semibold))
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .background(color.opacity(0.14), in: Capsule())
        .foregroundStyle(color)
    }

    /// Interactive "Ask me in two weeks" follow-up card for `decision_journal` entries.
    private func decisionCheckinCard(
        _ run: AgentRoutineRunModel,
        trigger: RoutineScheduleTrigger
    ) -> some View {
        let isUnread = run.status == "unread"
        let isSubmitting = store.submittingRunIds.contains(run.runId)
        let islandTitle = run.islandId.flatMap { islandNames[$0] } ?? (isEnglish ? "Decision Journal" : "选择日志")
        let decisionTitle = trigger.decisionTitle?.trimmingCharacters(in: .whitespacesAndNewlines)
        let originalThesis = trigger.originalThesis?.trimmingCharacters(in: .whitespacesAndNewlines)

        let outcomeBinding = Binding<String>(
            get: { outcomeDraftsByRunId[run.runId] ?? "" },
            set: { outcomeDraftsByRunId[run.runId] = $0 }
        )
        let reflectionBinding = Binding<String>(
            get: { reflectionDraftsByRunId[run.runId] ?? "" },
            set: { reflectionDraftsByRunId[run.runId] = $0 }
        )
        let canWriteBack = !outcomeBinding.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !isSubmitting

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .center, spacing: 6) {
                if isUnread {
                    Circle()
                        .fill(DesignTokens.toneColor(.warning))
                        .frame(width: 7, height: 7)
                }
                categoryCapsule(.needsYourTake)
                Spacer(minLength: 4)
                Button {
                    onOpenIsland?(run.islandId ?? "decision_journal")
                } label: {
                    Text(islandTitle)
                        .font(.caption2)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(Color.secondary.opacity(0.12), in: Capsule())
                }
                .buttonStyle(.plain)
            }

            Text(decisionTitle?.isEmpty == false ? decisionTitle! : run.title)
                .font(.subheadline.weight(.semibold))
                .fixedSize(horizontal: false, vertical: true)

            if let originalThesis, !originalThesis.isEmpty {
                VStack(alignment: .leading, spacing: 3) {
                    Text(isEnglish ? "Your note back then" : "当时写下的原话")
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(.secondary)
                    Text("“\(originalThesis)”")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 7)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }

            Text(
                isEnglish
                    ? "Looking back now, would you still make the same call?"
                    : "现在回头看，你还会这样选吗？"
            )
            .font(.callout.weight(.medium))
            .foregroundStyle(.primary)

            if isUnread {
                VStack(alignment: .leading, spacing: 6) {
                    TextField(
                        isEnglish ? "What actually happened?" : "写下实际发生的结果…",
                        text: outcomeBinding,
                        axis: .vertical
                    )
                    .lineLimit(2...4)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel(isEnglish ? "Actual outcome" : "实际发生的结果")

                    TextField(
                        isEnglish ? "Brief reflection (optional)" : "一句复盘或感受（可选）",
                        text: reflectionBinding
                    )
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel(isEnglish ? "Reflection" : "简短复盘")
                }

                HStack(spacing: DesignTokens.Spacing.sm) {
                    Button {
                        let outcome = outcomeDraftsByRunId[run.runId] ?? ""
                        let reflection = reflectionDraftsByRunId[run.runId] ?? ""
                        Task {
                            let ok = await store.submitDecisionCheckinOutcome(
                                run: run,
                                actualOutcome: outcome,
                                reflection: reflection
                            )
                            if ok {
                                outcomeDraftsByRunId.removeValue(forKey: run.runId)
                                reflectionDraftsByRunId.removeValue(forKey: run.runId)
                            }
                        }
                    } label: {
                        if isSubmitting {
                            ProgressView().controlSize(.small)
                        } else {
                            Label(
                                isEnglish ? "Write to Decision Journal" : "写回选择日志",
                                systemImage: "checkmark.circle"
                            )
                        }
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(!canWriteBack)

                    Button {
                        Task { _ = await store.snoozeDecisionCheckin(run: run, days: 7) }
                    } label: {
                        Text(isEnglish ? "Ask me later" : "改天再说")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(isSubmitting)
                }
            } else {
                Text(
                    run.status == "dismissed"
                        ? (isEnglish ? "Snoozed for later" : "已顺延，改天再问")
                        : (isEnglish ? "Written back to Decision Journal" : "已写回选择日志")
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 6)
    }

    private func recentRunRow(_ run: AgentRoutineRunModel) -> some View {
        let isUnread = run.status == "unread"
        let islandTitle = run.islandId.flatMap { islandNames[$0] }
        let category = RoutineRunCategory.classify(run: run, routine: store.routine(for: run))
        let safeWidget = run.widgetJson.flatMap {
            MiniWidgetPayload.decodeSafe(from: $0, maxBytes: MiniWidgetPayload.maxRoutineWidgetBytes)
        }

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .center, spacing: 6) {
                if isUnread {
                    Circle()
                        .fill(Color.accentColor)
                        .frame(width: 7, height: 7)
                }
                categoryCapsule(category)
                Spacer(minLength: 4)
                if let islandTitle {
                    Button {
                        if let id = run.islandId {
                            onOpenIsland?(id)
                        }
                    } label: {
                        Text(islandTitle)
                            .font(.caption2)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(Color.secondary.opacity(0.12), in: Capsule())
                    }
                    .buttonStyle(.plain)
                }
            }

            Text(run.title)
                .font(.subheadline.weight(.semibold))
                .lineLimit(2)

            Text(run.summaryMarkdown)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            if let safeWidget {
                MiniWidgetBubbleView(
                    payload: safeWidget,
                    accentColor: .accentColor,
                    pinButtonTitle: isEnglish ? "Preview Change" : "预览调整",
                    onPin: onPreviewAdjustment.map { handler in { _ in handler(run) } }
                )
            }

            HStack(spacing: DesignTokens.Spacing.sm) {
                if let onPreviewAdjustment {
                    Button {
                        onPreviewAdjustment(run)
                    } label: {
                        Label(isEnglish ? "Preview Change" : "预览调整", systemImage: "sparkles")
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                }

                Button {
                    Task { _ = await store.convertRunToTodo(run) }
                } label: {
                    Label(isEnglish ? "Add To-Do" : "转为待办", systemImage: "checklist")
                }
                .buttonStyle(.bordered)
                .controlSize(.small)

                if isUnread {
                    Button {
                        Task { await store.markRunStatus(run, status: "read") }
                    } label: {
                        Text(isEnglish ? "Mark Read" : "标为已读")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
            }
        }
        .padding(.vertical, 4)
    }

    // MARK: - Tab 2: My Rules (我的规则)

    private var rulesSection: some View {
        Section(isEnglish ? "My Rules" : "我的规则") {
            if store.routines.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text(isEnglish ? "No rules yet" : "还没有自动规则")
                        .font(.subheadline.weight(.medium))
                    Text(
                        isEnglish
                            ? "Add a weekly recap, a threshold check, or schedule a follow-up in Decision Journal."
                            : "可以新建每周小结、阈值留意，或在「选择日志」里约定两周后回访。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    Button(isEnglish ? "New Rule" : "新建规则") {
                        isCreateSheetPresented = true
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
                .padding(.vertical, 6)
            } else {
                ForEach(store.routines) { routine in
                    routineRow(routine)
                }
            }
        }
    }

    private func routineRow(_ routine: AgentRoutineModel) -> some View {
        let subtitle: String = {
            if routine.triggerKind == "threshold" {
                return RoutineThresholdTrigger.decode(from: routine.triggerJson).humanDescription(isEnglish: isEnglish)
            }
            return RoutineScheduleTrigger.decode(from: routine.triggerJson).humanDescription(isEnglish: isEnglish)
        }()
        let scopeLabel = routine.islandId.flatMap { islandNames[$0] } ?? (isEnglish ? "All islands" : "全部小岛")
        let icon: String = {
            if routine.triggerKind == "threshold" {
                return "waveform.path.ecg"
            }
            if RoutineScheduleTrigger.decode(from: routine.triggerJson).isDecisionCheckin {
                return "bubble.and.pencil"
            }
            return "calendar.badge.clock"
        }()

        return HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: icon)
                .font(.body)
                .foregroundStyle(routine.enabled ? Color.accentColor : Color.secondary)
                .frame(width: 24)

            VStack(alignment: .leading, spacing: 2) {
                Text(routine.title)
                    .font(.subheadline.weight(.medium))
                    .lineLimit(1)
                Text("\(subtitle) · \(scopeLabel)")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }

            Spacer(minLength: 8)

            Toggle(
                isEnglish ? "Enable rule: \(routine.title)" : "开关规则：\(routine.title)",
                isOn: Binding(
                    get: { routine.enabled },
                    set: { newValue in
                        Task { await store.toggleRoutine(routine, enabled: newValue) }
                    }
                )
            )
            .labelsHidden()
            .accessibilityLabel(isEnglish ? "Enable rule: \(routine.title)" : "开关规则：\(routine.title)")
            .accessibilityValue(routine.enabled ? (isEnglish ? "On" : "已开启") : (isEnglish ? "Off" : "已关闭"))

            Button(role: .destructive) {
                pendingDeleteRoutine = routine
            } label: {
                Image(systemName: "trash")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 28, minHeight: 28)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isEnglish ? "Delete rule: \(routine.title)" : "删除规则：\(routine.title)")
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            Button(role: .destructive) {
                pendingDeleteRoutine = routine
            } label: {
                Label(isEnglish ? "Delete" : "删除", systemImage: "trash")
            }
        }
        .contextMenu {
            Button(role: .destructive) {
                pendingDeleteRoutine = routine
            } label: {
                Label(isEnglish ? "Delete Rule" : "删除规则", systemImage: "trash")
            }
        }
    }
}

// MARK: - Create Rule Sheet (Schedule & Threshold)

private struct RoutineCreateSheet: View {
    let islands: [IslandSummary]
    let onSave: (String, String, String?, String, String, String) async -> Void
    let onCancel: () -> Void

    @State private var title: String = ""
    @State private var promptText: String = ""
    @State private var selectedIslandId: String = ""
    @State private var triggerKind: String = "schedule"
    @State private var scheduleHour: Int = 18
    @State private var scheduleMinute: Int = 0
    @State private var selectedWeekdays: Set<Int> = [5] // Default: Friday
    @State private var metricLabel: String = ""
    @State private var thresholdOp: String = "gt"
    @State private var thresholdValueText: String = "300"
    @State private var cooldownBucket: String = "day"
    @State private var isSaving: Bool = false

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    var body: some View {
        NavigationStack {
            Form {
                Section(isEnglish ? "Basic Info" : "基本信息") {
                    TextField(isEnglish ? "Title (e.g. Friday Recap)" : "标题（如：每周五小结）", text: $title)
                    TextField(
                        isEnglish ? "What should Holm watch or summarize?" : "希望自动留意或整理什么内容？",
                        text: $promptText,
                        axis: .vertical
                    )
                    .lineLimit(2...4)

                    Picker(isEnglish ? "Scope" : "范围", selection: $selectedIslandId) {
                        Text(isEnglish ? "All islands" : "全部小岛").tag("")
                        ForEach(islands) { island in
                            Text(island.name).tag(island.islandId)
                        }
                    }
                }

                Section(isEnglish ? "When to Run" : "触发方式") {
                    Picker(isEnglish ? "Type" : "类型", selection: $triggerKind) {
                        Text(isEnglish ? "Schedule" : "定时提醒").tag("schedule")
                        Text(isEnglish ? "Threshold" : "阈值留意").tag("threshold")
                    }
                    .pickerStyle(.segmented)

                    if triggerKind == "schedule" {
                        Stepper(
                            isEnglish ? "Hour: \(String(format: "%02d", scheduleHour))" : "小时：\(String(format: "%02d", scheduleHour))",
                            value: $scheduleHour,
                            in: 0...23
                        )
                        Stepper(
                            isEnglish ? "Minute: \(String(format: "%02d", scheduleMinute))" : "分钟：\(String(format: "%02d", scheduleMinute))",
                            value: $scheduleMinute,
                            in: 0...59,
                            step: 5
                        )
                        weekdayPicker
                    } else {
                        TextField(isEnglish ? "Metric (e.g. P95 latency ms)" : "关注指标（如：P95 延迟 ms）", text: $metricLabel)
                        Picker(isEnglish ? "Condition" : "比较方式", selection: $thresholdOp) {
                            Text(isEnglish ? "Greater than (>)" : "大于 (>)").tag("gt")
                            Text(isEnglish ? "At least (≥)" : "大于等于 (≥)").tag("gte")
                            Text(isEnglish ? "Less than (<)" : "小于 (<)").tag("lt")
                            Text(isEnglish ? "At most (≤)" : "小于等于 (≤)").tag("lte")
                        }
                        TextField(isEnglish ? "Threshold value" : "阈值数字", text: $thresholdValueText)
                        Picker(isEnglish ? "Quiet interval" : "冷却频率", selection: $cooldownBucket) {
                            Text(isEnglish ? "Once a day" : "每天最多一次").tag("day")
                            Text(isEnglish ? "Once a week" : "每周最多一次").tag("week")
                            Text(isEnglish ? "Once a month" : "每月最多一次").tag("month")
                            Text(isEnglish ? "Only once" : "仅触发一次").tag("once")
                        }
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(isEnglish ? "New Rule" : "新建自动规则")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isEnglish ? "Cancel" : "取消") {
                        onCancel()
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEnglish ? "Save" : "保存") {
                        save()
                    }
                    .disabled(title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isSaving)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 440, minHeight: 460)
        #endif
    }

    private var weekdayPicker: some View {
        let labels = isEnglish
            ? ["M", "T", "W", "T", "F", "S", "S"]
            : ["一", "二", "三", "四", "五", "六", "日"]
        return VStack(alignment: .leading, spacing: 6) {
            Text(isEnglish ? "Days" : "重复日")
                .font(.caption)
                .foregroundStyle(.secondary)
            HStack(spacing: 6) {
                ForEach(1...7, id: \.self) { day in
                    let isSelected = selectedWeekdays.contains(day)
                    Button {
                        if isSelected {
                            selectedWeekdays.remove(day)
                        } else {
                            selectedWeekdays.insert(day)
                        }
                    } label: {
                        Text(labels[day - 1])
                            .font(.caption.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 28)
                            .background(
                                isSelected ? Color.accentColor : Color.secondary.opacity(0.14),
                                in: RoundedRectangle(cornerRadius: 7, style: .continuous)
                            )
                            .foregroundStyle(isSelected ? Color.white : Color.primary)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    private func save() {
        isSaving = true
        let islandScope = selectedIslandId.isEmpty ? nil : selectedIslandId
        let triggerJson: String
        if triggerKind == "threshold" {
            let val = Double(thresholdValueText.trimmingCharacters(in: .whitespacesAndNewlines)) ?? 0
            triggerJson = RoutineThresholdTrigger(
                metricLabel: metricLabel,
                op: thresholdOp,
                threshold: val
            ).encodedJson()
        } else {
            triggerJson = RoutineScheduleTrigger(
                hour: scheduleHour,
                minute: scheduleMinute,
                weekdays: Array(selectedWeekdays).sorted()
            ).encodedJson()
        }
        Task {
            await onSave(title, promptText, islandScope, triggerKind, triggerJson, cooldownBucket)
            isSaving = false
        }
    }
}
