#if os(macOS)
import AppKit
import HolmKit
import SwiftUI

/// macOS 设置页「外部助手接入」面板（Design v2 §3.3）。
/// - 检测 `PATH` / `~/.local/bin` / `/usr/local/bin` / `/opt/homebrew/bin` 中的 `holm` CLI，支持用户态安装至 `~/.local/bin`（无静默 sudo）。
/// - 一键复制 Claude Desktop / Claude Code / Cursor / Codex 四客户端标准 MCP JSON 配置（默认只读）。
/// - 逐岛管理「读取 / 读写记录 / 修改结构」三态开关。
/// - 展示本地操作记录并支持一键回滚结构变更与一键恢复已删除记录。
public struct AgentMcpSettingsView: View {
    @Bindable public var appModel: HolmAppModel

    @State private var cliPath: String?
    @State private var isCheckingCli = false
    @State private var cliStatusMessage: String?

    @State private var selectedClient: McpClientPreset = .claudeDesktop
    @State private var includeAllowUi = true
    @State private var includeAllowWrite = false
    @State private var includeAllowShape = false
    @State private var didCopyConfig = false
    @State private var didCopyCliPath = false

    @State private var islandRows: [IslandPermissionRow] = []
    @State private var auditLogs: [McpAuditLogRecord] = []
    @State private var selectedAuditIslandFilter: String = ""
    @State private var isLoading = false
    @State private var feedbackMessage: String?
    @State private var errorMessage: String?

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    private var isEnglish: Bool {
        appModel.appLanguage.isEnglish()
    }

    private var dbPath: String {
        (try? HolmAppModel.defaultDatabasePath()) ?? "~/Library/Application Support/Holm/holm.sqlite"
    }

    private var commandPath: String {
        cliPath ?? "/Applications/Holm.app/Contents/Helpers/holm"
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                headerSection
                shellPreferencesSection
                cliSection
                clientConfigSection
                permissionsSection
                auditSection
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .task {
            await refreshAll()
        }
    }

    // MARK: - Shell Focus Preferences

    private var shellPreferencesSection: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                Toggle(
                    isEnglish ? "Show Built-in AI Bar & Shape Tools" : "显示内置 AI 对话栏与塑岛工具",
                    isOn: $appModel.builtInAIFrontStageEnabled
                )
                .toggleStyle(.switch)

                Text(
                    isEnglish
                        ? "Keep this off for a calm, zero-key native shell focused on external agents. Configuring any model automatically reveals these controls."
                        : "关闭后默认保持清爽的纯本地 Agent 原生外壳；配置任意模型后也会自动显现。"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

                if appModel.mcpQuickstartDismissed {
                    Divider()
                    HStack {
                        Text(isEnglish ? "Quickstart card is hidden" : "入门欢迎卡片已收起")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Spacer()
                        Button(isEnglish ? "Reset Quickstart Card" : "重新显示入门卡片") {
                            appModel.mcpQuickstartDismissed = false
                            appModel.hasObservedExternalMcpRequest = false
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                }
            }
            .padding(6)
        } label: {
            Label(isEnglish ? "Shell Focus" : "界面聚焦", systemImage: "macwindow")
        }
    }

    // MARK: - Header

