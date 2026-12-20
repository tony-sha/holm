import Foundation
import SwiftUI

// MARK: - Sync status pill (Hub / Detail toolbar)

/// Compact status pill reflecting `SyncCoordinator.phase` and unresolved fork/quarantine alerts.
public struct SyncStatusPillView: View {
    @Bindable public var coordinator: SyncCoordinator
    public let onTap: () -> Void

    public init(coordinator: SyncCoordinator, onTap: @escaping () -> Void) {
        self.coordinator = coordinator
        self.onTap = onTap
    }

    public var body: some View {
        Button(action: onTap) {
            HStack(spacing: DesignTokens.Spacing.xs) {
                statusIcon
                Text(statusLabel)
                    .font(.caption.weight(.medium))
                    .lineLimit(1)
                if coordinator.hasAlerts {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .font(.caption2)
                        .foregroundStyle(.orange)
                }
            }
            .padding(.horizontal, DesignTokens.Spacing.sm)
            .padding(.vertical, 4)
            .background(pillColor.opacity(0.12), in: Capsule())
            .foregroundStyle(pillColor)
        }
        .buttonStyle(.plain)
        .help(statusTooltip)
    }

    @ViewBuilder
    private var statusIcon: some View {
        switch coordinator.phase {
        case .notConfigured:
            Image(systemName: "icloud.slash")
                .font(.caption)
        case .idle:
            Image(systemName: coordinator.pendingPushCount > 0 ? "icloud.and.arrow.up" : "checkmark.icloud")
                .font(.caption)
        case .syncing:
            ProgressView()
                .controlSize(.mini)
        case .retrying:
            Image(systemName: "arrow.triangle.2.circlepath")
                .font(.caption)
        case .failed:
            Image(systemName: "exclamationmark.icloud")
                .font(.caption)
        }
    }

    private var statusLabel: String {
        switch coordinator.phase {
        case .notConfigured:
            return "未开启同步"
        case .idle:
            if coordinator.pendingPushCount > 0 {
                return "待同步 (\(coordinator.pendingPushCount))"
            }
            return "已加密同步"
        case let .syncing(activity):
            return activity == .pulling ? "拉取中..." : "上传中..."
        case let .retrying(attempt, _):
            return "重试中 (#\(attempt))"
        case let .failed(failure):
            return failure.kind == .bookmarkInvalid ? "目录授权失效" : "同步异常"
        }
    }

    private var pillColor: Color {
        switch coordinator.phase {
        case .notConfigured:
            return .secondary
        case .idle:
            return coordinator.hasAlerts ? .orange : .green
        case .syncing:
            return .accentColor
        case .retrying:
            return .orange
        case .failed:
            return .red
        }
    }

    private var statusTooltip: String {
        var parts: [String] = []
        if let kind = coordinator.backendConfig?.kind.title {
            parts.append("后端：\(kind)")
        }
        if let lastSyncedAt = coordinator.lastSyncedAt {
            parts.append("上次同步：\(lastSyncedAt.formatted(date: .omitted, time: .shortened))")
        }
        if case let .failed(failure) = coordinator.phase {
            parts.append(failure.message)
        } else if case let .retrying(_, failure) = coordinator.phase {
            parts.append(failure.message)
        }
        return parts.isEmpty ? "配置跨端端到端同步" : parts.joined(separator: " · ")
    }
}

// MARK: - Island-level alert banner (for IslandDetailContainer)

/// Non-intrusive banner placed at the top of `IslandDetailContainer` when an island has
/// active revision forks, Gate 2/3 quarantined revisions, schema-record conflicts, or key/folder issues.
public struct SyncAlertBannerView: View {
    @Bindable public var coordinator: SyncCoordinator
    public let islandId: String?
    public let onOpenTimeMachine: () -> Void
    public let onOpenSyncSettings: () -> Void

    public init(
        coordinator: SyncCoordinator,
        islandId: String?,
        onOpenTimeMachine: @escaping () -> Void,
        onOpenSyncSettings: @escaping () -> Void
    ) {
        self.coordinator = coordinator
        self.islandId = islandId
        self.onOpenTimeMachine = onOpenTimeMachine
        self.onOpenSyncSettings = onOpenSyncSettings
    }

