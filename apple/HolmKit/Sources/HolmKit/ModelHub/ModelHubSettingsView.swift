import SwiftUI

/// System-style Model Hub settings shared by macOS and iOS.
public struct ModelHubSettingsView: View {
    @Bindable public var store: ModelHubStore
    @Environment(\.dismiss) private var dismiss
    @FocusState private var isConfigNameFocused: Bool

    @State private var draft: ModelProfileDraft
    @State private var initialDraftSnapshot: ModelProfileDraft
    @State private var apiKeyInput: String = ""
    @State private var initialApiKeySnapshot: String = ""
    @State private var isApiKeyRevealed: Bool = false
    @State private var sniffController = KeySniffController()

    @State private var isModelPickerExpanded: Bool = false
    @State private var modelSearchQuery: String = ""
    @State private var customModelDraftInput: String = ""

    @State private var isAdvancedExpanded: Bool = false
    @State private var newHeaderName: String = ""
    @State private var newHeaderValue: String = ""
    @State private var newHeaderIsSensitive: Bool = false
    @State private var headerValidationError: String?
    @State private var sensitiveHeaderInputs: [String: String] = [:]

    @State private var isProbingDraft: Bool = false
    @State private var draftProbeResult: ConnectionProbeResult?
    @State private var feedbackMessage: String?
    @State private var feedbackIsError: Bool = false

    public init(store: ModelHubStore) {
        self.store = store
        let initialDraft: ModelProfileDraft
        if let active = store.activeProfile {
            initialDraft = ModelProfileDraft(profile: active)
        } else if let defaultPreset = store.officialPresets.first {
            initialDraft = ModelProfileDraft(preset: defaultPreset, name: "日常主力")
        } else {
            initialDraft = ModelProfileDraft(
                name: "日常主力",
                providerId: "openai",
                protocolFamily: .openAICompatible,
                baseURL: "https://api.openai.com/v1",
                modelId: "",
                requiresAPIKey: true
            )
        }
        _draft = State(initialValue: initialDraft)
        _initialDraftSnapshot = State(initialValue: initialDraft)
    }

    private var hasUnsavedChanges: Bool {
        draft != initialDraftSnapshot
            || apiKeyInput != initialApiKeySnapshot
            || !sensitiveHeaderInputs.isEmpty
    }

    private var activePreset: ProviderPresetInfo? {
        store.preset(for: draft.providerId)
    }

    private var providerDisplayName: String {
        if draft.providerId == "custom_gateway" {
            return "自定义兼容网关"
        }
        return activePreset?.displayName ?? draft.providerId
    }

    private var providerSelection: Binding<String> {
        Binding(
            get: { draft.providerId },
            set: { nextProviderId in
                guard nextProviderId != draft.providerId else { return }
                if let preset = store.preset(for: nextProviderId) {
                    applyPresetToDraft(preset, clearKey: false)
                } else {
                    draft.providerId = nextProviderId
                    draft.modelId = ""
                    draftProbeResult = nil
                }
            }
        )
    }

    private var hasExistingNonEmptyProfile: Bool {
        guard let draftId = draft.id,
              let existing = store.profiles.first(where: { $0.id == draftId }) else {
            return false
        }
        return Self.isExistingNonEmptyProfile(
            existing,
            hasStoredSecret: store.hasStoredSecret(for: existing.secretAccount),
            defaultBaseURL: store.preset(for: existing.providerId)?.defaultBaseURL
        )
    }

    static func isExistingNonEmptyProfile(
        _ existing: ModelProfile,
        hasStoredSecret: Bool,
        defaultBaseURL: String?
    ) -> Bool {
        if existing.providerId == "custom_gateway" {
            return true
        }
        let trimmedBaseURL = existing.baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        let hasCustomURL = (defaultBaseURL == nil && !trimmedBaseURL.isEmpty)
            || (defaultBaseURL != nil && existing.baseURL != defaultBaseURL)
        return hasStoredSecret || hasCustomURL
    }