    private var headerSection: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(isEnglish ? "External Assistants" : "外部助手接入")
                .font(.title2.weight(.semibold))
            Text(
                isEnglish
                    ? "Connect local AI assistants via the local MCP protocol. Read-only by default with zero cloud uploads."
                    : "通过本地 MCP 协议接入外部 AI 助手，默认只读且所有数据仅留在本机。"
            )
            .font(.callout)
            .foregroundStyle(.secondary)
            if let feedbackMessage {
                Label(feedbackMessage, systemImage: "checkmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(.green)
                    .padding(.top, 2)
            }
            if let errorMessage {
                Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.red)
                    .padding(.top, 2)
            }
        }
    }

    // MARK: - CLI Detection & User-Space Install

    private var cliSection: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    Image(systemName: cliPath != nil ? "terminal.fill" : "terminal")
                        .foregroundStyle(cliPath != nil ? .green : .secondary)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(
                            cliPath != nil
                                ? (isEnglish ? "Local helper ready" : "本地连接工具已就绪")
                                : (isEnglish ? "Local helper not installed yet" : "尚未安装本地命令行工具，可一键安装到当前用户目录")
                        )
                        .font(.headline)
                        Text(cliPath ?? (isEnglish ? "Install holm to ~/.local/bin without admin privileges." : "可选择已构建的 holm 文件并安装到 ~/.local/bin（无需管理员权限）。"))
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                    Spacer()
                    if cliPath != nil {
                        Button(didCopyCliPath ? (isEnglish ? "Copied" : "已复制") : (isEnglish ? "Copy Path" : "复制路径")) {
                            copyToPasteboard(commandPath)
                            didCopyCliPath = true
                            resetAfterDelay { didCopyCliPath = false }
                        }
                        .buttonStyle(.bordered)
                    }
                    Button(isEnglish ? "Install to ~/.local/bin" : "安装到 ~/.local/bin") {
                        installCliFromPicker()
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    Button {
                        detectCliBinary()
                    } label: {
                        Image(systemName: "arrow.clockwise")
                    }
                    .buttonStyle(.borderless)
                    .disabled(isCheckingCli)
                    .help(isEnglish ? "Re-check PATH" : "重新检测")
                }

                if let cliStatusMessage {
                    Text(cliStatusMessage)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .padding(6)
        } label: {
            Label(isEnglish ? "Local Helper" : "连接工具状态", systemImage: "wrench.and.screwdriver")
        }
    }

    // MARK: - Client Config Presets

    private var clientConfigSection: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 12) {
                Picker(isEnglish ? "Client" : "助手客户端", selection: $selectedClient) {
                    ForEach(McpClientPreset.allCases) { preset in
                        Text(preset.title).tag(preset)
                    }
                }
                .pickerStyle(.segmented)

                HStack(spacing: 16) {
                    Toggle(isEnglish ? "Allow decision panels" : "允许交互决策弹窗", isOn: $includeAllowUi)
                        .toggleStyle(.checkbox)
                    Toggle(isEnglish ? "Allow record writes" : "允许读写记录", isOn: $includeAllowWrite)
                        .toggleStyle(.checkbox)
                    Toggle(isEnglish ? "Allow structure edits" : "允许调整结构", isOn: $includeAllowShape)
                        .toggleStyle(.checkbox)
                    Spacer()
                    Button {
                        copyToPasteboard(selectedClient.configSnippet(command: commandPath, dbPath: dbPath, allowUi: includeAllowUi, allowWrite: includeAllowWrite, allowShape: includeAllowShape))
                        didCopyConfig = true
                        resetAfterDelay { didCopyConfig = false }
                    } label: {
                        Label(
                            didCopyConfig ? (isEnglish ? "Copied" : "已复制配置") : (isEnglish ? "Copy Config" : "一键复制配置"),
                            systemImage: didCopyConfig ? "checkmark" : "doc.on.doc"
                        )
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                }

                Text(selectedClient.locationHint(isEnglish: isEnglish))
                    .font(.caption)
                    .foregroundStyle(.secondary)

                ScrollView(.horizontal, showsIndicators: true) {
                    Text(selectedClient.configSnippet(command: commandPath, dbPath: dbPath, allowUi: includeAllowUi, allowWrite: includeAllowWrite, allowShape: includeAllowShape))
                        .font(.system(size: 11.5, design: .monospaced))
                        .textSelection(.enabled)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .background(Color(nsColor: .textBackgroundColor))
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(
                    RoundedRectangle(cornerRadius: 8)
                        .strokeBorder(Color.secondary.opacity(0.2), lineWidth: 1)
                )

                Text(
                    isEnglish
                        ? "Even with write/edit flags enabled, each island must be individually granted permission below. New islands created by assistants always start read-only."
                        : "即使勾选上述开关，仍需在下方为每个小岛单独授权。外部助手新建的小岛始终锁定为仅可读，无法自行提权。"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }
            .padding(6)
        } label: {
            Label(isEnglish ? "External Assistant Setup" : "外部助手接入配置", systemImage: "curlybraces.square")
        }
    }

    // MARK: - Per-Island Permission Matrix

    private var permissionsSection: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 8) {
                if islandRows.isEmpty {
                    Text(isEnglish ? "No islands yet." : "暂无小岛。")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .padding(.vertical, 6)
                } else {
                    HStack {
                        Text(isEnglish ? "Island" : "小岛")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                        Spacer()
                        Group {
                            Text(isEnglish ? "Read" : "读取")
                            Text(isEnglish ? "Write" : "读写记录")
                            Text(isEnglish ? "Edit" : "修改结构")
                        }
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: 64, alignment: .center)
                    }
                    Divider()

                    ForEach(islandRows) { row in
                        HStack {
                            VStack(alignment: .leading, spacing: 1) {
                                Text(row.name)
                                    .font(.body)
                                Text(
                                    isEnglish
                                        ? "\(row.recordCount) records"
                                        : "\(row.recordCount) 条记录"
                                )
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                            }
                            Spacer()
                            Toggle("", isOn: bindingForPermission(row: row, key: .read))
                                .labelsHidden()
                                .toggleStyle(.switch)
                                .controlSize(.small)
                                .frame(width: 64, alignment: .center)
                            Toggle("", isOn: bindingForPermission(row: row, key: .write))
                                .labelsHidden()
                                .toggleStyle(.switch)
                                .controlSize(.small)
                                .frame(width: 64, alignment: .center)
                                .disabled(!row.canRead)
                            Toggle("", isOn: bindingForPermission(row: row, key: .shape))
                                .labelsHidden()
                                .toggleStyle(.switch)
                                .controlSize(.small)
                                .frame(width: 64, alignment: .center)
                                .disabled(!row.canRead)
                        }
                        .padding(.vertical, 2)
                    }
                }
            }
            .padding(6)
        } label: {
            HStack {
                Label(isEnglish ? "Island Permissions" : "单岛访问权限", systemImage: "lock.shield")
                Spacer()
                Text(isEnglish ? "Local only" : "仅本机生效")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
        }
    }

    // MARK: - Local Audit Log & One-Click Rollback / Restore

    private var auditSection: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Picker(isEnglish ? "Filter" : "筛选小岛", selection: $selectedAuditIslandFilter) {
                        Text(isEnglish ? "All Islands" : "全部小岛").tag("")
                        ForEach(islandRows) { row in
                            Text(row.name).tag(row.id)
                        }
                    }
                    .frame(maxWidth: 220)
                    .onChange(of: selectedAuditIslandFilter) { _, _ in
                        Task { await loadAuditLogs() }
                    }
                    Spacer()
                    Button {
                        Task { await refreshAll() }
                    } label: {
                        Label(isEnglish ? "Refresh" : "刷新", systemImage: "arrow.clockwise")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(isLoading)
                }

                if auditLogs.isEmpty {
                    Text(
                        isEnglish
                            ? "No recorded external assistant writes yet. Read-only mode prints logs to stderr without touching your database."
                            : "暂无写入记录。默认只读模式不会改动数据库，仅在授权写入或调整结构时记录操作历史。"
                    )
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .padding(.vertical, 8)
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(auditLogs) { entry in
                            auditRowView(entry)
                            Divider()
                        }
                    }
                }
            }
            .padding(6)
        } label: {
            Label(isEnglish ? "Recent Activity" : "操作记录", systemImage: "clock.arrow.circlepath")
        }
    }

    private func auditRowView(_ entry: McpAuditLogRecord) -> some View {
        HStack(alignment: .top, spacing: 10) {
            statusBadge(for: entry.status)
                .padding(.top, 2)

            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(friendlyToolTitle(entry.toolName))
                        .font(.callout.weight(.medium))
                    Text(entry.clientName)
                        .font(.caption2)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1)
                        .background(Color.secondary.opacity(0.14))
                        .clipShape(Capsule())
                    Spacer()
                    Text(formatTimestamp(entry.tsMs))
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                Text(friendlySummary(entry))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }

            if canRollback(entry) {
                Button(isEnglish ? "Revert" : "一键回滚") {
                    Task { await rollbackAuditEntry(entry) }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            } else if canRestore(entry) {
                Button(isEnglish ? "Restore" : "一键恢复") {
                    Task { await restoreAuditEntry(entry) }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
        }
    }

    private func statusBadge(for status: String) -> some View {
        let color: Color = switch status {
        case "ok": .green
        case "denied": .orange
        case "rolled_back", "restored": .blue
        default: .red
        }
        return Circle()
            .fill(color)
            .frame(width: 8, height: 8)
    }

    // MARK: - Actions & Helpers

    private func refreshAll() async {
        isLoading = true
        defer { isLoading = false }
        detectCliBinary()
        await loadIslandPermissions()
        await loadAuditLogs()
    }

    private func detectCliBinary() {
        isCheckingCli = true
        defer { isCheckingCli = false }
        let fm = FileManager.default
        var candidates: [String] = [
            Bundle.main.bundleURL
                .appendingPathComponent("Contents/Helpers/holm").path,
            "/Applications/Holm.app/Contents/Helpers/holm",
            "/opt/homebrew/bin/holm",
            "/usr/local/bin/holm",
            "\(NSHomeDirectory())/.local/bin/holm",
        ]
        if let pathEnv = ProcessInfo.processInfo.environment["PATH"] {
            for dir in pathEnv.split(separator: ":") {
                candidates.append("\(dir)/holm")
            }
        }
        cliPath = candidates.first(where: { fm.isExecutableFile(atPath: $0) })
    }

    private func installCliFromPicker() {
        let panel = NSOpenPanel()
        panel.title = isEnglish ? "Select holm binary to install" : "选择要安装的 holm 可执行文件"
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let sourceURL = panel.url else { return }

        let fm = FileManager.default
        let targetDir = URL(fileURLWithPath: NSHomeDirectory(), isDirectory: true)
            .appendingPathComponent(".local/bin", isDirectory: true)
        let targetURL = targetDir.appendingPathComponent("holm")

        do {
            try fm.createDirectory(at: targetDir, withIntermediateDirectories: true)
            if fm.fileExists(atPath: targetURL.path) {
                try fm.removeItem(at: targetURL)
            }
            try fm.copyItem(at: sourceURL, to: targetURL)
            try fm.setAttributes([.posixPermissions: NSNumber(value: 0o755)], ofItemAtPath: targetURL.path)
            cliPath = targetURL.path
            cliStatusMessage = isEnglish
                ? "Installed to ~/.local/bin/holm. Make sure ~/.local/bin is in your PATH."
                : "已安装到 ~/.local/bin/holm（无需管理员权限）。"
            errorMessage = nil
        } catch {
            errorMessage = isEnglish
                ? "Installation failed: \(error.localizedDescription)"
                : "安装失败：\(error.localizedDescription)"
        }
    }

    private func loadIslandPermissions() async {
        do {
            let summaries = try await appModel.engineService.listIslands()
            var rows: [IslandPermissionRow] = []
            rows.reserveCapacity(summaries.count)
            for summary in summaries {
                let perm = try await appModel.engineService.getMcpIslandPermission(islandId: summary.islandId)
                rows.append(
                    IslandPermissionRow(
                        id: summary.islandId,
                        name: summary.name,
                        recordCount: summary.recordCount,
                        canRead: perm.canRead,
                        canWriteData: perm.canWriteData,
                        canShapeIsland: perm.canShapeIsland
                    )
                )
            }
            islandRows = rows
            errorMessage = nil
        } catch {
            errorMessage = isEnglish
                ? "Failed to load island permissions."
                : "读取小岛权限失败。"
        }
    }

    private func loadAuditLogs() async {
        do {
            let filterId = selectedAuditIslandFilter.isEmpty ? nil : selectedAuditIslandFilter
            auditLogs = try await appModel.engineService.listMcpAuditLogs(islandId: filterId, limit: 200)
        } catch {
            errorMessage = isEnglish
                ? "Failed to load activity logs."
                : "读取操作记录失败。"
        }
    }

    private enum PermissionKey {
        case read, write, shape
    }

    private func bindingForPermission(row: IslandPermissionRow, key: PermissionKey) -> Binding<Bool> {
        Binding(
            get: {
                guard let current = islandRows.first(where: { $0.id == row.id }) else { return false }
                return switch key {
                case .read: current.canRead
                case .write: current.canWriteData
                case .shape: current.canShapeIsland
                }
            },
            set: { newValue in
                guard let idx = islandRows.firstIndex(where: { $0.id == row.id }) else { return }
                var next = islandRows[idx]
                switch key {
                case .read:
                    next.canRead = newValue
                    if !newValue {
                        next.canWriteData = false
                        next.canShapeIsland = false
                    }
                case .write:
                    next.canWriteData = newValue
                case .shape:
                    next.canShapeIsland = newValue
                }
                islandRows[idx] = next
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                Task {
                    do {
                        _ = try await appModel.engineService.setMcpIslandPermission(
                            islandId: next.id,
                            canRead: next.canRead,
                            canWriteData: next.canWriteData,
                            canShapeIsland: next.canShapeIsland,
                            updatedAt: nowMs,
                            note: nil
                        )
                        feedbackMessage = isEnglish ? "Permission updated." : "权限已更新。"
                        errorMessage = nil
                    } catch {
                        errorMessage = isEnglish ? "Failed to save permission." : "保存权限失败。"
                        await loadIslandPermissions()
                    }
                }
            }
        )
    }

    private func canRollback(_ entry: McpAuditLogRecord) -> Bool {
        entry.actionKind == "shape_island"
            && entry.status == "ok"
            && entry.islandId != nil
            && entry.beforeRevId != nil
    }

    private func canRestore(_ entry: McpAuditLogRecord) -> Bool {
        entry.toolName == "delete_record"
            && entry.status == "ok"
            && entry.islandId != nil
            && entry.targetId != nil
            && parseEntity(from: entry.summary) != nil
    }

    private func rollbackAuditEntry(_ entry: McpAuditLogRecord) async {
        guard let islandId = entry.islandId, let beforeRevId = entry.beforeRevId else { return }
        do {
            _ = try await appModel.engineService.rollbackToRevision(islandId: islandId, revId: beforeRevId)
            feedbackMessage = isEnglish ? "Reverted island structure." : "已回滚小岛结构。"
            errorMessage = nil
            await loadAuditLogs()
        } catch {
            errorMessage = isEnglish ? "Rollback failed." : "回滚失败，请稍后重试。"
        }
    }

    private func restoreAuditEntry(_ entry: McpAuditLogRecord) async {
        guard let islandId = entry.islandId,
              let recordId = entry.targetId,
              let entityId = parseEntity(from: entry.summary) else { return }
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        do {
            try await appModel.engineService.restoreDeletedRecord(
                islandId: islandId,
                entityId: entityId,
                recordId: recordId,
                nowMs: nowMs
            )
            feedbackMessage = isEnglish ? "Record restored." : "已恢复该条记录。"
            errorMessage = nil
            await loadAuditLogs()
        } catch {
            errorMessage = isEnglish ? "Restore failed." : "恢复失败，记录可能已恢复或不存在。"
        }
    }

    private func parseEntity(from summary: String) -> String? {
        let marker = "entity="
        guard let range = summary.range(of: marker) else { return nil }
        let suffix = summary[range.upperBound...]
        let token = suffix.prefix { $0.isLetter || $0.isNumber || $0 == "_" || $0 == "-" }
        return token.isEmpty ? nil : String(token)
    }

    private func friendlyToolTitle(_ toolName: String) -> String {
        if isEnglish {
            return switch toolName {
            case "add_record": "Add record"
            case "batch_add_records": "Batch add records"
            case "update_record": "Update record"
            case "delete_record": "Delete record"
            case "quick_capture": "Quick capture"
            case "create_island": "Create island"
            case "patch_island": "Edit structure"
            case "list_islands": "List islands"
            case "query_records": "Query records"
            case "export_html": "Export page"
            case "get_island_spec": "Read structure"
            case "validate_island": "Preview check"
            case "request_human_decision": "Request decision"
            case "render_a2ui_island": "Create visual island"
            default: "Assistant action"
            }
        }
        return switch toolName {
        case "add_record": "新增记录"
        case "batch_add_records": "批量新增记录"
        case "update_record": "更新记录"
        case "delete_record": "删除记录"
        case "quick_capture": "智能快记"
        case "create_island": "新建小岛"
        case "patch_island": "调整结构"
        case "list_islands": "查看小岛列表"
        case "query_records": "查询记录"
        case "export_html": "导出页面"
        case "get_island_spec": "读取结构"
        case "validate_island": "预览校验"
        case "request_human_decision": "请求人工决策"
        case "render_a2ui_island": "渲染可视化小岛"
        default: "助手操作"
        }
    }

    private func friendlySummary(_ entry: McpAuditLogRecord) -> String {
        let statusText: String = switch entry.status {
        case "ok": isEnglish ? "Succeeded" : "已完成"
        case "denied": isEnglish ? "Blocked (permission required)" : "已拦截（未授权）"
        case "rolled_back": isEnglish ? "Reverted" : "已回滚"
        case "restored": isEnglish ? "Restored" : "已恢复"
        default: isEnglish ? "Failed" : "未完成"
        }
        if let islandId = entry.islandId,
           let row = islandRows.first(where: { $0.id == islandId }) {
            return "\(row.name) · \(statusText)"
        }
        return statusText
    }

    private func formatTimestamp(_ tsMs: Int64) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(tsMs) / 1000.0)
        return Self.timeFormatter.string(from: date)
    }

    private static let timeFormatter: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "MM-dd HH:mm:ss"
        return f
    }()

    private func copyToPasteboard(_ text: String) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
    }

    private func resetAfterDelay(_ action: @escaping @MainActor () -> Void) {
        Task {
            try? await Task.sleep(for: .seconds(1.8))
            action()
        }
    }
}

