import SwiftUI

/// Cross-platform Shaper panel used as a half-screen `.sheet` on iOS
/// and as the `⌘J` right-side Inspector on macOS.
public struct ShaperOverlayView: View {
    @Bindable public var coordinator: ShaperCoordinator
    @Bindable public var store: IslandStore
    public let modelHub: ModelHubStore?
    public let islandId: String?
    public let targetIrNodeId: String?
    public let initialPrompt: String
    public let draftScopePrefix: String?
    /// Human-readable name of the Point-to-Edit target (scope badge only).
    public let targetDisplayLabel: String?
    /// While Point-to-Edit selection is active the panel's `⌘↵` binding is released so the breadcrumb's
    /// `⌘⇧↵` ("AI 修改") is the only handler.
    public let isSelectionMode: Bool
    public let onOpenModelSettings: (() -> Void)?
    public let onStartDemo: (() -> Void)?
    public let onApplyPreview: (() async throws -> Void)?
    public let onDismiss: (() -> Void)?
    public let isShortcutSuppressed: Bool
    public let agentController: AgentTalkController?
    public let onOpenHistoryRollback: (() -> Void)?
    public let onNewConversation: (() -> Void)?
    /// Optional trailing reasoning-effort pill rendered beside `ModelQuickSwitcher` (wired by root views).
    public let reasoningAccessory: AnyView?

    @State private var followUpText: String = ""
    @State private var applyError: String?
    @State private var isMemoryEditorPresented: Bool = false
    @State private var editingMemory: ShaperMemoryItem?
    @State private var memoryContentDraft: String = ""
    @State private var memoryCategoryDraft: ShaperMemoryCategory = .styleLayout
    @State private var memoryErrorText: String?
    @State private var isTechnicalDetailsExpanded: Bool = false

    private var promptBinding: Binding<String> {
        let key = targetScopeKey
        let fallback = initialPrompt
        return Binding(
            get: { coordinator.draftText(for: key, initialPrompt: fallback) },
            set: { coordinator.setDraftText($0, for: key) }
        )
    }

    private var promptText: String {
        get { coordinator.draftText(for: targetScopeKey, initialPrompt: initialPrompt) }
        nonmutating set { coordinator.setDraftText(newValue, for: targetScopeKey) }
    }

    private var suggestionLanguage: SuggestionLanguage {
        HolmKitL10n.isEnglish() ? .en : .zhHans
    }

    public init(
        coordinator: ShaperCoordinator,
        store: IslandStore,
        modelHub: ModelHubStore? = nil,
        islandId: String?,
        targetIrNodeId: String? = nil,
        initialPrompt: String = "",
        draftScopePrefix: String? = nil,
        targetDisplayLabel: String? = nil,
        isSelectionMode: Bool = false,
        isShortcutSuppressed: Bool = false,
        agentController: AgentTalkController? = nil,
        onOpenHistoryRollback: (() -> Void)? = nil,
        onNewConversation: (() -> Void)? = nil,
        onOpenModelSettings: (() -> Void)? = nil,
        onStartDemo: (() -> Void)? = nil,
        onApplyPreview: (() async throws -> Void)? = nil,
        onDismiss: (() -> Void)? = nil,
        reasoningAccessory: AnyView? = nil
    ) {
        self.coordinator = coordinator
        self.store = store
        self.modelHub = modelHub
        self.islandId = islandId
        self.targetIrNodeId = targetIrNodeId
        self.initialPrompt = initialPrompt
        self.draftScopePrefix = draftScopePrefix
        self.targetDisplayLabel = targetDisplayLabel
        self.isSelectionMode = isSelectionMode
        self.isShortcutSuppressed = isShortcutSuppressed
        self.agentController = agentController
        self.onOpenHistoryRollback = onOpenHistoryRollback
        self.onNewConversation = onNewConversation
        self.onOpenModelSettings = onOpenModelSettings
        self.onStartDemo = onStartDemo
        self.onApplyPreview = onApplyPreview
        self.onDismiss = onDismiss
        self.reasoningAccessory = reasoningAccessory
    }

    private var shaperEntryMode: SessionEntryMode {
        if let focused = agentController?.focusedTarget, focused.mode == .recordFocus {
            return .recordFocus
        }
        if islandId == nil {
            return .createIsland
        }
        return targetIrNodeId != nil ? .shapeNode : .shapeIsland
    }

    private var dimensionChips: [PromptDimensionChip] {
        PromptSuggestionEngine.dimensionChips(language: suggestionLanguage)
    }

    private var suggestions: [String] {
        if let islandId, let ctx = coordinator.suggestionContexts[islandId] {
            let items = PromptSuggestionEngine.contextSuggestions(
                context: ctx,
                selectedNodeType: nil,
                language: suggestionLanguage
            )
            if !items.isEmpty {
                return items.map(\.instruction)
            }
        }
        if islandId == nil {
            return suggestionLanguage == .en
                ? [
                    "Build a PR review workspace with syntax-highlighted CodeDiff and approvals",
                    "Create a benchmark cockpit with P95 chart and collapsible LogStream",
                    "Build a searchable JsonTree inspector for agent configs and API responses",
                ]
                : [
                    "做一个 PR 审阅工作台，带语法高亮代码 Diff 与放行记录",
                    "创建一个评测看板，带 P95 曲线和可折叠日志流",
                    "建一个可搜索的 JSON 树检视器，查看配置与接口返回",
                ]
        }
        if targetIrNodeId != nil {
            return suggestionLanguage == .en
                ? [
                    "Add a daily reminder banner",
                    "Refine metric card colors and subtitle copy",
                    "Add a high-threshold warning indicator",
                ]
                : [
                    "增加一个今日提醒横幅",
                    "调整指标卡片颜色与副标题文案",
                    "增加高阈值警告状态提示",
                ]
        }
        return suggestionLanguage == .en
            ? [
                "Add a daily goal card",
                "Highlight a 7-day trend summary on home",
                "Add a quick-log action button",
            ]
            : [
                "增加每日目标提示卡片",
                "在首页加入更直观的趋势提示",
                "补充一条快捷操作按钮",
            ]
    }

    private var targetScopeKey: String {
        let prefix = draftScopePrefix ?? islandId ?? coordinator.defaultDraftPrefix
        return "\(prefix)#\(targetIrNodeId ?? "__root__")"
    }