    static func hasSelectedModel(_ draft: ModelProfileDraft) -> Bool {
        !draft.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    static func modelIdAfterApplyingPreset(
        currentProviderId: String,
        currentModelId: String,
        presetProviderId: String
    ) -> String {
        guard currentProviderId == presetProviderId else { return "" }
        return currentModelId.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var currentReadiness: ReadinessState {
        Self.resolveDraftReadiness(
            draft: draft,
            apiKeyInput: apiKeyInput,
            sensitiveHeaderInputs: sensitiveHeaderInputs,
            isProbingDraft: isProbingDraft,
            draftProbeResult: draftProbeResult,
            savedProfile: draft.id.flatMap { id in store.profiles.first(where: { $0.id == id }) },
            savedSecret: draft.id.flatMap { id in
                store.profiles.first(where: { $0.id == id }).flatMap { store.loadSecret(for: $0.secretAccount) }
            },
            savedReadiness: draft.id.flatMap { store.readinessByProfileId[$0] },
            fallbackEvaluate: { evaluateDraftReadiness() }
        )
    }

    static func resolveDraftReadiness(
        draft: ModelProfileDraft,
        apiKeyInput: String,
        sensitiveHeaderInputs: [String: String],
        isProbingDraft: Bool,
        draftProbeResult: ConnectionProbeResult?,
        savedProfile: ModelProfile?,
        savedSecret: String?,
        savedReadiness: ReadinessState?,
        fallbackEvaluate: () -> ReadinessState
    ) -> ReadinessState {
        if isProbingDraft {
            return .probing
        }
        if let draftProbeResult {
            if draftProbeResult.isSuccess {
                return .ready(latencyMs: draftProbeResult.latencyMs)
            }
            if let err = draftProbeResult.error {
                return .error(err)
            }
        }
        if let saved = savedProfile,
           saved.providerId == draft.providerId,
           saved.baseURL == draft.baseURL,
           saved.modelId == draft.modelId,
           saved.protocolFamily == draft.protocolFamily,
           saved.requiresAPIKey == draft.requiresAPIKey,
           saved.customHeaders == draft.customHeaders,
           saved.sensitiveHeaderAccounts == draft.sensitiveHeaderAccounts,
           sensitiveHeaderInputs.isEmpty {
            let trimmedKey = apiKeyInput.trimmingCharacters(in: .whitespacesAndNewlines)
            let trimmedSavedKey = (savedSecret ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmedKey == trimmedSavedKey {
                if saved.requiresAPIKey && trimmedKey.isEmpty {
                    return .unconfigured
                }
                return savedReadiness ?? .unconfigured
            }
        }
        return fallbackEvaluate()
    }

    private var currentMergedModels: [MergedModelOption] {
        store.mergedModels(
            providerId: draft.providerId,
            baseURL: draft.baseURL,
            secretAccount: draft.secretAccount,
            apiKeyInput: draft.requiresAPIKey ? apiKeyInput : nil,
            selectedModelId: draft.modelId,
            searchQuery: modelSearchQuery
        )
    }

    private var isRefreshingModels: Bool {
        store.isRefreshingModels(
            providerId: draft.providerId,
            baseURL: draft.baseURL,
            secretAccount: draft.secretAccount,
            apiKeyInput: draft.requiresAPIKey ? apiKeyInput : nil
        )
    }

    private var currentModelFetchError: LlmMappedError? {
        store.modelFetchError(
            providerId: draft.providerId,
            baseURL: draft.baseURL,
            secretAccount: draft.secretAccount,
            apiKeyInput: draft.requiresAPIKey ? apiKeyInput : nil
        )
    }

    public var body: some View {
        #if os(macOS)
        formContent
        #else
        NavigationStack {
            formContent
                .navigationTitle("模型与渠道中心")
        }
        #endif
    }

    private var formContent: some View {
        Form {
            savedProfilesSection
            discoveredChannelsSection
            providerEditorSection
            advancedGatewaySection
        }
        .formStyle(.grouped)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            saveBar
        }
        .onAppear {
            Task { @MainActor in
                isConfigNameFocused = false
            }
            syncDraftFromActiveProfile()
            if store.discoverySnapshot.discoveredAtMs == 0 && !store.isDiscovering {
                Task {
                    await store.refreshLocalDiscovery()
                }
            }
        }
        .onChange(of: apiKeyInput) { _, newValue in
            if sniffController.isProgrammaticKeyUpdate {
                sniffController.endProgrammaticBackfill()
                return
            }
            draftProbeResult = nil
            let action = sniffController.evaluateUserKeyEdit(
                newValue,
                currentProviderId: draft.providerId,
                hasExistingNonEmptyProfile: hasExistingNonEmptyProfile,
                presets: store.presets,
                core: store.core
            )
            if case let .autoSwitchPreset(providerId) = action,
               let preset = store.preset(for: providerId) {
                applyPresetToDraft(preset, clearKey: false)
            }
        }
    }

    // MARK: - Saved Profiles

    private var savedProfilesSection: some View {
        Section {
            if store.profiles.isEmpty {
                Text("尚未保存配置。可从下方选择渠道、确认模型后保存并启用。")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(store.profiles) { profile in
                    savedProfileRow(profile)
                }
            }

            Button {
                startNewProfileDraft()
            } label: {
                Label("添加渠道", systemImage: "plus")
            }
            .buttonStyle(.borderless)
        } header: {
            Text("已保存配置")
        } footer: {
            if !store.profiles.isEmpty {
                Text("点击配置名称编辑；点击「启用」切换当前配置。")
            }
        }
    }

    private func savedProfileRow(_ profile: ModelProfile) -> some View {
        let isEditing = draft.id == profile.id
        let isActive = store.activeProfileId == profile.id
        let readiness = store.readinessByProfileId[profile.id] ?? .unconfigured

        return HStack(spacing: 10) {
            Circle()
                .fill(readinessColor(readiness))
                .frame(width: 8, height: 8)

            Button {
                loadProfileIntoEditor(profile)
            } label: {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(profile.name)
                            .font(.body.weight(isEditing ? .semibold : .regular))
                            .lineLimit(1)
                        if isActive {
                            Text("当前")
                                .font(.caption.weight(.medium))
                                .foregroundStyle(Color.accentColor)
                        }
                    }
                    Text(store.displayModelName(for: profile))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if isEditing {
                Image(systemName: "pencil")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            if !isActive {
                Button("启用") {
                    store.switchActiveProfile(id: profile.id)
                    loadProfileIntoEditor(profile)
                    setFeedback("已启用「\(profile.name)」", isError: false)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(profile.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }

            Button(role: .destructive) {
                deleteProfileFromBar(profile)
            } label: {
                Image(systemName: "trash")
            }
            .buttonStyle(.borderless)
            .help("删除配置「\(profile.name)」")
        }
        .padding(.vertical, 2)
        .listRowBackground(isEditing ? Color.accentColor.opacity(0.08) : nil)
    }

    // MARK: - Discovered Channels

    private var discoveredChannelsSection: some View {
        let newLocalServices = store.discoverySnapshot.localServices.filter {
            store.existingLocalProfile(for: $0) == nil
        }
        let newEnvKeys = store.discoverySnapshot.envKeys.filter {
            store.existingEnvProfile(for: $0) == nil
        }
        let allConfigured = !store.discoverySnapshot.isEmpty && newLocalServices.isEmpty && newEnvKeys.isEmpty

        return Section {
            if allConfigured {
                HStack(spacing: 10) {
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(DesignTokens.toneColor(.positive))
                    Text("本机服务均已配置")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    Spacer(minLength: 8)
                    Button {
                        Task {
                            await store.refreshLocalDiscovery()
                        }
                    } label: {
                        if store.isDiscovering {
                            ProgressView()
                                .controlSize(.small)
                        } else {
                            Label("刷新发现", systemImage: "arrow.clockwise")
                        }
                    }
                    .buttonStyle(.borderless)
                    .font(.caption)
                    .disabled(store.isDiscovering)
                }
                .padding(.vertical, 2)
            } else if store.discoverySnapshot.isEmpty {
                HStack(spacing: 10) {
                    Text(
                        store.isDiscovering
                            ? "正在探测本机模型服务与环境变量密钥…"
                            : "未检测到新的本机模型服务或环境变量密钥。"
                    )
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    Spacer(minLength: 8)
                    Button {
                        Task {
                            await store.refreshLocalDiscovery()
                        }
                    } label: {
                        if store.isDiscovering {
                            ProgressView()
                                .controlSize(.small)
                        } else {
                            Label("刷新发现", systemImage: "arrow.clockwise")
                        }
                    }
                    .buttonStyle(.borderless)
                    .font(.caption)
                    .disabled(store.isDiscovering)
                }
            } else {
                ForEach(newLocalServices) { service in
                    discoveredLocalRow(service)
                }
                ForEach(newEnvKeys) { envItem in
                    discoveredEnvRow(envItem)
                }
                HStack {
                    Button {
                        Task {
                            await store.refreshLocalDiscovery()
                        }
                    } label: {
                        if store.isDiscovering {
                            ProgressView()
                                .controlSize(.small)
                        } else {
                            Label("刷新发现", systemImage: "arrow.clockwise")
                        }
                    }
                    .buttonStyle(.borderless)
                    .font(.caption)
                    .disabled(store.isDiscovering)
                    Spacer(minLength: 0)
                }
            }

            #if os(macOS)
            if store.signingMode == .adHocOrUnsigned {
                Button("从系统钥匙串导入旧密钥") {
                    importLegacyKeychainManually()
                }
                .buttonStyle(.borderless)
                .font(.caption)
            }
            #endif
        } header: {
            Text("自动发现")
        } footer: {
            if !allConfigured {
                Text("仅显示尚未添加的新服务；添加到下方表单后，选择模型并保存。")
            }
        }
    }

    private func discoveredLocalRow(_ service: LocalServiceDiscovery) -> some View {
        let existing = store.existingLocalProfile(for: service)
        return HStack(spacing: 10) {
            Circle()
                .fill(service.models.isEmpty ? DesignTokens.toneColor(.warning) : DesignTokens.toneColor(.positive))
                .frame(width: 8, height: 8)

            VStack(alignment: .leading, spacing: 2) {
                Text(service.displayName)
                    .font(.body)
                    .lineLimit(1)
                Text(
                    service.models.isEmpty
                        ? "在线 · 暂无可用模型"
                        : "在线 · \(service.models.count) 个模型 · \(service.latencyMs) ms"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            }

            Spacer(minLength: 8)

            Button(existing == nil ? "添加" : "编辑") {
                if let existing {
                    loadProfileIntoEditor(existing)
                } else {
                    loadDraftIntoEditor(ModelProfileDraft(localService: service), apiKey: "")
                    isModelPickerExpanded = true
                    setFeedback("已填入「\(service.displayName)」渠道，请选择模型后保存。", isError: false)
                }
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
        .padding(.vertical, 2)
    }

    private func discoveredEnvRow(_ envItem: EnvKeyDiscovery) -> some View {
        let existing = store.existingEnvProfile(for: envItem)
        return HStack(spacing: 10) {
            Circle()
                .fill(DesignTokens.toneColor(.positive))
                .frame(width: 8, height: 8)

            VStack(alignment: .leading, spacing: 2) {
                Text("环境变量 \(envItem.envVarName)")
                    .font(.body)
                    .lineLimit(1)
                Text("\(envItem.displayName) · \(envItem.maskedPreview)")
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }

            Spacer(minLength: 8)

            Button(existing == nil ? "添加" : "更新密钥") {
                let nextDraft = existing.map(ModelProfileDraft.init(profile:))
                    ?? ModelProfileDraft(envDiscovery: envItem)
                let key = store.discoveryService.readEnvSecret(for: envItem.envVarName) ?? ""
                loadDraftIntoEditor(nextDraft, apiKey: key)
                isModelPickerExpanded = !Self.hasSelectedModel(nextDraft)
                setFeedback("已填入环境变量密钥，保存后生效。", isError: false)
                triggerDraftModelsRefresh(force: false)
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
        .padding(.vertical, 2)
    }

    // MARK: - Provider Editor

    private var providerEditorSection: some View {
        Section {
            LabeledContent("配置名称") {
                TextField("配置名称", text: $draft.name, prompt: Text("例如：日常主力"))
                    .textFieldStyle(.roundedBorder)
                    .labelsHidden()
                    .focused($isConfigNameFocused)
                    .frame(minWidth: 140, maxWidth: 320)
            }

            LabeledContent("厂商") {
                Picker("厂商", selection: providerSelection) {
                    ForEach(store.presets) { preset in
                        Text(preset.displayName).tag(preset.providerId)
                    }
                    if !store.presets.contains(where: { $0.providerId == draft.providerId }) {
                        Text(providerDisplayName).tag(draft.providerId)
                    }
                }
                .labelsHidden()
                .pickerStyle(.menu)
                .frame(minWidth: 140, maxWidth: 320)
            }

            LabeledContent("协议") {
                Text(activePreset?.protocolFamily.displayName ?? draft.protocolFamily.displayName)
                    .foregroundStyle(.secondary)
            }

            LabeledContent("端点") {
                Text(draft.baseURL)
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(draft.baseURL)
            }

            LabeledContent(draft.requiresAPIKey ? "API Key" : "API Key（可选）") {
                apiKeyField
            }

            if let suggestion = sniffController.pendingProviderSwitch {
                HStack(spacing: 8) {
                    Text("检测到疑似 \(suggestion.displayName) 密钥")
                        .font(.caption)
                    Spacer(minLength: 4)
                    Button("切换") {
                        applyPresetToDraft(suggestion, clearKey: false)
                        sniffController.clearSuggestions()
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.mini)
                    Button("保持当前") {
                        sniffController.clearSuggestions()
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.mini)
                }
            }

            if !sniffController.ambiguousCandidateIds.isEmpty {
                HStack(spacing: 6) {
                    Text("识别为 sk- 前缀")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    ForEach(sniffController.ambiguousCandidateIds, id: \.self) { candidateId in
                        if let preset = store.preset(for: candidateId) {
                            Button(preset.displayName) {
                                applyPresetToDraft(preset, clearKey: false)
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.mini)
                        }
                    }
                }
            }

            LabeledContent("模型") {
                modelPickerControl
            }

            if let fetchErr = currentModelFetchError {
                Text("未拉取到在线列表，已显示精选候选（\(fetchErr.title)）")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            if isModelPickerExpanded {
                modelPickerPanel
            }

        } header: {
            Text(draft.id == nil ? "添加渠道" : "编辑渠道")
        } footer: {
            Text("表单修改在保存后生效。未选择模型时不会发起真实推理。")
        }
    }

    private var apiKeyField: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                apiKeyTextInput
                apiKeyVisibilityButton
                testConnectionButton
            }
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    apiKeyTextInput
                    apiKeyVisibilityButton
                }
                testConnectionButton
            }
        }
    }

    private var apiKeyTextInput: some View {
        Group {
            if isApiKeyRevealed {
                TextField(
                    "API Key",
                    text: $apiKeyInput,
                    prompt: Text(draft.requiresAPIKey ? "粘贴 API Key" : "本地服务可留空")
                )
            } else {
                SecureField(
                    "API Key",
                    text: $apiKeyInput,
                    prompt: Text(draft.requiresAPIKey ? "粘贴 API Key" : "本地服务可留空")
                )
            }
        }
        .textFieldStyle(.roundedBorder)
        .labelsHidden()
        #if os(iOS)
        .textInputAutocapitalization(.never)
        #endif
        .autocorrectionDisabled()
        .frame(minWidth: 140, maxWidth: 300)
        .onSubmit {
            triggerDraftModelsRefresh(force: false)
        }
    }

    private var apiKeyVisibilityButton: some View {
        Button {
            isApiKeyRevealed.toggle()
        } label: {
            Image(systemName: isApiKeyRevealed ? "eye.slash" : "eye")
        }
        .buttonStyle(.borderless)
        .help(isApiKeyRevealed ? "隐藏明文" : "显示明文")
    }

    private var testConnectionButton: some View {
        Button {
            runDraftConnectionProbe()
        } label: {
            if isProbingDraft {
                ProgressView()
                    .controlSize(.small)
            } else {
                Text("测试连接")
            }
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
        .disabled(isProbingDraft || !Self.hasSelectedModel(draft))
    }

    private var modelPickerControl: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                modelPickerButton
                refreshModelsButton
            }
            VStack(alignment: .leading, spacing: 6) {
                modelPickerButton
                refreshModelsButton
            }
        }
    }

    private var modelPickerButton: some View {
        Button {
            withAnimation(.easeInOut(duration: 0.15)) {
                isModelPickerExpanded.toggle()
            }
        } label: {
            HStack(spacing: 8) {
                Text(selectedModelDisplayLabel)
                    .lineLimit(1)
                Spacer(minLength: 4)
                if !draft.modelId.isEmpty {
                    Text(draft.modelId)
                        .font(.caption2.monospaced())
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                Image(systemName: isModelPickerExpanded ? "chevron.up" : "chevron.down")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(
                DesignTokens.surfaceBackground,
                in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
            )
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                    .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .frame(minWidth: 160, maxWidth: 340)
    }

    private var refreshModelsButton: some View {
        Button {
            triggerDraftModelsRefresh(force: true)
        } label: {
            if isRefreshingModels {
                ProgressView()
                    .controlSize(.small)
            } else {
                Label("刷新列表", systemImage: "arrow.clockwise")
            }
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
        .disabled(isRefreshingModels)
    }

    private var modelPickerPanel: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            TextField(
                "搜索模型",
                text: $modelSearchQuery,
                prompt: Text("搜索模型名称或 ID…")
            )
                .textFieldStyle(.roundedBorder)
                .labelsHidden()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
                .autocorrectionDisabled()

            let options = currentMergedModels
            if options.isEmpty {
                Text(
                    draft.providerId == "magpie"
                        ? "未匹配到模型，可清空搜索词、点击「刷新列表」或在下方输入自定义 Model ID。"
                        : (draft.providerId == "ollama" || draft.providerId == "lm_studio" || draft.providerId == "mlx"
                            ? "本机未加载模型，请先启动 Ollama / LM Studio / MLX 服务并加载模型。"
                            : "未匹配到模型，可在下方直接输入自定义 Model ID。")
                )
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(.vertical, DesignTokens.Spacing.xs)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                        ForEach(groupedModelSections(options), id: \.title) { section in
                            VStack(alignment: .leading, spacing: 4) {
                                Text(section.title)
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(.secondary)
                                ForEach(section.items) { item in
                                    modelOptionRow(item)
                                }
                            }
                        }
                    }
                }
                .frame(maxHeight: 220)
            }

            Divider()

            HStack(spacing: DesignTokens.Spacing.sm) {
                TextField(
                    "自定义 Model ID",
                    text: $customModelDraftInput,
                    prompt: Text("手动输入自定义 Model ID…")
                )
                    .textFieldStyle(.roundedBorder)
                    .labelsHidden()
                    #if os(iOS)
                    .textInputAutocapitalization(.never)
                    #endif
                    .autocorrectionDisabled()
                Button("使用") {
                    applyModelSelection(customModelDraftInput)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(customModelDraftInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(DesignTokens.Spacing.sm)
        .background(
            DesignTokens.surfaceBackground,
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private var readinessInline: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                Circle()
                    .fill(readinessColor(currentReadiness))
                    .frame(width: 7, height: 7)
                Text(readinessTitle(currentReadiness))
                    .font(.callout)
            }
            if case .unconfigured = currentReadiness {
                Text(unconfiguredReasonText)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            } else if case let .error(mapped) = currentReadiness {
                Text(mapped.actionableHint)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            } else if case .offline = currentReadiness {
                Text("请先启动 Magpie、Ollama 或 LM Studio。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private var saveBar: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let feedbackMessage {
                feedbackRow(feedbackMessage)
            }
            HStack(spacing: 12) {
                readinessInline
                Spacer(minLength: 8)
                if hasUnsavedChanges {
                    Button("取消") {
                        revertDraftEdits()
                    }
                    .buttonStyle(.bordered)
                    .fixedSize()

                    saveButton
                } else {
                    Button("完成") {
                        dismiss()
                    }
                    .buttonStyle(.borderedProminent)
                    .fixedSize()
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(.bar)
        .overlay(alignment: .top) {
            Divider()
        }
    }

    private func revertDraftEdits() {
        loadDraftIntoEditor(initialDraftSnapshot, apiKey: initialApiKeySnapshot, updateBaseline: false)
    }

    private var saveButton: some View {
        Button {
            saveCurrentDraft()
        } label: {
            Label("保存并启用", systemImage: "checkmark.circle")
        }
        .buttonStyle(.borderedProminent)
        .fixedSize()
        .disabled(!Self.hasSelectedModel(draft))
    }

    private func feedbackRow(_ message: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: feedbackIsError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                .foregroundStyle(
                    feedbackIsError
                        ? DesignTokens.toneColor(.critical)
                        : DesignTokens.toneColor(.positive)
                )
            Text(message)
                .font(.caption)
            Spacer(minLength: 0)
        }
    }

    // MARK: - Advanced Gateway & Headers

    private var advancedGatewaySection: some View {
        Section {
            DisclosureGroup("高级设置：自定义网关与请求头", isExpanded: $isAdvancedExpanded) {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
                    if draft.providerId != "custom_gateway" {
                        Button("切换为自定义网关") {
                            draft.providerId = "custom_gateway"
                            draft.modelId = ""
                            draft.sourceKind = .manual
                            draftProbeResult = nil
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }

                    LabeledContent("协议族") {
                        Picker("协议族", selection: $draft.protocolFamily) {
                            ForEach(ProtocolFamily.allCases, id: \.self) { family in
                                Text(family.displayName).tag(family)
                            }
                        }
                        .labelsHidden()
                        .pickerStyle(.menu)
                        .onChange(of: draft.protocolFamily) { _, _ in
                            draftProbeResult = nil
                        }
                    }

                    LabeledContent("Base URL") {
                        TextField(
                            "Base URL",
                            text: $draft.baseURL,
                            prompt: Text("https://api.example.com/v1")
                        )
                            .textFieldStyle(.roundedBorder)
                            .labelsHidden()
                            #if os(iOS)
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            #endif
                            .autocorrectionDisabled()
                            .onChange(of: draft.baseURL) { _, _ in
                                draftProbeResult = nil
                            }
                    }

                    LabeledContent("采样温度") {
                        HStack(spacing: 8) {
                            Slider(value: $draft.temperature, in: 0.0...1.5, step: 0.05)
                            Text(String(format: "%.2f", draft.temperature))
                                .font(.caption.monospacedDigit())
                                .frame(width: 34, alignment: .trailing)
                        }
                    }

                    Toggle("需要 API Key 鉴权", isOn: $draft.requiresAPIKey)
                        .onChange(of: draft.requiresAPIKey) { _, _ in
                            draftProbeResult = nil
                        }

                    Divider()

                    Text("自定义请求头")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)

                    ForEach(draft.customHeaders.keys.sorted(), id: \.self) { name in
                        HStack {
                            Text(name)
                                .font(.caption.monospaced())
                            Text("= \(draft.customHeaders[name] ?? "")")
                                .font(.caption2.monospaced())
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                            Spacer()
                            Button(role: .destructive) {
                                draft.customHeaders.removeValue(forKey: name)
                                draftProbeResult = nil
                            } label: {
                                Image(systemName: "trash")
                            }
                            .buttonStyle(.borderless)
                        }
                    }

                    let sensitiveNames = Set(draft.sensitiveHeaderAccounts.keys)
                        .union(sensitiveHeaderInputs.keys)
                        .sorted()
                    ForEach(sensitiveNames, id: \.self) { name in
                        HStack {
                            Label(name, systemImage: "lock.fill")
                                .font(.caption.monospaced())
                                .foregroundStyle(Color.accentColor)
                            Text("••••••（已隔离存储）")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                            Spacer()
                            Button(role: .destructive) {
                                draft.sensitiveHeaderAccounts.removeValue(forKey: name)
                                sensitiveHeaderInputs[name] = ""
                                draftProbeResult = nil
                            } label: {
                                Image(systemName: "trash")
                            }
                            .buttonStyle(.borderless)
                        }
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 8) {
                            TextField("Header 名", text: $newHeaderName, prompt: Text("Header 名"))
                                .textFieldStyle(.roundedBorder)
                                .labelsHidden()
                                #if os(iOS)
                                .textInputAutocapitalization(.never)
                                #endif
                                .autocorrectionDisabled()
                                .onChange(of: newHeaderName) { _, newValue in
                                    if ModelHubStore.isSensitiveHeaderName(newValue) {
                                        newHeaderIsSensitive = true
                                    }
                                }
                            TextField("Header 值", text: $newHeaderValue, prompt: Text("Header 值"))
                                .textFieldStyle(.roundedBorder)
                                .labelsHidden()
                                #if os(iOS)
                                .textInputAutocapitalization(.never)
                                #endif
                                .autocorrectionDisabled()
                            Toggle("敏感", isOn: $newHeaderIsSensitive)
                                #if os(macOS)
                                .toggleStyle(.checkbox)
                                #endif
                                .fixedSize()
                        }
                        HStack {
                            if let headerValidationError {
                                Text(headerValidationError)
                                    .font(.caption2)
                                    .foregroundStyle(DesignTokens.toneColor(.critical))
                            }
                            Spacer()
                            Button("添加请求头") {
                                addCustomHeaderToDraft()
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                        }
                    }
                }
                .padding(.vertical, 4)
            }
        }
    }

    // MARK: - Model Picker Helpers

    private var selectedModelDisplayLabel: String {
        let trimmed = draft.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return "请选择模型"
        }
        if let option = currentMergedModels.first(where: { $0.rawId == trimmed }) {
            return "\(option.displayName) (\(option.tier.displayName))"
        }
        return store.core.cleanModelName(rawId: trimmed, displayHint: nil).displayName
    }

    private func modelOptionRow(_ item: MergedModelOption) -> some View {
        let isSelected = item.rawId == draft.modelId
        return Button {
            applyModelSelection(item.rawId)
        } label: {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                    .font(.caption)
                    .foregroundStyle(isSelected ? Color.accentColor : .secondary)

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(item.displayName)
                            .font(.caption.weight(.medium))
                        if let tag = item.providerTag {
                            Text(tag)
                                .font(.caption2)
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(Color.secondary.opacity(0.14), in: Capsule())
                        }
                        Text(item.tier.displayName)
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 1)
                            .background(tierColor(item.tier).opacity(0.15), in: Capsule())
                            .foregroundStyle(tierColor(item.tier))
                    }
                    HStack(spacing: 6) {
                        Text(item.rawId)
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)
                        if let subtitle = item.subtitle, !subtitle.isEmpty {
                            Text("· \(subtitle)")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 4)
            .background(
                isSelected ? Color.accentColor.opacity(0.08) : Color.clear,
                in: RoundedRectangle(cornerRadius: 6)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func groupedModelSections(
        _ options: [MergedModelOption]
    ) -> [(title: String, items: [MergedModelOption])] {
        let groups: [(ModelSourceGroup, String)] = [
            (.localRunning, "本机已加载"),
            (.curatedRecommended, "精选推荐"),
            (.remoteAvailable, "全部可用模型"),
            (.customManual, "自定义模型"),
        ]
        return groups.compactMap { group, title in
            let items = options.filter { $0.sourceGroup == group }
            return items.isEmpty ? nil : (title, items)
        }
    }

    private func readinessTitle(_ readiness: ReadinessState) -> String {
        switch readiness {
        case let .ready(latencyMs):
            return latencyMs.map { "已就绪 · \($0) ms" } ?? "已就绪"
        case .unconfigured:
            return "未就绪"
        case .offline:
            return "本机离线"
        case .probing:
            return "正在测试连接…"
        case let .error(mapped):
            return mapped.title
        }
    }

    private var unconfiguredReasonText: String {
        if draft.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return "未指定模型：请选择或输入一个模型 ID。"
        }
        if draft.requiresAPIKey && apiKeyInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return "未配置密钥：请先填入 API Key，或添加本机模型渠道。"
        }
        return "配置尚未就绪，请检查 Base URL 与模型设置。"
    }

    // MARK: - Actions & Editor Sync

    private func syncDraftFromActiveProfile() {
        if let active = store.activeProfile {
            loadProfileIntoEditor(active)
        } else {
            sniffController.beginProgrammaticBackfill(key: "")
            apiKeyInput = ""
            if apiKeyInput.isEmpty {
                sniffController.endProgrammaticBackfill()
            }
        }
    }

    private func loadProfileIntoEditor(_ profile: ModelProfile) {
        loadDraftIntoEditor(
            ModelProfileDraft(profile: profile),
            apiKey: store.loadSecret(for: profile.secretAccount) ?? ""
        )
    }

    private func loadDraftIntoEditor(
        _ nextDraft: ModelProfileDraft,
        apiKey: String,
        updateBaseline: Bool = true
    ) {
        draft = nextDraft
        if updateBaseline {
            initialDraftSnapshot = nextDraft
            initialApiKeySnapshot = apiKey
        }
        draftProbeResult = nil
        sensitiveHeaderInputs = [:]
        headerValidationError = nil
        isModelPickerExpanded = false
        modelSearchQuery = ""
        customModelDraftInput = ""
        isConfigNameFocused = false
        feedbackMessage = nil
        sniffController.beginProgrammaticBackfill(key: apiKey)
        if apiKeyInput != apiKey {
            apiKeyInput = apiKey
        } else {
            sniffController.endProgrammaticBackfill()
        }
        isAdvancedExpanded = nextDraft.providerId == "custom_gateway"
            || !nextDraft.customHeaders.isEmpty
            || !nextDraft.sensitiveHeaderAccounts.isEmpty
    }

    private func startNewProfileDraft() {
        let defaultPreset = store.officialPresets.first
        let freshDraft = ModelProfileDraft(
            id: nil,
            name: "新配置 \(store.profiles.count + 1)",
            providerId: defaultPreset?.providerId ?? "openai",
            protocolFamily: defaultPreset?.protocolFamily ?? .openAICompatible,
            baseURL: defaultPreset?.defaultBaseURL ?? "https://api.openai.com/v1",
            modelId: "",
            requiresAPIKey: defaultPreset?.requiresAPIKey ?? true,
            secretAccount: nil,
            sourceKind: .manual
        )
        draft = freshDraft
        initialDraftSnapshot = freshDraft
        initialApiKeySnapshot = ""
        draftProbeResult = nil
        sensitiveHeaderInputs = [:]
        headerValidationError = nil
        feedbackMessage = nil
        isAdvancedExpanded = false
        isModelPickerExpanded = false
        modelSearchQuery = ""
        customModelDraftInput = ""
        isConfigNameFocused = false
        sniffController.beginProgrammaticBackfill(key: "")
        if !apiKeyInput.isEmpty {
            apiKeyInput = ""
        } else {
            sniffController.endProgrammaticBackfill()
        }
    }

    private func applyPresetToDraft(_ preset: ProviderPresetInfo, clearKey: Bool) {
        let previousPresetName = store.preset(for: draft.providerId)?.displayName
        draft.modelId = Self.modelIdAfterApplyingPreset(
            currentProviderId: draft.providerId,
            currentModelId: draft.modelId,
            presetProviderId: preset.providerId
        )
        draft.providerId = preset.providerId
        draft.protocolFamily = preset.protocolFamily
        draft.baseURL = preset.defaultBaseURL
        draft.requiresAPIKey = preset.requiresAPIKey
        if draft.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || draft.name == previousPresetName {
            draft.name = preset.displayName
        }
        draftProbeResult = nil
        isModelPickerExpanded = false
        modelSearchQuery = ""
        customModelDraftInput = ""
        if clearKey {
            sniffController.beginProgrammaticBackfill(key: "")
            if !apiKeyInput.isEmpty {
                apiKeyInput = ""
            } else {
                sniffController.endProgrammaticBackfill()
            }
        }
        triggerDraftModelsRefresh(force: false)
    }

    private func saveCurrentDraft() {
        guard Self.hasSelectedModel(draft) else {
            setFeedback("请先选择一个模型，再保存并启用配置。", isError: true)
            return
        }
        do {
            let saved = try store.upsertProfile(
                draft,
                apiKeyInput: draft.requiresAPIKey ? apiKeyInput : (apiKeyInput.isEmpty ? nil : apiKeyInput),
                sensitiveHeaderValues: sensitiveHeaderInputs
            )
            loadProfileIntoEditor(saved)
            setFeedback("已保存并启用「\(saved.name)」", isError: false)
            triggerDraftModelsRefresh(force: false)
        } catch {
            setFeedback(error.localizedDescription, isError: true)
        }
    }

    private func deleteProfileFromBar(_ profile: ModelProfile) {
        do {
            let wasEditing = draft.id == profile.id
            try store.deleteProfile(id: profile.id)
            if wasEditing {
                if let next = store.activeProfile {
                    loadProfileIntoEditor(next)
                } else {
                    startNewProfileDraft()
                }
            }
            setFeedback("已删除配置「\(profile.name)」", isError: false)
        } catch {
            setFeedback(error.localizedDescription, isError: true)
        }
    }

    private func runDraftConnectionProbe() {
        guard Self.hasSelectedModel(draft) else {
            draftProbeResult = ConnectionProbeResult(
                isSuccess: false,
                latencyMs: nil,
                error: LlmMappedError(
                    category: .badRequestOrUnsupportedModel,
                    title: "尚未选择模型",
                    message: "当前配置未指定模型。",
                    actionableHint: "请先选择一个模型，再测试连接。",
                    retryable: false
                )
            )
            return
        }
        isProbingDraft = true
        feedbackMessage = nil
        Task {
            let result = await store.testDraftConnection(
                draft,
                apiKeyInput: draft.requiresAPIKey ? apiKeyInput : (apiKeyInput.isEmpty ? nil : apiKeyInput),
                sensitiveHeaderValues: sensitiveHeaderInputs
            )
            isProbingDraft = false
            draftProbeResult = result
            if result.isSuccess {
                triggerDraftModelsRefresh(force: false)
            }
        }
    }

    private func triggerDraftModelsRefresh(force: Bool) {
        let trimmedKey = apiKeyInput.trimmingCharacters(in: .whitespacesAndNewlines)
        if draft.requiresAPIKey && trimmedKey.isEmpty {
            return
        }
        Task {
            await store.refreshDraftModels(
                providerId: draft.providerId,
                protocolFamily: draft.protocolFamily,
                baseURL: draft.baseURL,
                requiresAPIKey: draft.requiresAPIKey,
                secretAccount: draft.secretAccount,
                apiKeyInput: draft.requiresAPIKey ? apiKeyInput : nil,
                customHeaders: draft.customHeaders,
                sensitiveHeaderAccounts: draft.sensitiveHeaderAccounts,
                force: force
            )
        }
    }

    private func addCustomHeaderToDraft() {
        headerValidationError = nil
        let name = newHeaderName.trimmingCharacters(in: .whitespacesAndNewlines)
        let value = newHeaderValue
        do {
            try LlmHttpClient.validateCustomHeader(name: name, value: value)
            if newHeaderIsSensitive || ModelHubStore.isSensitiveHeaderName(name) {
                draft.customHeaders.removeValue(forKey: name)
                sensitiveHeaderInputs[name] = value
            } else {
                draft.sensitiveHeaderAccounts.removeValue(forKey: name)
                sensitiveHeaderInputs.removeValue(forKey: name)
                draft.customHeaders[name] = value
            }
            newHeaderName = ""
            newHeaderValue = ""
            newHeaderIsSensitive = false
            draftProbeResult = nil
        } catch {
            headerValidationError = error.localizedDescription
        }
    }

    private func importLegacyKeychainManually() {
        do {
            let imported = try store.importLegacyKeychainSecretIfPresent()
            if imported, let active = store.activeProfile {
                loadProfileIntoEditor(active)
                setFeedback("已从系统钥匙串导入旧密钥至「\(active.name)」", isError: false)
            } else {
                setFeedback("系统钥匙串中未发现旧版 BYOK 密钥", isError: false)
            }
        } catch {
            setFeedback(error.localizedDescription, isError: true)
        }
    }

    private func evaluateDraftReadiness() -> ReadinessState {
        guard (try? store.core.normalizeBaseURL(draft.baseURL)) != nil else {
            return .unconfigured
        }
        if draft.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return .unconfigured
        }
        if draft.requiresAPIKey && apiKeyInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return .unconfigured
        }
        if draft.providerId == "magpie" || draft.providerId == "ollama" || draft.providerId == "lm_studio" || draft.providerId == "mlx" {
            let online = store.discoverySnapshot.localServices.contains {
                $0.providerId == draft.providerId || store.areEquivalentLocalEndpoints($0.baseURL, draft.baseURL)
            }
            if !online {
                return .offline
            }
        }
        return .ready(latencyMs: nil)
    }

    private func readinessColor(_ readiness: ReadinessState) -> Color {
        switch readiness {
        case .ready:
            return DesignTokens.toneColor(.positive)
        case .offline:
            return DesignTokens.toneColor(.warning)
        case .error:
            return DesignTokens.toneColor(.critical)
        case .probing:
            return DesignTokens.toneColor(.accent)
        case .unconfigured:
            return .secondary
        }
    }

    private func tierColor(_ tier: CapabilityTier) -> Color {
        switch tier {
        case .fast:
            return .green
        case .balanced:
            return .blue
        case .reasoning:
            return .purple
        }
    }

    private func applyModelSelection(_ modelId: String) {
        let trimmed = modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        draft.modelId = trimmed
        draftProbeResult = nil
        isModelPickerExpanded = false
        modelSearchQuery = ""
        customModelDraftInput = ""
    }

    private func setFeedback(_ message: String, isError: Bool) {
        feedbackMessage = message
        feedbackIsError = isError
    }
}
