import SwiftUI
import UniformTypeIdentifiers

#if os(macOS)
import AppKit
#elseif os(iOS)
import UIKit
#endif

/// Cross-platform E2EE sync configuration and device pairing view:
/// - BIP39 12-word / Base32 `HLMK1-...` / `holm://pair/v1` QR pairing & import
/// - `#if os(iOS)` VisionKit live QR scanner + cross-platform QR image import
/// - Folder / iCloud Drive (security-scoped bookmarks), WebDAV, and S3 / Cloudflare R2 configuration
/// - Connection test, manual sync, rescan, and branch/conflict diagnostics
public struct SyncSettingsView: View {
    @Bindable public var coordinator: SyncCoordinator
    public let onDismiss: (() -> Void)?

    // Identity & pairing state
    @State private var activeKeyBundle: SyncKeyBundle?
    @State private var isSecretRevealed: Bool = false
    @State private var isPairingQrSheetPresented: Bool = false
    @State private var importInput: String = ""
    @State private var isQrScannerPresented: Bool = false
    @State private var fileImport = SyncFileImportState()
    @State private var pendingReplaceAction: PendingIdentityAction?

    // Backend configuration state
    @State private var selectedKind: SyncBackendKind = .folder

    @State private var webDAVBaseURL: String = ""
    @State private var webDAVRemotePath: String = "holm/sync"
    @State private var webDAVUsername: String = ""
    @State private var webDAVPassword: String = ""
    @State private var webDAVAllowLANPlaintext: Bool = false

    @State private var s3Endpoint: String = ""
    @State private var s3Region: String = "auto"
    @State private var s3Bucket: String = ""
    @State private var s3Prefix: String = "holm"
    @State private var s3UsesPathStyle: Bool = true
    @State private var s3AllowLANPlaintext: Bool = false
    @State private var s3AccessKeyId: String = ""
    @State private var s3SecretAccessKey: String = ""
    @State private var s3SessionToken: String = ""

    // Feedback & async operation state
    @State private var isTestingConnection: Bool = false
    @State private var feedbackMessage: String?
    @State private var feedbackIsError: Bool = false
    @State private var isResetConfirmationPresented: Bool = false
    @State private var isGlobalPrefsConfirmPresented: Bool = false
    @State private var settingsSurfaceToken = UUID()
    @State private var filePanelToken = UUID()

    private var isConfigBusy: Bool {
        coordinator.isConfiguringBackend || isTestingConnection
    }

    private enum PendingIdentityAction: Identifiable {
        case generateNew
        case importMaterial(String)

        var id: String {
            switch self {
            case .generateNew: "generate"
            case .importMaterial: "import"
            }
        }
    }

    public init(coordinator: SyncCoordinator, onDismiss: (() -> Void)? = nil) {
        self.coordinator = coordinator
        self.onDismiss = onDismiss
    }

