import Foundation
import Observation
import SwiftUI

// MARK: - Routine Trigger Specs (Matches Local SQLite v8 `trigger_json`)

public struct RoutineScheduleTrigger: Sendable, Equatable, Codable {
    public var hour: Int
    public var minute: Int
    /// ISO weekday numbers `1` (Mon) ... `7` (Sun). Empty means every day.
    public var weekdays: [Int]

    public init(hour: Int = 9, minute: Int = 0, weekdays: [Int] = []) {
        self.hour = min(max(hour, 0), 23)
        self.minute = min(max(minute, 0), 59)
        self.weekdays = weekdays.filter { (1...7).contains($0) }.sorted()
    }

    public func encodedJson() -> String {
        let obj: [String: Any] = [
            "hour": hour,
            "minute": minute,
            "weekdays": weekdays,
        ]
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
        let hour = (dict["hour"] as? Int) ?? 9
        let minute = (dict["minute"] as? Int) ?? 0
        let weekdays = (dict["weekdays"] as? [Int]) ?? []
        return RoutineScheduleTrigger(hour: hour, minute: minute, weekdays: weekdays)
    }

    public func humanDescription(isEnglish: Bool) -> String {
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

// MARK: - Observable Routine Inbox Store

@Observable
@MainActor
public final class RoutineInboxStore {
    public private(set) var routines: [AgentRoutineModel] = []
    public private(set) var runs: [AgentRoutineRunModel] = []
    public private(set) var isLoading: Bool = false
    public private(set) var statusMessage: String?

    private let engine: any HolmEngineClient
    private let reminderScheduler: ReminderScheduler?

    public init(
        engine: any HolmEngineClient,
        reminderScheduler: ReminderScheduler? = nil
    ) {
        self.engine = engine
        self.reminderScheduler = reminderScheduler
    }

    public var unreadRuns: [AgentRoutineRunModel] {
        runs.filter { $0.status == "unread" }
    }

    public var unreadCount: Int {
        unreadRuns.count
    }

    public func refresh(islandId: String? = nil) async {
        isLoading = true
        defer { isLoading = false }
        async let fetchedRoutines = engine.listAgentRoutines(islandId: islandId, enabledOnly: false)
        async let fetchedRuns = engine.listAgentRoutineRuns(status: nil, limit: 60)
        do {
            routines = try await fetchedRoutines
            runs = try await fetchedRuns
        } catch {
            statusMessage = error.localizedDescription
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
            statusMessage = HolmKitL10n.isEnglish() ? "Routine added" : "已添加只读例行任务"
            // Immediately reconcile OS notifications so `holm.rem.routine.*` matches Rust's plan.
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
                await refresh()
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
                await refresh()
            }
        } catch {
            statusMessage = error.localizedDescription
        }
    }

    @discardableResult
    public func convertRunToTodo(_ run: AgentRoutineRunModel) async -> Bool {
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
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
            await refresh()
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

// MARK: - Routine Inbox View (Strictly Read-Only, Zero Engineering Jargon)

public struct RoutineInboxView: View {
    @Bindable public var store: RoutineInboxStore
    public let islands: [IslandSummary]
    public let onPreviewAdjustment: ((AgentRoutineRunModel) -> Void)?
    public let onOpenIsland: ((String) -> Void)?
    public let onClose: (() -> Void)?

    @State private var isCreateSheetPresented: Bool = false
    @State private var showHistoryRuns: Bool = false

    public init(
        store: RoutineInboxStore,
        islands: [IslandSummary] = [],
        onPreviewAdjustment: ((AgentRoutineRunModel) -> Void)? = nil,
        onOpenIsland: ((String) -> Void)? = nil,
        onClose: (() -> Void)? = nil
    ) {
        self.store = store
        self.islands = islands
        self.onPreviewAdjustment = onPreviewAdjustment
        self.onOpenIsland = onOpenIsland
        self.onClose = onClose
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
                readOnlyAssuranceSection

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
                        }
                    }
                }

                briefingsSection
                routinesSection
            }
            .navigationTitle(isEnglish ? "Routine Briefings" : "例行简报箱")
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
                        Label(isEnglish ? "New Routine" : "新建例行", systemImage: "plus")
                    }
                }
            }
            .task {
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
                        }
                    },
                    onCancel: {
                        isCreateSheetPresented = false
                    }
                )
            }
        }
    }

    private var readOnlyAssuranceSection: some View {
        Section {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "lock.shield.fill")
                    .font(.title3)
                    .foregroundStyle(DesignTokens.toneColor(.positive))
                VStack(alignment: .leading, spacing: 2) {
                    Text(isEnglish ? "Read-Only Local Assistant" : "本地只读守护")
                        .font(.subheadline.weight(.semibold))
                    Text(
                        isEnglish
                            ? "Routines only summarize your records and never change them silently."
                            : "例行任务仅在本机整理简报，绝不会擅自改动或删除你的任何记录。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
            }
            .padding(.vertical, 2)
        }
    }

    private var briefingsSection: some View {
        Section {
            if displayedRuns.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text(
                        showHistoryRuns
                            ? (isEnglish ? "No briefings yet" : "还没有例行简报")
                            : (isEnglish ? "All caught up" : "未读简报已全部看完")
                    )
                    .font(.subheadline.weight(.medium))
                    Text(
                        isEnglish
                            ? "Scheduled check-ins and threshold alerts will appear here."
                            : "定时汇总与阈值提醒触发后会出现在这里，方便你随时预览或转为待办。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                .padding(.vertical, 6)
            } else {
                ForEach(displayedRuns) { run in
                    briefingRow(run)
                }
            }
        } header: {
            HStack {
                Text(
                    isEnglish
                        ? "Briefings (\(store.unreadCount) unread)"
                        : "简报（\(store.unreadCount) 未读）"
                )
                Spacer()
                Button(showHistoryRuns ? (isEnglish ? "Unread Only" : "只看未读") : (isEnglish ? "Show All" : "查看全部")) {
                    showHistoryRuns.toggle()
                }
                .font(.caption)
                .textCase(nil)
            }
        }
    }

    private func briefingRow(_ run: AgentRoutineRunModel) -> some View {
        let isUnread = run.status == "unread"
        let islandTitle = run.islandId.flatMap { islandNames[$0] }
        let safeWidget = run.widgetJson.flatMap {
            MiniWidgetPayload.decodeSafe(from: $0, maxBytes: MiniWidgetPayload.maxRoutineWidgetBytes)
        }

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                if isUnread {
                    Circle()
                        .fill(Color.accentColor)
                        .frame(width: 7, height: 7)
                }
                Text(run.title)
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(2)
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

    private var routinesSection: some View {
        Section(isEnglish ? "Routines" : "例行任务") {
            if store.routines.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text(isEnglish ? "No routines yet" : "还没有例行任务")
                        .font(.subheadline.weight(.medium))
                    Text(
                        isEnglish
                            ? "Create a weekly digest or a gentle threshold check."
                            : "试试新建每周汇总，或在数值超过阈值时自动整理简报。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    Button(isEnglish ? "Create Routine" : "新建例行任务") {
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
        let icon = routine.triggerKind == "threshold" ? "waveform.path.ecg" : "calendar.badge.clock"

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
                "",
                isOn: Binding(
                    get: { routine.enabled },
                    set: { newValue in
                        Task { await store.toggleRoutine(routine, enabled: newValue) }
                    }
                )
            )
            .labelsHidden()
        }
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            Button(role: .destructive) {
                Task { await store.deleteRoutine(routine) }
            } label: {
                Label(isEnglish ? "Delete" : "删除", systemImage: "trash")
            }
        }
        .contextMenu {
            Button(role: .destructive) {
                Task { await store.deleteRoutine(routine) }
            } label: {
                Label(isEnglish ? "Delete Routine" : "删除例行任务", systemImage: "trash")
            }
        }
    }
}

// MARK: - Create Routine Sheet (Schedule & Threshold)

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
                    TextField(isEnglish ? "Title (e.g. Friday Digest)" : "标题（如：每周五总结）", text: $title)
                    TextField(
                        isEnglish ? "What should be summarized?" : "希望自动整理什么内容？",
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
                        Text(isEnglish ? "Threshold" : "阈值触发").tag("threshold")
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
                        TextField(isEnglish ? "Metric (e.g. Daily caffeine)" : "关注指标（如：单日咖啡因）", text: $metricLabel)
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
            .navigationTitle(isEnglish ? "New Routine" : "新建只读例行")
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