    private var hasSelectedModel: Bool {
        guard let modelHub else { return true }
        guard let modelId = modelHub.activeProfile?.modelId else { return false }
        return !modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private var canRunRealInference: Bool {
        coordinator.isDemoMode || hasSelectedModel
    }

    public var body: some View {
        // Item 129 / R4-F10: the header stays pinned at the top and the Talk Bar input stays pinned at
        // the bottom; only the conversation / preview body scrolls, so 4+ turns at a 720pt window
        // height can never clip the input or scroll the header under the toolbar.
        VStack(spacing: 0) {
            headerBar
                .padding(.horizontal, DesignTokens.Spacing.lg)
                .padding(.top, DesignTokens.Spacing.lg)
                .padding(.bottom, DesignTokens.Spacing.sm)

            scrollableBody

            if let agentController {
                Divider()
                agentTalkBarSection(agentController)
                    .padding(.horizontal, DesignTokens.Spacing.lg)
                    .padding(.vertical, DesignTokens.Spacing.md)
            }
        }
        .holmDismissKeyboardOnOutsideTap()
        .task(id: targetScopeKey) {
            applyError = nil
            agentController?.injectMemories = coordinator.injectMemoriesForNextRequest
            agentController?.onMemoriesChanged = { [coordinator] in
                await coordinator.refreshMemories()
            }
            await coordinator.refreshMemories()
            if let islandId {
                await coordinator.loadSuggestionContext(for: islandId)
            }
            if let modelHub, !hasSelectedModel, !modelHub.hasAnyConfiguredCloudAPIKey, !modelHub.isDiscovering {
                await modelHub.refreshLocalDiscovery()
            }
        }
        .onAppear {
            if coordinator.promptDrafts[targetScopeKey] == nil && !initialPrompt.isEmpty {
                coordinator.setDraftText(initialPrompt, for: targetScopeKey)
            }
            applyError = nil
        }
        .onChange(of: initialPrompt) { _, newValue in
            if !newValue.isEmpty && coordinator.draftText(for: targetScopeKey).isEmpty {
                coordinator.setDraftText(newValue, for: targetScopeKey)
            }
        }
        .sheet(isPresented: $isMemoryEditorPresented) {
            memoryEditorSheet
        }
    }

    @ViewBuilder
    private var scrollableBody: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
                ShaperScopeControlRow(
                    badge: ShaperScopeBadge(
                        islandId: islandId,
                        targetIrNodeId: targetIrNodeId,
                        targetDisplayLabel: targetDisplayLabel
                    ),
                    modelHub: modelHub,
                    reasoningAccessory: reasoningAccessory,
                    onOpenModelSettings: onOpenModelSettings
                )

                // Design v2 §2.5.1: pass actual Turn-1 injected memories count & IDs from AgentTalkController.
                MemoryStatusCapsule(
                    memories: coordinator.memories,
                    candidates: coordinator.memoryCandidates,
                    injectMemoriesForRequest: coordinator.injectMemoriesForNextRequest,
                    lastInjectedCount: agentController?.lastInjectedMemories.count ?? 0,
                    injectedMemoryIds: Set(agentController?.lastInjectedMemories.map(\.memoryId) ?? []),
                    language: suggestionLanguage,
                    onToggleInjectForRequest: { enabled in
                        coordinator.injectMemoriesForNextRequest = enabled
                        agentController?.injectMemories = enabled
                    },
                    onToggleMemoryEnabled: { id, enabled in
                        Task { await coordinator.toggleMemoryEnabled(memoryId: id, enabled: enabled) }
                    },
                    onDeleteMemory: { id in
                        Task { await coordinator.deleteMemory(memoryId: id) }
                    },
                    onAcceptCandidate: { cand in
                        Task {
                            try? await coordinator.acceptMemoryCandidate(
                                cand,
                                isEnglish: suggestionLanguage == .en
                            )
                        }
                    },
                    onDismissCandidate: { slug in
                        coordinator.dismissMemoryCandidate(keySlug: slug)
                    },
                    onEditMemory: { item in
                        editingMemory = item
                        memoryCategoryDraft = item.category
                        memoryContentDraft = item.content
                        memoryErrorText = nil
                        isMemoryEditorPresented = true
                    },
                    onAddMemory: {
                        editingMemory = nil
                        memoryCategoryDraft = .styleLayout
                        memoryContentDraft = ""
                        memoryErrorText = nil
                        isMemoryEditorPresented = true
                    }
                )

                if let candidate = modelHub?.preferredLocalIcebreakerCandidate {
                    LocalIcebreakerBanner(
                        candidate: candidate,
                        isEnglish: suggestionLanguage == .en
                    ) {
                        guard let modelHub else { return }
                        applyError = nil
                        do {
                            let profile = try modelHub.enableLocalIcebreaker(candidate)
                            store.showToast(
                                ToastMessage(
                                    message: suggestionLanguage == .en
                                        ? "Enabled local model: \(candidate.engineShortName) (\(modelHub.displayModelName(for: profile)))"
                                        : "已启用本机模型：\(candidate.engineShortName)（\(modelHub.displayModelName(for: profile))）",
                                    tone: .positive
                                )
                            )
                        } catch {
                            applyError = error.localizedDescription
                        }
                    }
                } else if !hasSelectedModel {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Image(systemName: "info.circle")
                            .foregroundStyle(.secondary)
                        Text(
                            suggestionLanguage == .en
                                ? "Offline quick mode. Connect a model to unlock live shaping previews."
                                : "离线快捷模式。连接模型后可体验完整对话与实时预览。"
                        )
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Spacer(minLength: 4)
                        if let onOpenModelSettings {
                            Button(suggestionLanguage == .en ? "Choose Model" : "去选模型") {
                                onOpenModelSettings()
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                        }
                    }
                    .padding(DesignTokens.Spacing.sm)
                    .background(
                        Color.secondary.opacity(0.08),
                        in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                    )
                }

                if let agentController {
                    agentSessionSection(agentController)
                }

                if agentController == nil {
                    if !coordinator.isPreviewReady {
                        initialInputSection
                        actionControls
                    }

                    if !coordinator.isRunning && !coordinator.isPreviewReady, let onStartDemo {
                        Button {
                            applyError = nil
                            onStartDemo()
                        } label: {
                            Label("试玩免 Key 演示", systemImage: "play.circle")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                }

                phaseStatusView

                if let applyError {
                    Text(applyError)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }
            .padding(DesignTokens.Spacing.lg)
        }
        #if os(iOS)
        .scrollDismissesKeyboard(.immediately)
        #endif
    }

    private var memoryQuickPresets: [(label: String, content: String, category: ShaperMemoryCategory)] {
        if suggestionLanguage == .en {
            return [
                ("Compact 2-col", "Default to compact two-column layout", .styleLayout),
                ("CNY (¥)", "Default currency to CNY (¥)", .unitThreshold),
                ("24h clock", "Use 24-hour time format", .unitThreshold),
                ("Chart-first", "Prefer charts with concise copy", .styleLayout),
                ("Prefer dark", "Prefer dark appearance", .styleLayout),
                ("Blueprint style", "Prefer Blueprint Arch visual style", .styleLayout),
            ]
        }
        return [
            ("紧凑双列", "默认采用紧凑双列布局", .styleLayout),
            ("人民币元", "金额单位默认使用人民币元（¥）", .unitThreshold),
            ("24 小时制", "时间显示使用 24 小时制", .unitThreshold),
            ("少文字多图表", "界面少文字、优先展示图表", .styleLayout),
            ("优先暗色", "优先使用暗色外观", .styleLayout),
            ("建筑蓝图风格", "偏好「建筑蓝图」视觉风格", .styleLayout),
        ]
    }

    private func inferCategoryLocally(from text: String) -> ShaperMemoryCategory {
        let lower = text.lowercased()
        let unitKeys = ["元", "人民币", "美元", "货币", "金额", "rmb", "cny", "usd", "24", "小时", "分钟", "单位", "阈值", "上限", "currency", "unit"]
        if unitKeys.contains(where: { lower.contains($0) }) { return .unitThreshold }
        let styleKeys = ["风格", "主题", "蓝图", "复古", "手账", "胶片", "茶室", "紧凑", "双列", "图表", "暗色", "深色", "layout", "theme", "dark", "compact"]
        if styleKeys.contains(where: { lower.contains($0) }) { return .styleLayout }
        return .favoriteInstruction
    }

    private var memoryEditorSheet: some View {
        NavigationStack {
            Form {
                Section(suggestionLanguage == .en ? "Tell Holm in plain language" : "用一句话告诉 Holm 你的偏好") {
                    TextField(
                        suggestionLanguage == .en
                            ? "e.g. Prefer Blueprint Arch style, CNY currency, compact layout"
                            : "例如：默认用建筑蓝图风格、金额用人民币元、界面尽量紧凑",
                        text: $memoryContentDraft,
                        axis: .vertical
                    )
                    .lineLimit(2 ... 5)
                    .onChange(of: memoryContentDraft) { _, newValue in
                        if editingMemory == nil {
                            memoryCategoryDraft = inferCategoryLocally(from: newValue)
                        }
                    }

                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 6) {
                            ForEach(memoryQuickPresets, id: \.label) { preset in
                                Button(preset.label) {
                                    memoryContentDraft = preset.content
                                    memoryCategoryDraft = preset.category
                                }
                                .buttonStyle(.bordered)
                                .controlSize(.mini)
                            }
                        }
                    }
                }

                Picker(suggestionLanguage == .en ? "Category" : "偏好分类", selection: $memoryCategoryDraft) {
                    Text(suggestionLanguage == .en ? "Style & Layout" : "审美与布局").tag(ShaperMemoryCategory.styleLayout)
                    Text(suggestionLanguage == .en ? "Units & Thresholds" : "单位与阈值").tag(ShaperMemoryCategory.unitThreshold)
                    Text(suggestionLanguage == .en ? "Favorite Instruction" : "常用指令收藏").tag(ShaperMemoryCategory.favoriteInstruction)
                }

                if let memoryErrorText {
                    Text(memoryErrorText)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }
            .formStyle(.grouped)
            #if os(iOS)
            .scrollDismissesKeyboard(.immediately)
            #endif
            .holmDismissKeyboardOnOutsideTap()
            .navigationTitle(
                editingMemory == nil
                    ? (suggestionLanguage == .en ? "New Preference" : "记住新偏好")
                    : (suggestionLanguage == .en ? "Edit Preference" : "编辑偏好")
            )
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(suggestionLanguage == .en ? "Cancel" : "取消") {
                        isMemoryEditorPresented = false
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(suggestionLanguage == .en ? "Save" : "保存") {
                        Task {
                            do {
                                let cleanContent = memoryContentDraft.trimmingCharacters(in: .whitespacesAndNewlines)
                                let resolvedSlug: String
                                if let existing = editingMemory?.keySlug, !existing.isEmpty {
                                    resolvedSlug = existing
                                } else {
                                    resolvedSlug = await coordinator.autoMemoryKeySlug(
                                        category: memoryCategoryDraft,
                                        content: cleanContent
                                    )
                                }
                                try await coordinator.upsertMemory(
                                    memoryId: editingMemory?.memoryId,
                                    category: memoryCategoryDraft,
                                    keySlug: resolvedSlug,
                                    content: cleanContent,
                                    enabled: editingMemory?.enabled ?? true
                                )
                                isMemoryEditorPresented = false
                            } catch {
                                memoryErrorText = error.localizedDescription
                            }
                        }
                    }
                    .disabled(memoryContentDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 400, minHeight: 300)
        #endif
    }

    @ViewBuilder
    private var initialInputSection: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            Text(islandId == nil ? "描述你想创造的新小岛" : "想怎么调整")
                .font(.subheadline.weight(.medium))

            ShaperMultilineEditor(
                text: promptBinding,
                placeholder: islandId == nil
                    ? HolmKitL10n.string(
                        "shaper.prompt.placeholder_new",
                        defaultValue: HolmKitL10n.pick(
                            en: "Describe the island you want to build…",
                            zhHans: "描述你想创建的小岛、字段与视图…"
                        )
                    )
                    : HolmKitL10n.string(
                        "shaper.prompt.placeholder_edit",
                        defaultValue: HolmKitL10n.pick(
                            en: "Describe the adjustment you want…",
                            zhHans: "描述你想调整的内容…"
                        )
                    ),
                minHeight: 96,
                maxHeight: 180,
                isEnabled: !coordinator.isRunning
            )
        }

        if islandId == nil {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: DesignTokens.Spacing.xs) {
                    ForEach(dimensionChips) { chip in
                        let selected = PromptSuggestionEngine.isChipSelected(chip, in: promptText)
                        Button {
                            promptText = PromptSuggestionEngine.toggleDimensionChip(
                                chip,
                                in: promptText,
                                language: suggestionLanguage
                            )
                        } label: {
                            Text(chip.label)
                                .font(.caption)
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .tint(selected ? .accentColor : .secondary)
                        .disabled(coordinator.isRunning)
                    }
                }
            }
        }

        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: DesignTokens.Spacing.xs) {
                ForEach(suggestions, id: \.self) { item in
                    Button(item) {
                        promptText = item
                    }
                    .font(.caption)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(coordinator.isRunning)
                }
            }
        }
    }

    private var headerBar: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Label(suggestionLanguage == .en ? "Shape" : "塑岛", systemImage: "sparkles")
                .font(.headline)
            Spacer(minLength: 4)
            if let onOpenHistoryRollback {
                Button(suggestionLanguage == .en ? "History" : "历史回滚") {
                    onOpenHistoryRollback()
                }
                .buttonStyle(.plain)
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
            }
            if onNewConversation != nil || agentController != nil {
                Button(suggestionLanguage == .en ? "New Chat" : "新对话") {
                    if let onNewConversation {
                        onNewConversation()
                    } else if let agentController {
                        Task { await agentController.startNewConversation(for: islandId) }
                    }
                }
                .buttonStyle(.plain)
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
            }
            if let onDismiss {
                Button {
                    onDismiss()
                } label: {
                    Image(systemName: "xmark")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(suggestionLanguage == .en ? "Close" : "关闭")
            }
        }
    }

    private func previewCardTint(_ state: AgentSandboxPreviewRenderState) -> Color {
        switch state {
        case .rendering: return .secondary
        case .failed: return .red
        case .ready: return .green
        }
    }

    @ViewBuilder
    private func agentSessionSection(_ controller: AgentTalkController) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            if let preview = controller.activePreviewProposal {
                let renderState = controller.activePreviewRenderState
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                    switch renderState {
                    case .rendering:
                        HStack(spacing: 6) {
                            ProgressView().controlSize(.small)
                            Text(suggestionLanguage == .en ? "Rendering preview…" : "正在渲染预览…")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.secondary)
                        }
                    case let .failed(message):
                        Label(
                            suggestionLanguage == .en ? "Preview failed to render" : "预览渲染失败",
                            systemImage: "exclamationmark.triangle.fill"
                        )
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.red)
                        Text(message)
                            .font(.caption)
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                        Text(
                            suggestionLanguage == .en
                                ? "This draft cannot be applied. Keep tweaking or discard it."
                                : "这份草稿无法应用，请继续微调或放弃。"
                        )
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                    case .ready:
                        Label(
                            suggestionLanguage == .en ? "Preview ready" : "实时预览已就绪",
                            systemImage: "checkmark.seal.fill"
                        )
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.green)
                    }

                    if !preview.summary.isEmpty {
                        Text(preview.summary)
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.primary)
                            .fixedSize(horizontal: false, vertical: true)
                    }

                    if !preview.changeLines.isEmpty {
                        VStack(alignment: .leading, spacing: 4) {
                            ForEach(Array(preview.changeLines.prefix(5).enumerated()), id: \.offset) { _, line in
                                HStack(alignment: .top, spacing: 6) {
                                    Image(systemName: "checkmark.circle.fill")
                                        .font(.caption2)
                                        .foregroundStyle(.green)
                                        .padding(.top, 2)
                                    Text(line)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .fixedSize(horizontal: false, vertical: true)
                                }
                            }
                        }
                        .padding(.top, 2)
                    }

                    if preview.preservedRecordCount > 0 {
                        HStack(spacing: 5) {
                            Image(systemName: "checkmark.shield.fill")
                                .font(.caption2)
                                .foregroundStyle(.green)
                            Text(
                                suggestionLanguage == .en
                                    ? "Existing \(preview.preservedRecordCount) records remain untouched"
                                    : "保留已有 \(preview.preservedRecordCount) 条记录，不受影响"
                            )
                            .font(.caption2.weight(.medium))
                            .foregroundStyle(.secondary)
                        }
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(Color.green.opacity(0.10), in: Capsule())
                        .padding(.top, 2)
                    }

                    HStack(spacing: DesignTokens.Spacing.xs) {
                        Button {
                            Task {
                                // Item102: agent sandbox proposals must confirm through
                                // the sandbox engine path only; the native Shaper apply
                                // closure belongs to the native coordinator card below.
                                await controller.applyActivePreview()
                            }
                        } label: {
                            if controller.isApplyingPreview {
                                ProgressView().controlSize(.small)
                                    .frame(maxWidth: .infinity)
                            } else {
                                Text(suggestionLanguage == .en ? "Apply" : "应用")
                                    .frame(maxWidth: .infinity)
                            }
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(!controller.canApplyActivePreview)

                        Button(suggestionLanguage == .en ? "Keep tweaking" : "继续微调") {
                            if controller.inputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                controller.inputText = suggestionLanguage == .en
                                    ? "Adjust the preview: "
                                    : "在当前预览基础上微调："
                            }
                        }
                        .buttonStyle(.bordered)
                        .disabled(controller.isApplyingPreview)

                        Button(suggestionLanguage == .en ? "Discard" : "放弃") {
                            controller.discardActivePreview()
                        }
                        .buttonStyle(.bordered)
                        .disabled(controller.isApplyingPreview)
                    }
                    .padding(.top, 2)
                }
                .padding(DesignTokens.Spacing.md)
                .background(
                    previewCardTint(renderState).opacity(0.08),
                    in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                        .strokeBorder(previewCardTint(renderState).opacity(0.28), lineWidth: 1)
                )
                .task(id: preview.previewId) {
                    // The canvas normally reports the render result; if it cannot (gated away),
                    // validate here so "Apply" is only ever enabled after a successful render.
                    await controller.validateActiveSandboxPreviewIfNeeded()
                }
            }

            if !controller.transcript.isEmpty {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                    ForEach(controller.transcript.suffix(12)) { bubble in
                        VStack(alignment: bubble.role == .user || bubble.role == .steering ? .trailing : .leading, spacing: 4) {
                            HStack {
                                if bubble.role == .user || bubble.role == .steering {
                                    Spacer(minLength: 24)
                                }
                                if !bubble.text.isEmpty {
                                    Text(bubble.text)
                                        .font(.caption)
                                        .foregroundStyle(bubble.role == .user || bubble.role == .steering ? .white : .primary)
                                        .padding(.horizontal, 10)
                                        .padding(.vertical, 6)
                                        .background(
                                            bubble.role == .user || bubble.role == .steering
                                                ? Color.accentColor
                                                : DesignTokens.cardBackground,
                                            in: RoundedRectangle(cornerRadius: 10)
                                        )
                                        .overlay(
                                            RoundedRectangle(cornerRadius: 10)
                                                .strokeBorder(
                                                    bubble.role == .user || bubble.role == .steering
                                                        ? Color.clear
                                                        : DesignTokens.subtleBorder,
                                                    lineWidth: 1
                                                )
                                        )
                                }
                                if bubble.role == .assistant || bubble.role == .notice {
                                    Spacer(minLength: 24)
                                }
                            }
                            if let wa = bubble.writeAction {
                                HStack(spacing: 6) {
                                    Text(wa.summaryLabel)
                                        .font(.caption2)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                    Spacer(minLength: 4)
                                    if controller.onNavigateToRecord != nil {
                                        Button(suggestionLanguage == .en ? "View" : "查看") {
                                            controller.viewWriteAction(wa)
                                        }
                                        .buttonStyle(.bordered)
                                        .controlSize(.mini)
                                    }
                                    if wa.isUndone {
                                        Text(suggestionLanguage == .en ? "Undone" : "已撤销")
                                            .font(.caption2)
                                            .foregroundStyle(.secondary)
                                    } else {
                                        Button(suggestionLanguage == .en ? "Undo" : "撤销") {
                                            Task { await controller.undoWriteAction(wa) }
                                        }
                                        .buttonStyle(.bordered)
                                        .controlSize(.mini)
                                    }
                                }
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: 8))
                                .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(DesignTokens.subtleBorder, lineWidth: 1))
                            }
                        }
                    }
                }
            } else if !controller.isRunning && controller.activePreviewProposal == nil {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: DesignTokens.Spacing.xs) {
                        ForEach(suggestions, id: \.self) { item in
                            Button(item) {
                                controller.submit(
                                    islandId: islandId,
                                    explicitPrompt: item,
                                    entryMode: shaperEntryMode
                                )
                            }
                            .font(.caption)
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                        }
                    }
                }
            }

        }
    }

    /// Pinned bottom input (outside the scroll area). See `body`.
    @ViewBuilder
    private func agentTalkBarSection(_ controller: AgentTalkController) -> some View {
        AgentTalkBarView(
            controller: controller,
            islandId: islandId,
            islandName: islandId.flatMap { id in store.islands.first(where: { $0.islandId == id })?.name },
            style: .compact,
            entryMode: shaperEntryMode
        )
    }

    @ViewBuilder
    private var actionControls: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            if coordinator.isRunning {
                Button(role: .destructive) {
                    Task {
                        await coordinator.discardOrCancel()
                    }
                } label: {
                    Label(
                        coordinator.canRestorePreviousPreview ? "取消追问" : "取消生成",
                        systemImage: "stop.circle"
                    )
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
            } else {
                Button {
                    applyError = nil
                    let trimmed = promptText.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmed.isEmpty else { return }
                    coordinator.startShaping(
                        islandId: islandId,
                        targetIrNodeId: targetIrNodeId,
                        instruction: trimmed
                    )
                } label: {
                    Label("生成实时预览", systemImage: "sparkles")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .disabled(
                    promptText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        || !canRunRealInference
                )
                #if os(macOS)
                .shaperCommandReturnShortcut(isEnabled: !isSelectionMode && !isShortcutSuppressed)
                #endif
            }
        }
    }

    @ViewBuilder
    private var phaseStatusView: some View {
        switch coordinator.phase {
        case .idle:
            EmptyView()

        case let .running(_, _, stageLabel):
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                ShaperStageProgressBar(currentStage: coordinator.currentStage)
                HStack(spacing: DesignTokens.Spacing.sm) {
                    ProgressView()
                        .controlSize(.small)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(stageLabel)
                            .font(.subheadline.weight(.medium))
                        Text("正在为你准备预览…")
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .padding(DesignTokens.Spacing.md)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))

        case let .preview(_, summary, changeItems, _):
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                HStack {
                    Label("沙箱预览就绪", systemImage: "checkmark.seal.fill")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.green)
                    Spacer()
                    if coordinator.refinementRound > 0 {
                        Text("第 \(coordinator.refinementRound + 1) 轮")
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Color.green.opacity(0.16), in: Capsule())
                            .foregroundStyle(.green)
                    }
                }

                Text(summary)
                    .font(.caption)
                    .foregroundStyle(.secondary)

                ForEach(changeItems) { item in
                    ChangeSummaryRow(item: item)
                }

                if !coordinator.instructionHistory.isEmpty {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("演进指令历史")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                        ForEach(Array(coordinator.instructionHistory.enumerated()), id: \.offset) { idx, inst in
                            Text("\(idx + 1). \(inst)")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .padding(.top, 2)
                }

                Divider()

                VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                    Text("继续追问微调（在当前预览上叠加）")
                        .font(.caption.weight(.semibold))

                    if let previewTargetId = coordinator.previewTargetIrNodeId {
                        HStack(spacing: DesignTokens.Spacing.xs) {
                            Image(systemName: "scope")
                                .font(.caption2)
                            Text(
                                coordinator.previewTargetDisplayLabel.map { "定向修改 · \($0) (\(previewTargetId))" }
                                    ?? "定向修改 · \(previewTargetId)"
                            )
                            .font(.caption2.weight(.medium))
                            .lineLimit(1)
                            Spacer(minLength: 4)
                            Button {
                                coordinator.clearPreviewTarget()
                            } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .font(.caption2)
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("清除定向目标")
                        }
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(Color.accentColor.opacity(0.12), in: Capsule())
                        .foregroundStyle(Color.accentColor)
                    }

                    ShaperMultilineEditor(
                        text: $followUpText,
                        placeholder: HolmKitL10n.string(
                            "shaper.refine_placeholder",
                            defaultValue: HolmKitL10n.pick(
                                en: "Ask for a follow-up tweak…",
                                zhHans: "输入继续微调的要求…"
                            )
                        ),
                        minHeight: 72,
                        maxHeight: 132,
                        isEnabled: true
                    )

                    if coordinator.isDemoMode {
                        Button("把近 7 日柱状图改成折线图") {
                            followUpText = "把近 7 日柱状图改成折线图"
                        }
                        .font(.caption)
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }

                    Button {
                        applyError = nil
                        let trimmed = followUpText.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !trimmed.isEmpty else { return }
                        let effectiveTarget = coordinator.previewTargetIrNodeId ?? targetIrNodeId
                        followUpText = ""
                        coordinator.refineShaping(
                            instruction: trimmed,
                            targetIrNodeId: effectiveTarget
                        )
                    } label: {
                        Label("追加微调", systemImage: "wand.and.stars")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)
                    .disabled(
                        followUpText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                            || !canRunRealInference
                    )
                    #if os(macOS)
                    .shaperCommandReturnShortcut(isEnabled: !isSelectionMode && !isShortcutSuppressed)
                    #endif
                }

                HStack(spacing: DesignTokens.Spacing.sm) {
                    Button {
                        Task {
                            do {
                                if let onApplyPreview {
                                    try await onApplyPreview()
                                } else {
                                    let rev = try await coordinator.applyPreview()
                                    await store.loadIslands(selectFirstIfNeeded: false)
                                    if islandId == nil {
                                        if let newIslandId = rev.islandId ?? store.islands.max(by: { $0.updatedAtMs < $1.updatedAtMs })?.islandId {
                                            await store.selectIsland(newIslandId)
                                        }
                                    } else {
                                        await store.reloadCurrentIsland()
                                    }
                                    coordinator.clearDraftText(for: targetScopeKey)
                                    store.showToast(ToastMessage(message: "已应用新版本 v\(rev.schemaRev)", tone: .positive))
                                    coordinator.resetToIdle()
                                    onDismiss?()
                                }
                            } catch {
                                applyError = error.localizedDescription
                            }
                        }
                    } label: {
                        Text("应用新版本")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)

                    Button("放弃") {
                        Task {
                            followUpText = ""
                            await coordinator.discardOrCancel()
                        }
                    }
                    .buttonStyle(.bordered)
                }
            }
            .padding(DesignTokens.Spacing.md)
            .background(Color.green.opacity(0.08), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                    .strokeBorder(Color.green.opacity(0.28), lineWidth: 1)
            )

        case let .unsupported(reason, alternatives):
            unsupportedBoundaryCard(reason: reason, alternatives: alternatives)

        case let .failed(message, diagnostics):
            friendlyFailureCard(message: message, diagnostics: diagnostics)

        case let .committed(rev):
            Label("已提交版本 v\(rev.schemaRev)", systemImage: "checkmark.circle.fill")
                .font(.caption)
                .foregroundStyle(.green)
        }
    }

    private func unsupportedBoundaryCard(
        reason: String,
        alternatives: [UnsupportedAlternative]
    ) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "info.circle.fill")
                    .font(.subheadline)
                    .foregroundStyle(Color.accentColor)
                VStack(alignment: .leading, spacing: 4) {
                    Text(
                        HolmKitL10n.string(
                            "shaper.boundary.title",
                            defaultValue: HolmKitL10n.pick(
                                en: "Not supported in this version",
                                zhHans: "当前版本暂不支持这项能力"
                            )
                        )
                    )
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)

                    Text(reason)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            if !alternatives.isEmpty {
                Text(
                    HolmKitL10n.string(
                        "shaper.boundary.alternatives_hint",
                        defaultValue: HolmKitL10n.pick(
                            en: "Try one of these local-first alternatives:",
                            zhHans: "可以试试以下本地可行替代方案："
                        )
                    )
                )
                .font(.caption2.weight(.medium))
                .foregroundStyle(.secondary)

                ShaperFlowChipsLayout(spacing: DesignTokens.Spacing.xs) {
                    ForEach(alternatives) { alt in
                        Button {
                            applyError = nil
                            isTechnicalDetailsExpanded = false
                            coordinator.applyUnsupportedAlternative(
                                alt,
                                scopeKey: targetScopeKey,
                                islandId: islandId,
                                targetIrNodeId: targetIrNodeId
                            )
                        } label: {
                            HStack(spacing: 4) {
                                Image(systemName: "sparkles")
                                    .font(.caption2)
                                Text(alt.label)
                                    .font(.caption.weight(.medium))
                                    .lineLimit(1)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(Color.accentColor.opacity(0.10), in: Capsule())
                            .overlay(
                                Capsule()
                                    .strokeBorder(Color.accentColor.opacity(0.24), lineWidth: 1)
                            )
                            .foregroundStyle(Color.accentColor)
                        }
                        .buttonStyle(.plain)
                        .help(alt.prompt)
                    }
                }
            }

            if coordinator.canRestorePreviousPreview {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    Button(
                        HolmKitL10n.string(
                            "shaper.action.back_previous",
                            defaultValue: HolmKitL10n.pick(
                                en: "Back to previous preview",
                                zhHans: "回到上一轮预览"
                            )
                        )
                    ) {
                        coordinator.restorePreviousPreview()
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)

                    Button(
                        HolmKitL10n.string(
                            "shaper.action.discard_all",
                            defaultValue: HolmKitL10n.pick(
                                en: "Discard preview",
                                zhHans: "放弃全部预览"
                            )
                        )
                    ) {
                        Task {
                            await coordinator.discardOrCancel()
                        }
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
                .padding(.top, 2)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private func friendlyFailureCard(
        message: String,
        diagnostics: [DiagnosticError]
    ) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "exclamationmark.circle.fill")
                    .font(.subheadline)
                    .foregroundStyle(DesignTokens.toneColor(.warning))
                VStack(alignment: .leading, spacing: 4) {
                    Text(
                        HolmKitL10n.string(
                            "shaper.failure.title",
                            defaultValue: HolmKitL10n.pick(
                                en: "Couldn't finish this update",
                                zhHans: "暂时没能完成这次生成"
                            )
                        )
                    )
                    .font(.subheadline.weight(.semibold))

                    Text(
                        HolmKitL10n.string(
                            "shaper.failure.body",
                            defaultValue: HolmKitL10n.pick(
                                en: "Your prompt draft is saved above. You can simplify the request and try again.",
                                zhHans: "你的输入草稿已保留在上方，可稍作简化后重试。"
                            )
                        )
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                }
            }

            HStack(spacing: DesignTokens.Spacing.sm) {
                if coordinator.canRestorePreviousPreview {
                    Button(
                        HolmKitL10n.string(
                            "shaper.action.back_previous",
                            defaultValue: HolmKitL10n.pick(
                                en: "Back to previous preview",
                                zhHans: "回到上一轮预览"
                            )
                        )
                    ) {
                        isTechnicalDetailsExpanded = false
                        coordinator.restorePreviousPreview()
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)

                    Button(
                        HolmKitL10n.string(
                            "shaper.action.discard_all",
                            defaultValue: HolmKitL10n.pick(
                                en: "Discard preview",
                                zhHans: "放弃全部预览"
                            )
                        )
                    ) {
                        Task {
                            isTechnicalDetailsExpanded = false
                            await coordinator.discardOrCancel()
                        }
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                } else if !promptText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && canRunRealInference {
                    Button(
                        HolmKitL10n.string(
                            "shaper.failure.retry",
                            defaultValue: HolmKitL10n.pick(
                                en: "Retry",
                                zhHans: "重试生成"
                            )
                        )
                    ) {
                        applyError = nil
                        isTechnicalDetailsExpanded = false
                        let trimmed = promptText.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !trimmed.isEmpty else { return }
                        coordinator.startShaping(
                            islandId: islandId,
                            targetIrNodeId: targetIrNodeId,
                            instruction: trimmed
                        )
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                }
            }

            DisclosureGroup(
                isExpanded: $isTechnicalDetailsExpanded
            ) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(message)
                        .font(.caption2.monospaced())
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                    ForEach(diagnostics) { diag in
                        Text("[\(diag.gate) · \(diag.errorCode)] \(diag.path): \(diag.message)")
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                }
                .padding(.top, 4)
                .frame(maxWidth: .infinity, alignment: .leading)
            } label: {
                Text(
                    HolmKitL10n.string(
                        "shaper.failure.technical_details",
                        defaultValue: HolmKitL10n.pick(
                            en: "Technical details",
                            zhHans: "查看技术详情"
                        )
                    )
                )
                .font(.caption2.weight(.medium))
                .foregroundStyle(.secondary)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.orange.opacity(0.07), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }
}

public struct ChangeSummaryRow: View {
    public let item: ChangeSummaryItem

    public init(item: ChangeSummaryItem) {
        self.item = item
    }

    private var badgeText: String {
        switch item.kind {
        case .added: return HolmKitL10n.pick(en: "Added", zhHans: "新增")
        case .modified: return HolmKitL10n.pick(en: "Updated", zhHans: "修改")
        case .removed: return HolmKitL10n.pick(en: "Removed", zhHans: "移除")
        case .schemaChanged: return HolmKitL10n.pick(en: "Fields", zhHans: "结构")
        }
    }

    private var badgeColor: Color {
        switch item.kind {
        case .added: return .green
        case .modified: return DesignTokens.Brand.pineAccent
        case .removed: return .red
        case .schemaChanged: return .orange
        }
    }

    public var body: some View {
        HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
            Text(badgeText)
                .font(.caption2.weight(.semibold))
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(badgeColor.opacity(0.16), in: Capsule())
                .foregroundStyle(badgeColor)

            VStack(alignment: .leading, spacing: 2) {
                Text(item.title)
                    .font(.caption.weight(.medium))
                Text(item.detail)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
        }
    }
}

#if os(macOS)
import AppKit

/// Scroll view wrapper that prevents an enclosing SwiftUI `ScrollView` from stealing wheel /
/// trackpad gestures while the inner multiline text editor has vertical overflow.
final class ShaperInputScrollView: NSScrollView {
    override func scrollWheel(with event: NSEvent) {
        guard let documentView else {
            super.scrollWheel(with: event)
            return
        }
        let maxOffsetY = max(0, documentView.frame.height - contentView.bounds.height)
        guard maxOffsetY > 0.5 else {
            super.scrollWheel(with: event)
            return
        }
        let deltaY = event.scrollingDeltaY
        let currentY = contentView.bounds.origin.y
        let atTop = currentY <= 0.5
        let atBottom = currentY >= maxOffsetY - 0.5

        if abs(deltaY) > 0 && ((deltaY > 0 && atTop) || (deltaY < 0 && atBottom)) {
            super.scrollWheel(with: event)
            return
        }
        // Consume vertical scroll locally inside the text view.
        let step = event.hasPreciseScrollingDeltas ? -deltaY : -deltaY * 14
        let nextY = min(max(currentY + step, 0), maxOffsetY)
        contentView.scroll(to: NSPoint(x: 0, y: nextY))
        reflectScrolledClipView(contentView)
    }
}

private struct MacShaperTextView: NSViewRepresentable {
    @Binding var text: String
    let isEnabled: Bool

    final class Coordinator: NSObject, NSTextViewDelegate {
        var parent: MacShaperTextView
        var isUpdatingFromSwiftUI = false

        init(_ parent: MacShaperTextView) {
            self.parent = parent
        }

        func textDidChange(_ notification: Notification) {
            guard !isUpdatingFromSwiftUI,
                  let textView = notification.object as? NSTextView else {
                return
            }
            parent.text = textView.string
        }
    }

    func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    func makeNSView(context: Context) -> ShaperInputScrollView {
        let scrollView = ShaperInputScrollView()
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.scrollerStyle = .overlay

        let textView = NSTextView()
        textView.delegate = context.coordinator
        textView.isRichText = false
        textView.isEditable = isEnabled
        textView.isSelectable = true
        textView.allowsUndo = true
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.drawsBackground = false
        textView.font = .preferredFont(forTextStyle: .body)
        textView.textColor = .labelColor
        textView.textContainerInset = NSSize(width: 4, height: 6)
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.minSize = NSSize(width: 0, height: 0)
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.textContainer?.widthTracksTextView = true
        textView.textContainer?.containerSize = NSSize(
            width: scrollView.contentSize.width,
            height: CGFloat.greatestFiniteMagnitude
        )
        textView.string = text

        scrollView.documentView = textView
        return scrollView
    }

    func updateNSView(_ scrollView: ShaperInputScrollView, context: Context) {
        context.coordinator.parent = self
        guard let textView = scrollView.documentView as? NSTextView else { return }
        if textView.isEditable != isEnabled {
            textView.isEditable = isEnabled
        }
        if textView.string != text {
            context.coordinator.isUpdatingFromSwiftUI = true
            let selected = textView.selectedRanges
            textView.string = text
            let maxLen = (text as NSString).length
            let clamped = selected.map { value -> NSValue in
                let range = value.rangeValue
                let loc = min(range.location, maxLen)
                let len = min(range.length, maxLen - loc)
                return NSValue(range: NSRange(location: loc, length: len))
            }
            if !clamped.isEmpty {
                textView.selectedRanges = clamped
            }
            context.coordinator.isUpdatingFromSwiftUI = false
        }
    }
}
#endif

/// Bounded, smoothly vertically scrollable multiline prompt editor with placeholder overlay.
/// Uses an AppKit `NSScrollView` + `NSTextView` on macOS so long prompts scroll cleanly inside
/// an enclosing SwiftUI `ScrollView` without clipping or losing trackpad/wheel events.
struct ShaperMultilineEditor: View {
    @Binding var text: String
    let placeholder: String
    let minHeight: CGFloat
    let maxHeight: CGFloat
    let isEnabled: Bool

    var body: some View {
        ZStack(alignment: .topLeading) {
            #if os(macOS)
            MacShaperTextView(text: $text, isEnabled: isEnabled)
                .frame(minHeight: minHeight, maxHeight: maxHeight)
            #else
            TextEditor(text: $text)
                .font(.body)
                .scrollContentBackground(.hidden)
                .frame(minHeight: minHeight, maxHeight: maxHeight)
                .padding(.horizontal, 4)
                .padding(.vertical, 2)
                .disabled(!isEnabled)
            #endif

            if text.isEmpty {
                Text(placeholder)
                    .font(.body)
                    .foregroundStyle(.tertiary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 8)
                    .allowsHitTesting(false)
            }
        }
        .opacity(isEnabled ? 1.0 : 0.65)
        .background(DesignTokens.surfaceBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }
}

/// Simple wrapping horizontal layout for 1–3 clickable alternative capsule buttons.
private struct ShaperFlowChipsLayout: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxWidth = proposal.width ?? .greatestFiniteMagnitude
        var currentX: CGFloat = 0
        var currentY: CGFloat = 0
        var lineHeight: CGFloat = 0
        var usedWidth: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if currentX > 0 && currentX + size.width > maxWidth {
                currentX = 0
                currentY += lineHeight + spacing
                lineHeight = 0
            }
            currentX += size.width + (currentX > 0 ? spacing : 0)
            usedWidth = max(usedWidth, currentX)
            lineHeight = max(lineHeight, size.height)
        }
        return CGSize(width: usedWidth, height: currentY + lineHeight)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var currentX = bounds.minX
        var currentY = bounds.minY
        var lineHeight: CGFloat = 0

        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if currentX > bounds.minX && currentX + size.width > bounds.maxX {
                currentX = bounds.minX
                currentY += lineHeight + spacing
                lineHeight = 0
            }
            subview.place(
                at: CGPoint(x: currentX, y: currentY),
                proposal: ProposedViewSize(size)
            )
            currentX += size.width + spacing
            lineHeight = max(lineHeight, size.height)
        }
    }
}