    public var body: some View {
        NavigationStack {
            Form {
                statusSection
                identitySection
                preferencesSyncSection
                backendSection
                if coordinator.hasAlerts || !coordinator.warnings.isEmpty {
                    diagnosticsSection
                }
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
            .navigationTitle("跨端 E2EE 同步")
            .toolbar {
                if let onDismiss {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("完成") { onDismiss() }
                    }
                }
            }
            .task {
                loadInitialState()
            }
            .onAppear {
                coordinator.setSettingsSurfaceVisible(true, token: settingsSurfaceToken)
            }
            .onDisappear {
                coordinator.setFilePanelVisible(false, token: filePanelToken)
                coordinator.setSettingsSurfaceVisible(false, token: settingsSurfaceToken)
            }
            .onChange(of: fileImport.isPresented) { _, isPresented in
                coordinator.setFilePanelVisible(isPresented, token: filePanelToken)
            }
            // A second fileImporter on this Form replaces the first presenter on macOS.
            // Use one host for both actions, including when settings is itself a sheet.
            .fileImporter(
                isPresented: $fileImport.isPresented,
                allowedContentTypes: fileImport.kind.contentTypes
            ) { result in
                coordinator.setFilePanelVisible(false, token: filePanelToken)
                if case let .failure(error) = result,
                   (error as? CocoaError)?.code == .userCancelled { return }
                switch fileImport.kind {
                case .folder: handlePickedFolder(result)
                case .qrImage: handlePickedQrImage(result)
                }
            }
            .sheet(isPresented: $isPairingQrSheetPresented) {
                pairingQrSheet
            }
            #if os(iOS)
            .sheet(isPresented: $isQrScannerPresented) {
                SyncQrScannerView(
                    onScanned: { payload in
                        isQrScannerPresented = false
                        importInput = payload
                        triggerImport(payload)
                    },
                    onCancel: {
                        isQrScannerPresented = false
                    }
                )
            }
            #endif
            .confirmationDialog(
                "替换现有同步密钥？",
                isPresented: Binding(
                    get: { pendingReplaceAction != nil },
                    set: { if !$0 { pendingReplaceAction = nil } }
                ),
                titleVisibility: .visible,
                presenting: pendingReplaceAction
            ) { action in
                Button("确认替换密钥", role: .destructive) {
                    executeIdentityAction(action, allowReplace: true)
                    pendingReplaceAction = nil
                }
                Button("取消", role: .cancel) {
                    pendingReplaceAction = nil
                }
            } message: { _ in
                Text("替换后，使用旧密钥加密的云端数据将无法再被本设备解密，建议先备份当前助记词或恢复码。")
            }
            .confirmationDialog(
                "确定清除同步密钥与配置？",
                isPresented: $isResetConfirmationPresented,
                titleVisibility: .visible
            ) {
                Button("清除本机同步密钥", role: .destructive) {
                    Task {
                        await coordinator.resetIdentity()
                        activeKeyBundle = nil
                        isSecretRevealed = false
                        showFeedback("已清除本机同步密钥与后端连接，云端密文保持不变。", isError: false)
                    }
                }
                Button("取消", role: .cancel) {}
            } message: {
                Text("不会删除本地小岛数据，但未备份恢复码将无法再解密已同步的云端密文。")
            }
            .confirmationDialog(
                HolmKitL10n.isEnglish() ? "Enable Shaper Memory Sync?" : "开启偏好记忆跨端同步？",
                isPresented: $isGlobalPrefsConfirmPresented,
                titleVisibility: .visible
            ) {
                Button(HolmKitL10n.isEnglish() ? "Confirm & Enable" : "确认双端已升至 v0.2.0 并开启") {
                    coordinator.isGlobalPrefsSyncEnabled = true
                }
                Button(HolmKitL10n.isEnglish() ? "Cancel" : "取消", role: .cancel) {}
            } message: {
                Text(
                    HolmKitL10n.isEnglish()
                        ? "Global Shaper Memory uses envelope v2. Enable only after both Mac and iPhone are updated to v0.2.0."
                        : "偏好记忆使用 v2 加密信封。请确保你的 Mac 与 iPhone 均已升级至 v0.2.0 后再开启，避免旧版设备误报损坏密文告警。"
                )
            }
        }
    }

    // MARK: - Sections

    private var preferencesSyncSection: some View {
        Section(HolmKitL10n.isEnglish() ? "Shaper Memory Sync (v0.2.0)" : "偏好记忆同步（默认关闭）") {
            Toggle(
                HolmKitL10n.isEnglish() ? "Sync Shaper Memories across devices" : "跨端同步 Shaper 偏好记忆",
                isOn: Binding(
                    get: { coordinator.isGlobalPrefsSyncEnabled },
                    set: { newValue in
                        if newValue {
                            isGlobalPrefsConfirmPresented = true
                        } else {
                            coordinator.isGlobalPrefsSyncEnabled = false
                        }
                    }
                )
            )
            Text(
                HolmKitL10n.isEnglish()
                    ? "Off by default for v0.1.0 compatibility. Never syncs real records; only redacted style/unit preferences."
                    : "为兼容 v0.1.0 客户端默认关闭。仅同步脱敏后的风格与单位偏好，永不同步真实记录。"
            )
            .font(.caption)
            .foregroundStyle(.secondary)
        }
    }