    private var islandForks: [RevisionBranchInfo] {
        guard let islandId else { return [] }
        return coordinator.forks(for: islandId)
    }

    private var islandQuarantined: [RevisionBranchInfo] {
        guard let islandId else { return [] }
        return coordinator.quarantined(for: islandId)
    }

    private var islandSchemaConflicts: [SchemaRecordConflict] {
        guard let islandId else { return coordinator.schemaConflicts }
        return coordinator.schemaConflicts.filter { $0.islandId == islandId }
    }

    private var hasVisibleContent: Bool {
        coordinator.needsFolderReauthorization
            || coordinator.keyMismatchBlobCount > 0
            || !islandForks.isEmpty
            || !islandQuarantined.isEmpty
            || !islandSchemaConflicts.isEmpty
    }

    public var body: some View {
        if hasVisibleContent {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                if coordinator.needsFolderReauthorization {
                    alertRow(
                        icon: "folder.badge.questionmark",
                        tint: .red,
                        title: "同步目录授权已失效",
                        detail: "请重新选择共享文件夹以恢复同步。",
                        actionTitle: "重新授权",
                        action: onOpenSyncSettings
                    )
                }

                if coordinator.keyMismatchBlobCount > 0 {
                    alertRow(
                        icon: "key.slash",
                        tint: .orange,
                        title: "检测到 \(coordinator.keyMismatchBlobCount) 个密钥不匹配的远端密文",
                        detail: "请确认本机与另一台设备导入了同一份恢复码或助记词。",
                        actionTitle: "检查密钥",
                        action: onOpenSyncSettings
                    )
                }

                if !islandForks.isEmpty {
                    alertRow(
                        icon: "arrow.triangle.branch",
                        tint: .orange,
                        title: "检测到 \(islandForks.count) 个并发版本分叉",
                        detail: "多台设备离线修改了小岛结构，旧分支已完整保留，可在 Time Machine 查看或切换。",
                        actionTitle: "打开 Time Machine",
                        action: onOpenTimeMachine
                    )
                }

                if !islandQuarantined.isEmpty {
                    alertRow(
                        icon: "shield.lefthalf.filled.trianglebadge.exclamationmark",
                        tint: .red,
                        title: "有 \(islandQuarantined.count) 个远端版本已被安全隔离",
                        detail: "该版本未通过 Gate 2/3 一致性校验，本地现有版本与记录未受影响。",
                        actionTitle: "查看详情",
                        action: onOpenTimeMachine
                    )
                }

                if !islandSchemaConflicts.isEmpty {
                    HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                        Image(systemName: "exclamationmark.triangle")
                            .foregroundStyle(.orange)
                        VStack(alignment: .leading, spacing: 2) {
                            Text("收到 \(islandSchemaConflicts.count) 条与当前 Schema 不兼容的远端记录")
                                .font(.caption.weight(.semibold))
                            if let first = islandSchemaConflicts.first {
                                Text("\(first.entity).\(first.fieldName)：\(first.hint)")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        Spacer()
                        Button("忽略") {
                            coordinator.dismissSchemaConflicts()
                        }
                        .font(.caption)
                        .buttonStyle(.bordered)
                        .controlSize(.mini)
                    }
                }
            }
            .padding(DesignTokens.Spacing.sm)
            .background(DesignTokens.cardBackground)
            .overlay(alignment: .bottom) {
                Divider()
            }
        }
    }

    private func alertRow(
        icon: String,
        tint: Color,
        title: String,
        detail: String,
        actionTitle: String,
        action: @escaping () -> Void
    ) -> some View {
        HStack(alignment: .center, spacing: DesignTokens.Spacing.sm) {
            Image(systemName: icon)
                .foregroundStyle(tint)
            VStack(alignment: .leading, spacing: 1) {
                Text(title)
                    .font(.caption.weight(.semibold))
                Text(detail)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button(actionTitle, action: action)
                .font(.caption)
                .buttonStyle(.bordered)
                .controlSize(.mini)
        }
    }
}

// MARK: - Time Machine fork / quarantine section

/// Drop-in `Section` for `TimeMachineView` displaying concurrent fork branches (`active_fork`)
/// and Gate 2/3 quarantined revisions (`quarantined`) for the current island.
public struct TimeMachineSyncBranchesSection: View {
    @Bindable public var coordinator: SyncCoordinator
    public let islandId: String?
    public let onSelectBranchToRollback: ((String) -> Void)?