/// Scope capsule for the Shaper panel: create-island / whole-island / point-to-edit target.
///
/// The label is strictly single-line and the capsule keeps its intrinsic width: it must never be
/// compressed into per-character vertical wrapping when the inspector is narrow (regression at
/// the 300pt macOS inspector width with a long model name).
struct ShaperScopeBadge: View {
    let islandId: String?
    let targetIrNodeId: String?
    let targetDisplayLabel: String?

    var body: some View {
        HStack(spacing: DesignTokens.Spacing.xs) {
            Image(systemName: islandId == nil ? "plus.app.fill" : (targetIrNodeId == nil ? "wand.and.stars" : "scope"))
                .font(.caption)
            if islandId == nil {
                Text("新建小岛")
            } else if targetIrNodeId != nil {
                if let targetDisplayLabel, !targetDisplayLabel.isEmpty {
                    Text("局部调整 · \(targetDisplayLabel)")
                } else {
                    Text("局部调整")
                }
            } else {
                Text("整岛调整")
            }
        }
        .font(.caption.weight(.medium))
        .lineLimit(1)
        .truncationMode(.tail)
        // Horizontal fixed size protects the badge from compression; the vertical axis stays
        // flexible so the capsule keeps its natural single-line height.
        .fixedSize(horizontal: true, vertical: false)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(DesignTokens.Brand.pineAccent.opacity(0.12), in: Capsule())
        .foregroundStyle(DesignTokens.Brand.pineAccent)
        .accessibilityIdentifier("shaper.scopeBadge")
    }
}