private struct IslandPermissionRow: Identifiable, Sendable {
    let id: String
    let name: String
    let recordCount: Int
    var canRead: Bool
    var canWriteData: Bool
    var canShapeIsland: Bool
}

private enum McpClientPreset: String, CaseIterable, Identifiable {
    case claudeDesktop
    case claudeCode
    case cursor
    case codex

    var id: String { rawValue }

    var title: String {
        switch self {
        case .claudeDesktop: "Claude Desktop"
        case .claudeCode: "Claude Code"
        case .cursor: "Cursor"
        case .codex: "Codex"
        }
    }

    func locationHint(isEnglish: Bool) -> String {
        if isEnglish {
            return switch self {
            case .claudeDesktop: "Paste into ~/Library/Application Support/Claude/claude_desktop_config.json"
            case .claudeCode: "Paste into ~/.claude.json or project .mcp.json"
            case .cursor: "Paste into ~/.cursor/mcp.json"
            case .codex: "Paste into ~/.codex/config.toml (JSON equivalent shown below)"
            }
        }
        return switch self {
        case .claudeDesktop: "粘贴至 ~/Library/Application Support/Claude/claude_desktop_config.json"
        case .claudeCode: "粘贴至 ~/.claude.json 或项目根目录 .mcp.json"
        case .cursor: "粘贴至 ~/.cursor/mcp.json"
        case .codex: "粘贴至 ~/.codex/mcp.json 或对应 MCP 配置项"
        }
    }

    func configSnippet(command: String, dbPath: String, allowUi: Bool, allowWrite: Bool, allowShape: Bool) -> String {
        var args = ["\"mcp\"", "\"--db\"", jsonStringLiteral(dbPath)]
        if allowUi {
            args.append("\"--allow-ui\"")
        }
        if allowWrite {
            args.append("\"--allow-write\"")
        }
        if allowShape {
            args.append("\"--allow-shape\"")
        }
        let argsBlock = args.joined(separator: ", ")
        let escapedCmd = jsonStringLiteral(command)
        return """
        {
          "mcpServers": {
            "holm": {
              "command": \(escapedCmd),
              "args": [\(argsBlock)]
            }
          }
        }
        """
    }

    private func jsonStringLiteral(_ value: String) -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        guard let data = try? encoder.encode(value),
              let encoded = String(data: data, encoding: .utf8) else {
            return "\"\(value)\""
        }
        return encoded
    }
}
#endif