    private var statusSection: some View {
        Section("同步状态") {
            HStack {
                Text("当前状态")
                Spacer()
                SyncStatusPillView(coordinator: coordinator) {
                    Task { await coordinator.syncNow() }
                }
            }

            LabeledContent("本机设备 ID") {
                Text(coordinator.deviceId)
                    .font(.caption.monospaced())
                    .textSelection(.enabled)
            }

            if let config = coordinator.backendConfig {
                LabeledContent("当前后端") {
                    Text("\(config.kind.title) · \(config.summary)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }

            if let lastSyncedAt = coordinator.lastSyncedAt {
                LabeledContent("上次成功同步") {
                    Text(lastSyncedAt.formatted(date: .abbreviated, time: .standard))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            LabeledContent("待推送变更") {
                Text("\(coordinator.pendingPushCount) 条")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(coordinator.pendingPushCount > 0 ? .primary : .secondary)
            }

            if case let .failed(failure) = coordinator.phase {
                Text(failure.message)
                    .font(.caption)
                    .foregroundStyle(.red)
            } else if case let .retrying(attempt, failure) = coordinator.phase {
                Text("第 \(attempt) 次重试等待中：\(failure.message)")
                    .font(.caption)
                    .foregroundStyle(.orange)
            }

            if coordinator.isConfiguringBackend {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    ProgressView()
                        .controlSize(.small)
                    Text(coordinator.pendingConfigActionDescription ?? "正在更新同步配置…")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            HStack {
                Button("立即同步") {
                    Task { await coordinator.syncNow() }
                }
                .disabled(!coordinator.isConfigured || isConfigBusy)

                if coordinator.corruptBlobCount > 0
                    || coordinator.keyMismatchBlobCount > 0
                    || coordinator.unreadableBlobCount > 0 {
                    Spacer()
                    Button("清空下载缓存并重试") {
                        Task { await coordinator.rescanAllRemoteBlobs() }
                    }
                    .disabled(isConfigBusy)
                }
            }
        }
    }

    private var identitySection: some View {
        Section {
            if coordinator.hasKey {
                HStack {
                    Label("端到端主密钥已就绪", systemImage: "lock.shield.fill")
                        .foregroundStyle(.green)
                    Spacer()
                    if let fp = coordinator.keyFingerprintHex {
                        Text("指纹 \(fp)")
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                    }
                }

                if let bundle = activeKeyBundle {
                    DisclosureGroup(isExpanded: $isSecretRevealed) {
                        if let mnemonic = bundle.mnemonic {
                            VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                                Text("12 词 BIP39 助记词")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(.secondary)
                                Text(mnemonic)
                                    .font(.system(.callout, design: .monospaced))
                                    .textSelection(.enabled)
                                Button("复制助记词") {
                                    copyToPasteboard(mnemonic)
                                    showFeedback("已复制 12 词助记词", isError: false)
                                }
                                .font(.caption)
                            }
                            .padding(.vertical, 4)
                        }

                        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                            Text("Base32 恢复码（71 字符）")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.secondary)
                            Text(bundle.recoveryCode)
                                .font(.system(.caption, design: .monospaced))
                                .textSelection(.enabled)
                            Button("复制恢复码") {
                                copyToPasteboard(bundle.recoveryCode)
                                showFeedback("已复制 Base32 恢复码", isError: false)
                            }
                            .font(.caption)
                        }
                        .padding(.vertical, 4)
                    } label: {
                        Text("查看助记词与恢复码")
                    }

                    Button {
                        isPairingQrSheetPresented = true
                    } label: {
                        Label("显示配对二维码（供新设备扫码）", systemImage: "qrcode")
                    }
                }

                Button("退出同步并清除本机密钥", role: .destructive) {
                    isResetConfirmationPresented = true
                }
                .disabled(isConfigBusy)
            } else {
                Button {
                    triggerGenerateIdentity()
                } label: {
                    Label("生成新的端到端同步密钥", systemImage: "key.fill")
                }
            }

            Divider()

            VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                Text("从其他设备导入配对")
                    .font(.subheadline.weight(.medium))

                TextField(
                    "粘贴 12 词助记词、HLMK1-... 恢复码或 holm://pair/v1?k=...",
                    text: $importInput,
                    axis: .vertical
                )
                .lineLimit(2...4)
                .font(.system(.caption, design: .monospaced))
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
                .autocorrectionDisabled()

                if let hint = Self.previewImportStatus(importInput) {
                    Text(hint.message)
                        .font(.caption2)
                        .foregroundStyle(hint.isValid ? .green : .orange)
                }

                HStack(spacing: DesignTokens.Spacing.sm) {
                    Button("导入配对") {
                        triggerImport(importInput)
                    }
                    .disabled(importInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

                    #if os(iOS)
                    if SyncQrScannerView.isScannerAvailable {
                        Button {
                            isQrScannerPresented = true
                        } label: {
                            Label("扫码", systemImage: "qrcode.viewfinder")
                        }
                    }
                    #endif

                    Button {
                        fileImport.present(.qrImage)
                    } label: {
                        Label("二维码图片", systemImage: "photo")
                    }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
            .padding(.vertical, 4)
        } header: {
            Text("Zero-Knowledge 加密密钥与配对")
        } footer: {
            Text("主密钥仅保存在本机安全存储中，不会随文件夹或 WebDAV/S3 凭证离开设备。")
        }
    }

    private var backendSection: some View {
        Section("同步后端") {
            Picker("传输协议", selection: $selectedKind) {
                ForEach(SyncBackendKind.allCases) { kind in
                    Text(kind.title).tag(kind)
                }
            }
            .pickerStyle(.segmented)
            .disabled(isConfigBusy)

            switch selectedKind {
            case .folder:
                folderBackendFields
            case .webDAV:
                webDAVBackendFields
            case .s3:
                s3BackendFields
            }

            if coordinator.backendConfig != nil || (coordinator.isConfiguringBackend && !coordinator.isDisconnecting) {
                Button(coordinator.isDisconnecting ? "正在断开…" : "断开当前同步后端", role: .destructive) {
                    Task {
                        await coordinator.disconnect(clearCredentials: true)
                        showFeedback("已断开同步后端（本地数据保留）。", isError: false)
                    }
                }
                .disabled(coordinator.isDisconnecting)
            }
        }
    }

    @ViewBuilder
    private var folderBackendFields: some View {
        if coordinator.needsFolderReauthorization {
            Label("目录访问授权已过期，请重新选择同一同步目录。", systemImage: "exclamationmark.triangle.fill")
                .font(.caption)
                .foregroundStyle(.red)
        }

        if case let .folder(folder)? = coordinator.backendConfig {
            LabeledContent("当前共享目录") {
                Text(folder.displayName)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }

        Button {
            fileImport.present(.folder)
        } label: {
            Label(
                coordinator.needsFolderReauthorization ? "重新授权同步文件夹" : "选择共享文件夹 (iCloud Drive / 本地)",
                systemImage: "folder.badge.plus"
            )
        }
        .disabled(isConfigBusy)

        Text("推荐在 iCloud Drive 根目录创建 HolmSync 文件夹并在 Mac 与 iPhone 各自选取，无需付费开发者账号。")
            .font(.caption)
            .foregroundStyle(.secondary)
    }

    @ViewBuilder
    private var webDAVBackendFields: some View {
        TextField("服务器地址 (https://...)", text: $webDAVBaseURL)
            #if os(iOS)
            .keyboardType(.URL)
            .textInputAutocapitalization(.never)
            #endif
            .autocorrectionDisabled()

        lanPlaintextOption(urlString: webDAVBaseURL, isOn: $webDAVAllowLANPlaintext)

        TextField("远端目录 (默认 holm/sync)", text: $webDAVRemotePath)
            #if os(iOS)
            .textInputAutocapitalization(.never)
            #endif
            .autocorrectionDisabled()

        TextField("用户名 (Bearer Token 模式可留空)", text: $webDAVUsername)
            #if os(iOS)
            .textInputAutocapitalization(.never)
            #endif
            .autocorrectionDisabled()

        SecureField("密码或应用专用 Token", text: $webDAVPassword)

        backendActionButtons(
            buildConfig: {
                .webDAV(WebDAVSyncConfig(baseURL: webDAVBaseURL.trimmingCharacters(in: .whitespacesAndNewlines),
                                         remotePath: webDAVRemotePath.trimmingCharacters(in: .whitespacesAndNewlines),
                                         allowLANPlaintextHTTP: webDAVAllowLANPlaintext))
            },
            buildCredentials: {
                .webDAV(
                    username: webDAVUsername.trimmingCharacters(in: .whitespacesAndNewlines),
                    password: webDAVPassword
                )
            }
        )
    }

    @ViewBuilder
    private var s3BackendFields: some View {
        TextField("Endpoint (https://<account>.r2.cloudflarestorage.com)", text: $s3Endpoint)
            #if os(iOS)
            .keyboardType(.URL)
            .textInputAutocapitalization(.never)
            #endif
            .autocorrectionDisabled()

        lanPlaintextOption(urlString: s3Endpoint, isOn: $s3AllowLANPlaintext)

        TextField("Region (R2 填 auto)", text: $s3Region)
            #if os(iOS)
            .textInputAutocapitalization(.never)
            #endif
            .autocorrectionDisabled()

        TextField("Bucket 名称", text: $s3Bucket)
            #if os(iOS)
            .textInputAutocapitalization(.never)
            #endif
            .autocorrectionDisabled()

        TextField("对象前缀 (默认 holm)", text: $s3Prefix)
            #if os(iOS)
            .textInputAutocapitalization(.never)
            #endif
            .autocorrectionDisabled()

        Toggle("Path-Style 路径寻址 (R2 / MinIO 推荐)", isOn: $s3UsesPathStyle)

        TextField("Access Key ID", text: $s3AccessKeyId)
            #if os(iOS)
            .textInputAutocapitalization(.never)
            #endif
            .autocorrectionDisabled()

        SecureField("Secret Access Key", text: $s3SecretAccessKey)
        SecureField("Session Token (可选)", text: $s3SessionToken)

        backendActionButtons(
            buildConfig: {
                .s3(
                    S3SyncConfig(
                        endpoint: s3Endpoint.trimmingCharacters(in: .whitespacesAndNewlines),
                        region: s3Region.trimmingCharacters(in: .whitespacesAndNewlines),
                        bucket: s3Bucket.trimmingCharacters(in: .whitespacesAndNewlines),
                        prefix: s3Prefix.trimmingCharacters(in: .whitespacesAndNewlines),
                        usesPathStyle: s3UsesPathStyle,
                        allowLANPlaintextHTTP: s3AllowLANPlaintext
                    )
                )
            },
            buildCredentials: {
                .s3(
                    accessKeyId: s3AccessKeyId.trimmingCharacters(in: .whitespacesAndNewlines),
                    secretAccessKey: s3SecretAccessKey,
                    sessionToken: s3SessionToken.isEmpty ? nil : s3SessionToken
                )
            }
        )
    }

    /// Explicit, visible opt-in for cleartext LAN HTTP. Defaults off; the underlying policy still
    /// range-checks the host, and every redirect is re-validated.
    @ViewBuilder
    private func lanPlaintextOption(urlString: String, isOn: Binding<Bool>) -> some View {
        Toggle("允许局域网明文 HTTP（仅限 NAS / 本机网络）", isOn: isOn)
            .font(.caption)
        let trimmed = urlString.trimmingCharacters(in: .whitespacesAndNewlines)
        let isHTTP = URL(string: trimmed)?.scheme?.lowercased() == "http"
        let host = URL(string: trimmed)?.host() ?? ""
        let isLAN = SyncNetworkPolicy.isLANHost(host)
        if isHTTP && !isOn.wrappedValue {
            Label("当前为 http:// 且未开启明文许可：连接测试与保存都会被拒绝。凭据型同步默认要求 HTTPS。",
                  systemImage: "lock.slash")
                .font(.caption2)
                .foregroundStyle(.orange)
        } else if isHTTP && isOn.wrappedValue && !isLAN {
            Label("已开启明文，但该地址不在本机 / 私有局域网范围内，仍会被拒绝。",
                  systemImage: "exclamationmark.triangle.fill")
                .font(.caption2)
                .foregroundStyle(.red)
        } else if isHTTP && isOn.wrappedValue {
            Label("已限制为局域网明文：账号密码仅在该网络内传输，请勿在不可信网络或公网使用。",
                  systemImage: "network")
                .font(.caption2)
                .foregroundStyle(.orange)
        } else {
            Text("默认仅允许 HTTPS。仅当 NAS / 自建服务不支持 TLS 且位于本机或局域网时，才显式开启；开启后仍校验 LAN 范围，重定向不能降级协议或外泄凭据。")
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
    }

    private func backendActionButtons(
        buildConfig: @escaping () -> SyncBackendConfig,
        buildCredentials: @escaping () -> SyncBackendCredentials
    ) -> some View {
        HStack {
            Button {
                let config = buildConfig()
                let creds = buildCredentials()
                Task {
                    isTestingConnection = true
                    defer { isTestingConnection = false }
                    switch await coordinator.testConnection(config, credentials: creds) {
                    case .success:
                        showFeedback("连接测试成功！", isError: false)
                    case let .failure(failure):
                        showFeedback("连接失败：\(failure.message)", isError: true)
                    }
                }
            } label: {
                if isTestingConnection {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Text("测试连接")
                }
            }
            .disabled(isConfigBusy)

            Spacer()

            Button("保存并启用") {
                let config = buildConfig()
                let creds = buildCredentials()
                Task {
                    do {
                        try await coordinator.configureBackend(config, credentials: creds)
                        showFeedback("同步后端已保存并开始同步。", isError: false)
                    } catch is CancellationError {
                        return
                    } catch {
                        showFeedback("保存失败：\(error.localizedDescription)", isError: true)
                    }
                }
            }
            .buttonStyle(.borderedProminent)
            .disabled(isConfigBusy)
        }
    }

    private var diagnosticsSection: some View {
        Section("同步诊断与告警") {
            if !coordinator.forkBranches.isEmpty {
                Label("并发版本分叉：\(coordinator.forkBranches.count) 个（可在对应小岛 Time Machine 查看）", systemImage: "arrow.triangle.branch")
                    .foregroundStyle(.orange)
            }
            if !coordinator.quarantinedBranches.isEmpty {
                Label("Gate 2/3 隔离版本：\(coordinator.quarantinedBranches.count) 个", systemImage: "shield.lefthalf.filled")
                    .foregroundStyle(.red)
            }
            if !coordinator.schemaConflicts.isEmpty {
                Label("Schema 兼容告警：\(coordinator.schemaConflicts.count) 条", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
            }
            if coordinator.keyMismatchBlobCount > 0 {
                Label("密钥不匹配密文：\(coordinator.keyMismatchBlobCount) 个", systemImage: "key.slash")
                    .foregroundStyle(.orange)
            }
            if coordinator.corruptBlobCount > 0 {
                Label("损坏已隔离密文：\(coordinator.corruptBlobCount) 个", systemImage: "doc.badge.exclamationmark")
                    .foregroundStyle(.red)
            }
            ForEach(Array(coordinator.warnings.enumerated()), id: \.offset) { _, warning in
                Text(warning)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private var pairingQrSheet: some View {
        NavigationStack {
            VStack(spacing: DesignTokens.Spacing.lg) {
                if let bundle = activeKeyBundle {
                    SyncPairingQrImageView(payload: bundle.pairingURI, size: 220)
                    Text("另一台设备在「跨端 E2EE 同步 → 扫码」中扫描此二维码即可配对。")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                    Text("仅包含 32 字节加密主密钥，不含网盘密码或业务数据。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Button("复制配对链接") {
                        copyToPasteboard(bundle.pairingURI)
                        showFeedback("已复制配对链接", isError: false)
                    }
                    .buttonStyle(.bordered)
                }
            }
            .padding(DesignTokens.Spacing.xl)
            .navigationTitle("扫码配对")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("关闭") { isPairingQrSheetPresented = false }
                }
            }
        }
    }

    // MARK: - Actions & Helpers

    private func loadInitialState() {
        activeKeyBundle = try? coordinator.currentKeyBundle()
        if let config = coordinator.backendConfig {
            selectedKind = config.kind
            switch config {
            case .folder:
                break
            case let .webDAV(dav):
                webDAVBaseURL = dav.baseURL
                webDAVRemotePath = dav.remotePath
                webDAVAllowLANPlaintext = dav.allowLANPlaintextHTTP
            case let .s3(s3):
                s3Endpoint = s3.endpoint
                s3Region = s3.region
                s3Bucket = s3.bucket
                s3Prefix = s3.prefix
                s3UsesPathStyle = s3.usesPathStyle
                s3AllowLANPlaintext = s3.allowLANPlaintextHTTP
            }
        }
    }

    private func triggerGenerateIdentity() {
        if coordinator.hasKey {
            pendingReplaceAction = .generateNew
        } else {
            executeIdentityAction(.generateNew, allowReplace: false)
        }
    }

    private func triggerImport(_ raw: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if coordinator.hasKey {
            pendingReplaceAction = .importMaterial(trimmed)
        } else {
            executeIdentityAction(.importMaterial(trimmed), allowReplace: false)
        }
    }

    private func executeIdentityAction(_ action: PendingIdentityAction, allowReplace: Bool) {
        do {
            let bundle: SyncKeyBundle
            switch action {
            case .generateNew:
                bundle = try coordinator.generateNewIdentity(allowReplace: allowReplace)
                showFeedback("已生成新同步密钥，请妥善备份 12 词助记词或恢复码。", isError: false)
            case let .importMaterial(material):
                bundle = try coordinator.importKey(material, allowReplace: allowReplace)
                importInput = ""
                showFeedback("同步密钥导入成功（指纹 \(bundle.keyFingerprintHex)）。", isError: false)
            }
            activeKeyBundle = bundle
        } catch {
            showFeedback(error.localizedDescription, isError: true)
        }
    }

    private func handlePickedFolder(_ result: Result<URL, any Error>) {
        switch result {
        case let .success(url):
            do {
                let bookmark = try SystemBookmarkResolver.bookmarkForPickedFolder(url)
                let displayName = url.lastPathComponent.isEmpty ? url.path : url.lastPathComponent
                let config = SyncBackendConfig.folder(FolderSyncConfig(bookmark: bookmark, displayName: displayName))
                Task {
                    do {
                        try await coordinator.configureBackend(config, credentials: .none)
                        showFeedback("已连接共享目录：\(displayName)", isError: false)
                    } catch is CancellationError {
                        return
                    } catch {
                        showFeedback("启用目录失败：\(error.localizedDescription)", isError: true)
                    }
                }
            } catch {
                showFeedback("创建目录安全书签失败：\(error.localizedDescription)", isError: true)
            }
        case let .failure(error):
            showFeedback("选择目录失败：\(error.localizedDescription)", isError: true)
        }
    }

    private func handlePickedQrImage(_ result: Result<URL, any Error>) {
        switch result {
        case let .success(url):
            let didStart = url.startAccessingSecurityScopedResource()
            defer { if didStart { url.stopAccessingSecurityScopedResource() } }
            do {
                let data = try Data(contentsOf: url)
                guard let decoded = SyncQrImageDecoder.decodeFirstQRCode(from: data) else {
                    showFeedback("未能在所选图片中识别到二维码", isError: true)
                    return
                }
                importInput = decoded
                triggerImport(decoded)
            } catch {
                showFeedback("读取二维码图片失败：\(error.localizedDescription)", isError: true)
            }
        case let .failure(error):
            showFeedback("选择图片失败：\(error.localizedDescription)", isError: true)
        }
    }

    private func showFeedback(_ message: String, isError: Bool) {
        feedbackMessage = message
        feedbackIsError = isError
    }

    private func copyToPasteboard(_ text: String) {
        #if os(macOS)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #elseif os(iOS)
        UIPasteboard.general.string = text
        #endif
    }

    // MARK: - Pre-validation helper (testable without UI)

    public struct ImportPreviewStatus: Sendable, Equatable {
        public let isValid: Bool
        public let message: String
    }

    public static func previewImportStatus(_ raw: String) -> ImportPreviewStatus? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        if trimmed.hasPrefix(SyncKeyCodec.pairingPrefix) {
            if SyncKeyCodec.masterKey(fromPairingURI: trimmed) != nil {
                return ImportPreviewStatus(isValid: true, message: "配对链接格式有效")
            }
            return ImportPreviewStatus(isValid: false, message: "配对链接长度或编码无效")
        }

        if trimmed.uppercased().hasPrefix(SyncKeyCodec.recoveryPrefix) {
            if SyncKeyCodec.masterKey(fromRecoveryCode: trimmed) != nil {
                return ImportPreviewStatus(isValid: true, message: "HLMK1 恢复码 CRC-16 校验通过")
            }
            return ImportPreviewStatus(isValid: false, message: "HLMK1 恢复码未通过校验，请核对字符")
        }

        let wordCount = trimmed.split(whereSeparator: \.isWhitespace).count
        if wordCount == 12 {
            return ImportPreviewStatus(isValid: true, message: "已输入 12 个助记词，可点击导入")
        }
        return ImportPreviewStatus(isValid: false, message: "当前已输入 \(wordCount) 个词（需 12 词助记词，或 HLMK1-... 恢复码）")
    }
}