/// Adaptive row holding the scope badge, model quick switcher and reasoning-depth pill.
///
/// Wide layouts keep everything on one line. When the intrinsic one-line arrangement does not fit
/// (e.g. the 300pt macOS inspector with "DeepSeek V4.1 Flash 1214" plus the depth pill), the row
/// switches to a two-line arrangement: badge on its own line, model switcher + depth pill below.
/// The model switcher is allowed to tail-truncate only in the stacked layout so it can never
/// squeeze the badge or the depth pill.
struct ShaperScopeControlRow<Badge: View>: View {
    let badge: Badge
    let modelHub: ModelHubStore?
    let reasoningAccessory: AnyView?
    let onOpenModelSettings: (() -> Void)?

    var body: some View {
        ViewThatFits(in: .horizontal) {
            wideLayout
            compactLayout
        }
        .accessibilityIdentifier("shaper.scopeControlRow")
    }

    @ViewBuilder
    private func modelSwitcher(compactTruncates: Bool) -> some View {
        if let modelHub {
            ModelQuickSwitcher(
                store: modelHub,
                compact: true,
                allowsTitleTruncation: compactTruncates
            ) {
                onOpenModelSettings?()
            }
            .accessibilityIdentifier("shaper.modelSwitcher")
        }
    }

    private var wideLayout: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            badge
            Spacer(minLength: DesignTokens.Spacing.xs)
            modelSwitcher(compactTruncates: false)
            if let reasoningAccessory {
                reasoningAccessory.accessibilityIdentifier("shaper.reasoningPill")
            }
        }
    }

    private var compactLayout: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            badge
            HStack(spacing: DesignTokens.Spacing.sm) {
                modelSwitcher(compactTruncates: true)
                if let reasoningAccessory {
                    reasoningAccessory.accessibilityIdentifier("shaper.reasoningPill")
                }
                Spacer(minLength: 0)
            }
        }
    }
}

#if os(macOS)
private extension View {
    @ViewBuilder
    func shaperCommandReturnShortcut(isEnabled: Bool) -> some View {
        if isEnabled {
            self.keyboardShortcut(.return, modifiers: .command)
        } else {
            self
        }
    }
}
#endif
