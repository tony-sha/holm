import SwiftUI

#if os(macOS)
import AppKit
#elseif os(iOS)
import UIKit
#endif

/// Bilingual settings panel for local declarative reminders (global or per-island scope).
///
/// Designed for Integrator to mount inside the macOS/iOS `⋯ → 提醒与节律…` sheet.
public struct ReminderSettingsView: View {
    public let engine: any ReminderEngineProtocol
    public let scheduler: ReminderScheduler
    /// `nil` edits the global scope (`__global__`); otherwise edits a single island scope.
    public let islandId: String?
    public let islandName: String?
    public let language: AppLanguage?
    public let onDismiss: (() -> Void)?

    @State private var enabled: Bool = true
    @State private var quietHoursEnabled: Bool = false
    @State private var quietStartTime: Date = Self.dateFromMinutes(22 * 60)
    @State private var quietEndTime: Date = Self.dateFromMinutes(7 * 60)
    @State private var islandReminders: [ReminderSpecSummary] = []
    @State private var recentFireLog: [ReminderFireLogRecord] = []
    @State private var isLoading: Bool = true
    @State private var feedbackMessage: String?
    @State private var feedbackIsError: Bool = false

    private var scopeId: String {
        islandId ?? ReminderConstants.globalScopeId
    }

    private func t(en: String, zh: String) -> String {
        ReminderL10n.string(en: en, zh: zh, language: language)
    }

    public init(
        engine: any ReminderEngineProtocol,
        scheduler: ReminderScheduler,
        islandId: String? = nil,
        islandName: String? = nil,
        language: AppLanguage? = nil,
        onDismiss: (() -> Void)? = nil
    ) {
        self.engine = engine
        self.scheduler = scheduler
        self.islandId = islandId
        self.islandName = islandName
        self.language = language
        self.onDismiss = onDismiss
    }