    @State private var branches: [RevisionBranchInfo] = []
    @State private var actionError: String?

    public init(
        coordinator: SyncCoordinator,
        islandId: String?,
        onSelectBranchToRollback: ((String) -> Void)? = nil
    ) {
        self.coordinator = coordinator
        self.islandId = islandId
        self.onSelectBranchToRollback = onSelectBranchToRollback
    }

    private var visibleBranches: [RevisionBranchInfo] {
        guard let islandId else { return [] }
        let live = coordinator.forks(for: islandId) + coordinator.quarantined(for: islandId)
        if !live.isEmpty { return live }
        return branches.filter { $0.status != .resolved }
    }

    public var body: some View {
        Group {
            if !visibleBranches.isEmpty {
                Section("跨端分支与隔离状态") {
                    if let actionError {
                        Text(actionError)
                            .font(.caption)
                            .foregroundStyle(.red)
                    }

                    ForEach(visibleBranches) { branch in
                        branchRow(branch)
                    }
                }
            }
        }
        .task(id: islandId) {
            await reloadBranches()
        }
    }

    private func branchRow(_ branch: RevisionBranchInfo) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            HStack(spacing: DesignTokens.Spacing.xs) {
                Text(branch.status == .activeFork ? "并发分叉" : "安全隔离")
                    .font(.caption2.weight(.semibold))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(
                        (branch.status == .activeFork ? Color.orange : Color.red).opacity(0.16),
                        in: Capsule()
                    )
                    .foregroundStyle(branch.status == .activeFork ? .orange : .red)

                Text(branch.summary)
                    .font(.subheadline.weight(.medium))

                Spacer()

                Text(branch.deviceId)
                    .font(.caption2.monospaced())
                    .foregroundStyle(.secondary)
            }

            if let diagText = Self.formatDiagnosticSummary(branch.diagnosticJson) {
                Text(diagText)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            HStack {
                Text(
                    Date(timeIntervalSince1970: Double(branch.detectedAtMs) / 1000.0)
                        .formatted(date: .abbreviated, time: .shortened)
                )
                .font(.caption2)
                .foregroundStyle(.secondary)

                Spacer()

                if branch.status == .activeFork {
                    if let onSelectBranchToRollback {
                        Button("切换到此分支") {
                            onSelectBranchToRollback(branch.branchRevId)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }

                    Button("标记已解决") {
                        Task {
                            do {
                                actionError = nil
                                try await coordinator.resolveFork(branch)
                                await reloadBranches()
                            } catch {
                                actionError = error.localizedDescription
                            }
                        }
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
            }
        }
        .padding(.vertical, 4)
    }

    private func reloadBranches() async {
        guard let islandId else {
            branches = []
            return
        }
        await coordinator.refreshForkState(islandIds: [islandId])
        branches = coordinator.forks(for: islandId) + coordinator.quarantined(for: islandId)
    }

    public static func formatDiagnosticSummary(_ diagnosticJson: String?) -> String? {
        guard let diagnosticJson, !diagnosticJson.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              let data = diagnosticJson.data(using: .utf8) else {
            return nil
        }
        if let diagnostics = try? JSONDecoder().decode([DiagnosticError].self, from: data),
           !diagnostics.isEmpty {
            return diagnostics.map { "[\($0.gate)/\($0.errorCode)] \($0.message)" }.joined(separator: "；")
        }
        if let single = try? JSONDecoder().decode(DiagnosticError.self, from: data) {
            return "[\(single.gate)/\(single.errorCode)] \(single.message)"
        }
        return diagnosticJson
    }
}
