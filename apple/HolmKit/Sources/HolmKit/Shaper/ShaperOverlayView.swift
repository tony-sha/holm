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
    /// Human-readable name of the Point-to-Edit target (scope badge only).
    public let targetDisplayLabel: String?
    /// While Point-to-Edit selection is active the panel's `⌘↵` binding is released so the breadcrumb's
    /// `⌘⇧↵` ("AI 修改") is the only handler.
    public let isSelectionMode: Bool
    public let onOpenModelSettings: (() -> Void)?
    public let onStartDemo: (() -> Void)?
    public let onDismiss: (() -> Void)?
    public let isShortcutSuppressed: Bool

    @State private var followUpText: String = ""
    @State private var applyError: String?
    @State private var isMemoryEditorPresented: Bool = false
    @State private var editingMemory: ShaperMemoryItem?
    @State private var memorySlugDraft: String = ""
    @State private var memoryContentDraft: String = ""
    @State private var memoryCategoryDraft: ShaperMemoryCategory = .styleLayout
    @State private var memoryErrorText: String?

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
        targetDisplayLabel: String? = nil,
        isSelectionMode: Bool = false,
        isShortcutSuppressed: Bool = false,
        onOpenModelSettings: (() -> Void)? = nil,
        onStartDemo: (() -> Void)? = nil,
        onDismiss: (() -> Void)? = nil
    ) {
        self.coordinator = coordinator
        self.store = store
        self.modelHub = modelHub
        self.islandId = islandId
        self.targetIrNodeId = targetIrNodeId
        self.initialPrompt = initialPrompt
        self.targetDisplayLabel = targetDisplayLabel
        self.isSelectionMode = isSelectionMode
        self.isShortcutSuppressed = isShortcutSuppressed
        self.onOpenModelSettings = onOpenModelSettings
        self.onStartDemo = onStartDemo
        self.onDismiss = onDismiss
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
                    "Build a reading log island tracking title, pages, and rating",
                    "Create a sleep tracker island for daily duration and quality",
                    "Build a subscription tracker island for monthly fixed costs",
                ]
                : [
                    "做一个读书笔记岛，记录书名、页数和评分",
                    "创建一个睡眠追踪岛，统计每日入睡时长",
                    "建一个订阅管理岛，追踪月度固定开销",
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
        "\(islandId ?? "__create__")#\(targetIrNodeId ?? "__root__")"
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
        ScrollView {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
                headerBar

                HStack(spacing: DesignTokens.Spacing.sm) {
                    scopeBadge
                    Spacer(minLength: 4)
                    if let modelHub {
                        ModelQuickSwitcher(store: modelHub, compact: true) {
                            onOpenModelSettings?()
                        }
                    }
                }

                // Design v2 §8.2: compact secondary row so scopeBadge + ModelQuickSwitcher never crowd 300-340pt inspector.
                MemoryStatusCapsule(
                    memories: coordinator.memories,
                    injectMemoriesForRequest: coordinator.injectMemoriesForNextRequest,
                    language: suggestionLanguage,
                    onToggleInjectForRequest: { enabled in
                        coordinator.injectMemoriesForNextRequest = enabled
                    },
                    onToggleMemoryEnabled: { id, enabled in
                        Task { await coordinator.toggleMemoryEnabled(memoryId: id, enabled: enabled) }
                    },
                    onDeleteMemory: { id in
                        Task { await coordinator.deleteMemory(memoryId: id) }
                    },
                    onEditMemory: { item in
                        editingMemory = item
                        memoryCategoryDraft = item.category
                        memorySlugDraft = item.keySlug
                        memoryContentDraft = item.content
                        memoryErrorText = nil
                        isMemoryEditorPresented = true
                    },
                    onAddMemory: {
                        editingMemory = nil
                        memoryCategoryDraft = .styleLayout
                        memorySlugDraft = ""
                        memoryContentDraft = ""
                        memoryErrorText = nil
                        isMemoryEditorPresented = true
                    }
                )

                if !hasSelectedModel {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Image(systemName: "exclamationmark.circle.fill")
                            .foregroundStyle(DesignTokens.toneColor(.warning))
                        Text("尚未选择模型。真实 Shaper 推理需先选择模型，免 Key 演示不受影响。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Spacer(minLength: 4)
                        if let onOpenModelSettings {
                            Button("选择模型") {
                                onOpenModelSettings()
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                        }
                    }
                    .padding(DesignTokens.Spacing.sm)
                    .background(
                        Color.orange.opacity(0.10),
                        in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                    )
                }

                if !coordinator.isPreviewReady {
                    initialInputSection
                    actionControls
                }

                if !coordinator.isRunning && !coordinator.isPreviewReady, let onStartDemo {
                    Button {
                        applyError = nil
                        onStartDemo()
                    } label: {
                        Label("试玩 AI 塑形演示（免 Key）", systemImage: "play.circle")
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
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
        .task(id: targetScopeKey) {
            applyError = nil
            await coordinator.refreshMemories()
            if let islandId {
                await coordinator.loadSuggestionContext(for: islandId)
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

    private var memoryEditorSheet: some View {
        NavigationStack {
            Form {
                Picker(suggestionLanguage == .en ? "Category" : "偏好分类", selection: $memoryCategoryDraft) {
                    Text(suggestionLanguage == .en ? "Style & Layout" : "风格与布局").tag(ShaperMemoryCategory.styleLayout)
                    Text(suggestionLanguage == .en ? "Units & Thresholds" : "单位与阈值").tag(ShaperMemoryCategory.unitThreshold)
                    Text(suggestionLanguage == .en ? "Favorite Instruction" : "常用指令").tag(ShaperMemoryCategory.favoriteInstruction)
                }
                TextField(suggestionLanguage == .en ? "Key slug (e.g. compact_grid)" : "标识（如 compact_grid）", text: $memorySlugDraft)
                TextField(suggestionLanguage == .en ? "Preference content" : "偏好内容（如默认使用紧凑双列网格）", text: $memoryContentDraft, axis: .vertical)
                    .lineLimit(2 ... 5)
                if let memoryErrorText {
                    Text(memoryErrorText)
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }
            .formStyle(.grouped)
            .navigationTitle(
                editingMemory == nil
                    ? (suggestionLanguage == .en ? "New Preference" : "新增偏好记忆")
                    : (suggestionLanguage == .en ? "Edit Preference" : "编辑偏好记忆")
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
                                try await coordinator.upsertMemory(
                                    memoryId: editingMemory?.memoryId,
                                    category: memoryCategoryDraft,
                                    keySlug: memorySlugDraft,
                                    content: memoryContentDraft,
                                    enabled: editingMemory?.enabled ?? true
                                )
                                isMemoryEditorPresented = false
                            } catch {
                                memoryErrorText = error.localizedDescription
                            }
                        }
                    }
                    .disabled(
                        memorySlugDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                            || memoryContentDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    )
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 380, minHeight: 280)
        #endif
    }

    @ViewBuilder
    private var initialInputSection: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            Text(islandId == nil ? "描述你想创造的新小岛" : "告诉 Shaper 如何调整")
                .font(.subheadline.weight(.medium))

            TextEditor(text: promptBinding)
                .font(.body)
                .frame(minHeight: 84, maxHeight: 130)
                .padding(DesignTokens.Spacing.xs)
                .background(DesignTokens.surfaceBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                        .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                )
                .disabled(coordinator.isRunning)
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
        HStack {
            Label("Holm Shaper", systemImage: "sparkles")
                .font(.headline)
            Spacer()
            if let onDismiss {
                Button("关闭") {
                    onDismiss()
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
            }
        }
    }

    private var scopeBadge: some View {
        HStack(spacing: DesignTokens.Spacing.xs) {
            Image(systemName: islandId == nil ? "plus.app.fill" : (targetIrNodeId == nil ? "wand.and.stars" : "scope"))
                .font(.caption)
            if islandId == nil {
                Text("新建小岛 (L3)")
            } else if let targetIrNodeId {
                if let targetDisplayLabel, !targetDisplayLabel.isEmpty {
                    Text("局部定向修改 · \(targetDisplayLabel) (\(targetIrNodeId))")
                } else {
                    Text("局部定向修改 · \(targetIrNodeId)")
                }
            } else {
                Text("全岛结构演进")
            }
        }
        .font(.caption.weight(.medium))
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(Color.accentColor.opacity(0.12), in: Capsule())
        .foregroundStyle(Color.accentColor)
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
                    Label("生成 Ghost 预览", systemImage: "sparkles")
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

        case let .running(_, attempt, stageLabel):
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                ShaperStageProgressBar(currentStage: coordinator.currentStage)
                HStack(spacing: DesignTokens.Spacing.sm) {
                    ProgressView()
                        .controlSize(.small)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(stageLabel)
                            .font(.subheadline.weight(.medium))
                        Text("第 \(attempt)/6 轮 · 脱敏上下文与四道校验闸门保护中")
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

                    TextEditor(text: $followUpText)
                        .font(.body)
                        .frame(minHeight: 62, maxHeight: 96)
                        .padding(DesignTokens.Spacing.xs)
                        .background(DesignTokens.surfaceBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
                        .overlay(
                            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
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
                                let rev = try await coordinator.applyPreview()
                                await store.loadIslands(selectFirstIfNeeded: false)
                                if islandId == nil {
                                    // Newly created island: select the created island returned by commitShape
                                    if let newIslandId = rev.islandId ?? store.islands.max(by: { $0.updatedAtMs < $1.updatedAtMs })?.islandId {
                                        await store.selectIsland(newIslandId)
                                    }
                                } else {
                                    await store.reloadCurrentIsland()
                                }
                                store.activeToast = ToastMessage(message: "已应用新版本 v\(rev.schemaRev)", tone: .positive)
                                coordinator.resetToIdle()
                                onDismiss?()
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

        case let .failed(message, diagnostics):
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                Label("校验未通过", systemImage: "exclamationmark.triangle.fill")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.red)
                Text(message)
                    .font(.caption)
                ForEach(diagnostics) { diag in
                    Text("[\(diag.gate) · \(diag.errorCode)] \(diag.path): \(diag.message)")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }

                if coordinator.canRestorePreviousPreview {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Button("回到上一轮预览") {
                            coordinator.restorePreviousPreview()
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)

                        Button("放弃全部预览") {
                            Task {
                                await coordinator.discardOrCancel()
                            }
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                    }
                    .padding(.top, DesignTokens.Spacing.xs)
                }
            }
            .padding(DesignTokens.Spacing.md)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.red.opacity(0.08), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))

        case let .committed(rev):
            Label("已提交版本 v\(rev.schemaRev)", systemImage: "checkmark.circle.fill")
                .font(.caption)
                .foregroundStyle(.green)
        }
    }
}

public struct ChangeSummaryRow: View {
    public let item: ChangeSummaryItem

    public init(item: ChangeSummaryItem) {
        self.item = item
    }

    private var badgeText: String {
        switch item.kind {
        case .added: return "新增"
        case .modified: return "修改"
        case .removed: return "移除"
        case .schemaChanged: return "Schema"
        }
    }

    private var badgeColor: Color {
        switch item.kind {
        case .added: return .green
        case .modified: return .blue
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