    public var body: some View {
        NavigationStack {
            Form {
                permissionSection
                switchAndQuietHoursSection
                if let islandId, !islandId.isEmpty {
                    islandRulesSection
                    fireLogSection
                }
                #if os(macOS)
                macOSAdHocNoticeSection
                #endif
                if let feedbackMessage {
                    Section {
                        Label(
                            feedbackMessage,
                            systemImage: feedbackIsError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill"
                        )
                        .foregroundStyle(feedbackIsError ? .red : .green)
                        .font(.subheadline)
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(
                islandName.map { name in
                    t(en: "Reminders · \(name)", zh: "提醒与节律 · \(name)")
                } ?? t(en: "Reminders & Rhythm", zh: "提醒与节律")
            )
            .toolbar {
                if let onDismiss {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t(en: "Done", zh: "完成")) { onDismiss() }
                    }
                }
            }
            .task {
                await loadState()
            }
        }
        #if os(macOS)
        .frame(minWidth: 460, minHeight: 420)
        #endif
    }

    private var permissionSection: some View {
        Section {
            HStack {
                Label {
                    Text(t(en: "Notification Permission", zh: "系统通知权限"))
                } icon: {
                    Image(systemName: permissionSymbol)
                        .foregroundStyle(permissionColor)
                }
                Spacer()
                Text(permissionLabel)
                    .foregroundStyle(.secondary)
                    .font(.subheadline)
            }

            if scheduler.permissionStatus == .notDetermined && scheduler.isNotificationCenterAvailable {
                Button(t(en: "Enable Notifications", zh: "开启系统通知")) {
                    Task {
                        let granted = await scheduler.requestAuthorizationIfNeeded()
                        if granted {
                            await scheduler.reconcile(reason: .prefsChanged(scopeId))
                            setFeedback(
                                en: "Notifications enabled and schedule synced.",
                                zh: "系统通知已开启，提醒计划已同步。",
                                isError: false
                            )
                        } else {
                            setFeedback(
                                en: "Permission was not granted.",
                                zh: "未获得系统通知权限。",
                                isError: true
                            )
                        }
                    }
                }
            } else if scheduler.permissionStatus == .denied {
                Button(t(en: "Open System Settings", zh: "打开系统设置")) {
                    openSystemNotificationSettings()
                }
            } else if scheduler.permissionStatus == .unavailable {
                Text(
                    t(
                        en: "Running outside an .app bundle; system notifications are safely skipped.",
                        zh: "当前运行在非 .app 环境中，已安全跳过系统通知中心。"
                    )
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }
        } header: {
            Text(t(en: "System Status", zh: "系统状态"))
        } footer: {
            Text(
                t(
                    en: "All reminders are calculated locally on this device. Zero cloud push, zero network.",
                    zh: "所有提醒均在本机离线计算，零云端推送、零网络请求。"
                )
            )
        }
    }

    private var switchAndQuietHoursSection: some View {
        Section {
            Toggle(
                islandId == nil
                    ? t(en: "Enable Local Reminders", zh: "启用全局本地提醒")
                    : t(en: "Enable Reminders for This Island", zh: "启用当前小岛提醒"),
                isOn: $enabled
            )
            .onChange(of: enabled) { _, newValue in
                guard !isLoading else { return }
                Task {
                    if newValue {
                        _ = await scheduler.requestAuthorizationIfNeeded()
                    }
                    await savePrefs()
                }
            }

            Toggle(t(en: "Quiet Hours", zh: "静默时段"), isOn: $quietHoursEnabled)
                .disabled(!enabled)
                .onChange(of: quietHoursEnabled) { _, _ in
                    guard !isLoading else { return }
                    Task { await savePrefs() }
                }

            if quietHoursEnabled && enabled {
                DatePicker(
                    t(en: "Start", zh: "开始时间"),
                    selection: $quietStartTime,
                    displayedComponents: .hourAndMinute
                )
                .onChange(of: quietStartTime) { _, _ in
                    guard !isLoading else { return }
                    Task { await savePrefs() }
                }

                DatePicker(
                    t(en: "End", zh: "结束时间"),
                    selection: $quietEndTime,
                    displayedComponents: .hourAndMinute
                )
                .onChange(of: quietEndTime) { _, _ in
                    guard !isLoading else { return }
                    Task { await savePrefs() }
                }
            }
        } header: {
            Text(t(en: "Schedule & Quiet Hours", zh: "开关与静默时段"))
        } footer: {
            Text(
                t(
                    en: "Reminders falling inside quiet hours are automatically deferred to the end time.",
                    zh: "落在静默时段内的提醒将自动顺延至结束时刻。"
                )
            )
        }
    }

    private var islandRulesSection: some View {
        Section {
            if islandReminders.isEmpty {
                Text(
                    t(
                        en: "No declarative reminders configured in this island yet.",
                        zh: "当前小岛尚未配置声明式提醒规则。"
                    )
                )
                .font(.subheadline)
                .foregroundStyle(.secondary)
            } else {
                ForEach(islandReminders) { rule in
                    VStack(alignment: .leading, spacing: 4) {
                        HStack {
                            Text(rule.title)
                                .font(.body.weight(.medium))
                            Spacer()
                            Text(ruleKindLabel(rule.ruleKind))
                                .font(.caption.weight(.medium))
                                .padding(.horizontal, 8)
                                .padding(.vertical, 2)
                                .background(Color.secondary.opacity(0.14), in: Capsule())
                        }
                        HStack(spacing: 8) {
                            Text(rule.ruleDetail)
                                .font(.caption.monospaced())
                                .foregroundStyle(.secondary)
                            if !rule.enabled {
                                Text(t(en: "Disabled", zh: "已停用"))
                                    .font(.caption)
                                    .foregroundStyle(.orange)
                            }
                        }
                        if !rule.body.isEmpty {
                            Text(rule.body)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .padding(.vertical, 2)
                }
            }
        } header: {
            Text(t(en: "Configured Rules", zh: "已配置的提醒规则"))
        }
    }

    private var fireLogSection: some View {
        Section {
            if recentFireLog.isEmpty {
                Text(t(en: "No recent reminder triggers.", zh: "暂无最近触发记录。"))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(recentFireLog) { entry in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(entry.reminderId)
                            .font(.subheadline.monospaced())
                        Text(entry.windowBucket)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }
        } header: {
            Text(t(en: "Recent Deduplication Log", zh: "最近防抖记录"))
        }
    }

    #if os(macOS)
    private var macOSAdHocNoticeSection: some View {
        Section {
            Label {
                Text(
                    t(
                        en: "If notifications stop arriving after updating a local test build, re-enable Holm in System Settings → Notifications.",
                        zh: "本地测试版更新后若未收到通知，请在「系统设置 → 通知」中重新开启 Holm 通知权限。"
                    )
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            } icon: {
                Image(systemName: "info.circle")
                    .foregroundStyle(.secondary)
            }
        }
    }
    #endif

    private var permissionSymbol: String {
        switch scheduler.permissionStatus {
        case .authorized, .provisional:
            return "bell.badge.fill"
        case .denied:
            return "bell.slash.fill"
        case .notDetermined:
            return "bell"
        case .unavailable:
            return "bell.badge.slash"
        }
    }

    private var permissionColor: Color {
        switch scheduler.permissionStatus {
        case .authorized, .provisional:
            return .green
        case .denied:
            return .red
        case .notDetermined, .unavailable:
            return .secondary
        }
    }

    private var permissionLabel: String {
        switch scheduler.permissionStatus {
        case .authorized:
            return t(en: "Allowed", zh: "已允许")
        case .provisional:
            return t(en: "Provisional", zh: "临时允许")
        case .denied:
            return t(en: "Denied", zh: "已拒绝")
        case .notDetermined:
            return t(en: "Not Requested", zh: "尚未请求")
        case .unavailable:
            return t(en: "Unavailable", zh: "当前环境不可用")
        }
    }

    private func ruleKindLabel(_ kind: String) -> String {
        switch kind {
        case "recurring_schedule":
            return t(en: "Recurring", zh: "定时节律")
        case "record_date_lead_time":
            return t(en: "Due Lead Time", zh: "到期提前")
        case "local_threshold":
            return t(en: "Threshold", zh: "阈值提醒")
        default:
            return kind
        }
    }

    private func loadState() async {
        isLoading = true
        await scheduler.refreshPermissionStatus()
        do {
            let prefs = try await engine.getReminderPrefs(scopeId: scopeId)
            enabled = prefs.enabled
            if let start = prefs.quietStartMin, let end = prefs.quietEndMin {
                quietHoursEnabled = true
                quietStartTime = Self.dateFromMinutes(Int(start))
                quietEndTime = Self.dateFromMinutes(Int(end))
            } else {
                quietHoursEnabled = false
            }

            if let islandId, !islandId.isEmpty {
                islandReminders = try await engine.listIslandReminders(islandId: islandId)
                recentFireLog = try await engine.listReminderFireLog(islandId: islandId, limit: 10)
            }
        } catch {
            setFeedback(en: error.localizedDescription, zh: error.localizedDescription, isError: true)
        }
        isLoading = false
    }

    private func savePrefs() async {
        let startMin: Int32? = quietHoursEnabled ? Int32(Self.minutesFromDate(quietStartTime)) : nil
        let endMin: Int32? = quietHoursEnabled ? Int32(Self.minutesFromDate(quietEndTime)) : nil
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000.0)
        do {
            try await engine.setReminderPrefs(
                scopeId: scopeId,
                enabled: enabled,
                quietStartMin: startMin,
                quietEndMin: endMin,
                nowMs: nowMs
            )
            await scheduler.reconcile(reason: .prefsChanged(scopeId))
            setFeedback(
                en: "Reminder preferences saved.",
                zh: "提醒设置已保存并重新对账。",
                isError: false
            )
        } catch {
            setFeedback(en: error.localizedDescription, zh: error.localizedDescription, isError: true)
        }
    }

    private func setFeedback(en: String, zh: String, isError: Bool) {
        feedbackMessage = t(en: en, zh: zh)
        feedbackIsError = isError
    }

    private static func dateFromMinutes(_ totalMinutes: Int) -> Date {
        let clamped = max(0, min(1439, totalMinutes))
        var components = Calendar.current.dateComponents([.year, .month, .day], from: Date())
        components.hour = clamped / 60
        components.minute = clamped % 60
        components.second = 0
        return Calendar.current.date(from: components) ?? Date()
    }

    private static func minutesFromDate(_ date: Date) -> Int {
        let components = Calendar.current.dateComponents([.hour, .minute], from: date)
        let hour = components.hour ?? 0
        let minute = components.minute ?? 0
        return max(0, min(1439, hour * 60 + minute))
    }

    private func openSystemNotificationSettings() {
        #if os(macOS)
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.notifications") {
            NSWorkspace.shared.open(url)
        }
        #elseif os(iOS)
        if let url = URL(string: UIApplication.openSettingsURLString) {
            UIApplication.shared.open(url)
        }
        #endif
    }
}
