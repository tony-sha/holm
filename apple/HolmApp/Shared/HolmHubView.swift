import HolmKit
import SwiftUI

/// Shared island hub listing installed starter islands and custom AI-created islands.
public struct HolmHubListView: View {
    @Bindable public var appModel: HolmAppModel
    public let isTodaySpaceActive: Bool
    public let isRecentDecisionsActive: Bool
    public let unreadBriefingCount: Int
    public let recentDecisionsCount: Int
    public let onOpenTodaySpace: (() -> Void)?
    public let onOpenRecentDecisions: (() -> Void)?
    public let onOpenRoutineInbox: (() -> Void)?
    public let onSelectIsland: ((String) -> Void)?
    /// Invoked when a sidebar navigation (island / draft / new island) must leave
    /// Today Space so the newly selected target owns the detail canvas.
    public let onLeaveTodaySpace: (() -> Void)?

    public init(
        appModel: HolmAppModel,
        isTodaySpaceActive: Bool = false,
        isRecentDecisionsActive: Bool = false,
        unreadBriefingCount: Int = 0,
        recentDecisionsCount: Int = 0,
        onOpenTodaySpace: (() -> Void)? = nil,
        onOpenRecentDecisions: (() -> Void)? = nil,
        onOpenRoutineInbox: (() -> Void)? = nil,
        onSelectIsland: ((String) -> Void)? = nil,
        onLeaveTodaySpace: (() -> Void)? = nil
    ) {
        self.appModel = appModel
        self.isTodaySpaceActive = isTodaySpaceActive
        self.isRecentDecisionsActive = isRecentDecisionsActive
        self.unreadBriefingCount = unreadBriefingCount
        self.recentDecisionsCount = recentDecisionsCount
        self.onOpenTodaySpace = onOpenTodaySpace
        self.onOpenRecentDecisions = onOpenRecentDecisions
        self.onOpenRoutineInbox = onOpenRoutineInbox
        self.onSelectIsland = onSelectIsland
        self.onLeaveTodaySpace = onLeaveTodaySpace
    }

    private var isEnglish: Bool {
        appModel.appLanguage.isEnglish()
    }

    public var body: some View {
        #if os(iOS)
        List {
            if onOpenTodaySpace != nil || onOpenRecentDecisions != nil || onOpenRoutineInbox != nil {
                overviewSection
                    .accessibilitySortPriority(40)
            }
            islandsSection(interactiveLinks: true)
                .accessibilitySortPriority(30)
            actionsSection
                .accessibilitySortPriority(20)
        }
        .navigationTitle(isEnglish ? "Holm Islands" : "Holm 群岛")
        #else
        List(selection: macOSSidebarSelection) {
            if onOpenTodaySpace != nil || onOpenRecentDecisions != nil || onOpenRoutineInbox != nil {
                overviewSection
                    .accessibilitySortPriority(40)
            }
            islandsSection(interactiveLinks: false)
                .accessibilitySortPriority(30)
            macOSSidebarActionsSection
                .accessibilitySortPriority(20)
        }
        .navigationTitle(isEnglish ? "Holm Islands" : "Holm 群岛")
        #endif
    }

    @ViewBuilder
    private var overviewSection: some View {
        Section {
            if let onOpenTodaySpace {
                Button {
                    onOpenTodaySpace()
                } label: {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Image(systemName: "square.grid.2x2.fill")
                            .font(.body)
                            .foregroundStyle(isTodaySpaceActive ? DesignTokens.Brand.pineAccent : Color.secondary)
                            .frame(width: 24, height: 24)
                        Text(isEnglish ? "Today" : "今天")
                            .font(.body.weight(isTodaySpaceActive ? .semibold : .regular))
                            .foregroundStyle(isTodaySpaceActive ? DesignTokens.Brand.pineAccent : Color.primary)
                        Spacer(minLength: 4)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                #if os(macOS)
                .selectionDisabled(true)
                #endif
                .accessibilityElement(children: .combine)
                .accessibilityLabel(isEnglish ? "Today Space" : "今天，今日空间")
                .accessibilityValue(isTodaySpaceActive ? (isEnglish ? "Active" : "当前视图") : "")
                .accessibilityHint(isEnglish ? "Shows live overview across your islands" : "打开今日空间总览")
                .accessibilityAddTraits(isTodaySpaceActive ? [.isSelected] : [])
            }

            if let onOpenRecentDecisions {
                Button {
                    onOpenRecentDecisions()
                } label: {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Image(systemName: "clock.badge.checkmark")
                            .font(.body)
                            .foregroundStyle(isRecentDecisionsActive ? DesignTokens.Brand.pineAccent : Color.secondary)
                            .frame(width: 24, height: 24)
                        Text(isEnglish ? "Recent Decisions" : "最近决策")
                            .font(.body.weight(isRecentDecisionsActive ? .semibold : .regular))
                            .foregroundStyle(isRecentDecisionsActive ? DesignTokens.Brand.pineAccent : Color.primary)
                        Spacer(minLength: 4)
                        if recentDecisionsCount > 0 {
                            Text("\(recentDecisionsCount)")
                                .font(.caption2.weight(.bold).monospacedDigit())
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(DesignTokens.Brand.pineMist, in: Capsule())
                                .foregroundStyle(DesignTokens.Brand.pineAccent)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                #if os(macOS)
                .selectionDisabled(true)
                #endif
                .accessibilityElement(children: .combine)
                .accessibilityLabel(isEnglish ? "Recent Decisions" : "最近决策")
                .accessibilityValue(isRecentDecisionsActive ? (isEnglish ? "Active" : "当前视图") : "")
                .accessibilityAddTraits(isRecentDecisionsActive ? [.isSelected] : [])
            }

            if let onOpenRoutineInbox {
                Button {
                    onOpenRoutineInbox()
                } label: {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Image(systemName: "repeat.circle")
                            .font(.body)
                            .foregroundStyle(unreadBriefingCount > 0 ? Color.accentColor : Color.secondary)
                            .frame(width: 24, height: 24)
                        Text(isEnglish ? "Routines" : "自动任务")
                            .font(.body)
                            .foregroundStyle(.primary)
                        Spacer(minLength: 4)
                        if unreadBriefingCount > 0 {
                            Text("\(unreadBriefingCount)")
                                .font(.caption2.weight(.bold).monospacedDigit())
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(Color.accentColor, in: Capsule())
                                .foregroundStyle(.white)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                #if os(macOS)
                .selectionDisabled(true)
                #endif
                .accessibilityElement(children: .combine)
                .accessibilityLabel(isEnglish ? "Routines" : "自动任务")
                .accessibilityValue(
                    unreadBriefingCount > 0
                        ? (isEnglish ? "\(unreadBriefingCount) unread" : "\(unreadBriefingCount) 条待看")
                        : (isEnglish ? "All caught up" : "暂无新动态")
                )
                .accessibilityHint(isEnglish ? "Opens local routines and follow-ups" : "打开本地自动任务与约定回访")
            }
        }
    }

    #if os(macOS)
    // Internal (not private) so the Today-space "click the current island to
    // return" regression test can drive the exact List selection binding.
    var macOSSidebarSelection: Binding<HolmSidebarSelection?> {
        Binding(
            get: { (isTodaySpaceActive || isRecentDecisionsActive) ? nil : appModel.sidebarSelection },
            set: { selection in
                guard let selection else { return }
                // While Today Space is active the getter reports `nil` even though
                // the model still keeps the island captured on entry as current.
                // Clicking that same island is an explicit "return to this island"
                // action, so the equal-selection short-circuit must not swallow it.
                if !isTodaySpaceActive && !isRecentDecisionsActive && selection == appModel.sidebarSelection { return }
                switch selection {
                case let .island(islandId):
                    Task {
                        await appModel.selectIsland(islandId)
                        onSelectIsland?(islandId)
                    }
                case let .newIslandDraft(draftId):
                    Task {
                        await appModel.selectNewIslandDraft(draftId)
                        leaveTodaySpaceIfNeeded()
                    }
                case .newIsland:
                    Task {
                        await appModel.openShaperForNewIsland()
                        leaveTodaySpaceIfNeeded()
                    }
                }
            }
        )
    }
    #endif

    /// Sidebar navigation that swaps the detail target must dismiss Today Space;
    /// otherwise the Today overview keeps occupying the main canvas.
    private func leaveTodaySpaceIfNeeded() {
        if isTodaySpaceActive { onLeaveTodaySpace?() }
    }

    /// Shared action for the "New Island" sidebar button on every platform.
    /// Internal so the Today-space exit regression test can drive it directly.
    func startNewIslandFromSidebar() async {
        await appModel.openShaperForNewIsland()
        leaveTodaySpaceIfNeeded()
    }

    @ViewBuilder
    private func islandsSection(interactiveLinks: Bool) -> some View {
        Section(isEnglish ? "My Islands" : "我的小岛") {
            #if os(iOS)
            if appModel.store.islands.isEmpty && !appModel.store.isLoading {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                    Text(isEnglish ? "No Islands Yet" : "还没有小岛")
                        .font(.subheadline.weight(.semibold))
                        .accessibilityAddTraits(.isHeader)
                    Text(
                        isEnglish
                            ? "Create your own space with a sentence, or restore the starter islands."
                            : "说一句话新建一座专属小岛，或恢复初始小岛。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Button {
                            Task { await appModel.openShaperForNewIsland() }
                        } label: {
                            Label(isEnglish ? "New Island" : "新建小岛", systemImage: "sparkles")
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)

                        Button(isEnglish ? "Restore Starter Islands" : "恢复初始小岛") {
                            Task { await appModel.restoreBuiltInSeeds() }
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                        .disabled(appModel.isRestoringSeeds)
                    }
                }
                .padding(.vertical, 6)
            }
            #endif
            ForEach(appModel.store.islands) { island in
                let displayIsland = SeedLocalizationOverlay.localizedSummary(
                    island,
                    language: appModel.appLanguage
                )
                if interactiveLinks {
                    NavigationLink(value: displayIsland.islandId) {
                        islandRowContent(displayIsland)
                    }
                    .contextMenu {
                        islandContextMenuItems(for: island)
                    }
                    #if os(iOS)
                    .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                        Button(role: .destructive) {
                            appModel.requestDeleteIsland(island)
                        } label: {
                            Label(isEnglish ? "Delete" : "删除", systemImage: "trash")
                        }
                    }
                    #endif
                } else {
                    islandRowContent(displayIsland)
                        .tag(HolmSidebarSelection.island(displayIsland.islandId))
                        .contextMenu {
                            islandContextMenuItems(for: island)
                        }
                }
            }
            .onMove { source, destination in
                Task {
                    await appModel.moveIslands(fromOffsets: source, toOffset: destination)
                }
            }
        }
    }

    private var actionsSection: some View {
        Section(isEnglish ? "Create & Manage" : "创造与维护") {
            ForEach(appModel.newIslandDrafts) { draft in
                let status = appModel.shaperStatus(for: .newIsland(draft.id))
                HStack(spacing: DesignTokens.Spacing.sm) {
                    Button {
                        Task { await appModel.selectNewIslandDraft(draft.id) }
                    } label: {
                        HStack(spacing: DesignTokens.Spacing.sm) {
                            Image(systemName: "sparkles")
                                .foregroundStyle(Color.accentColor)
                            Text(appModel.title(for: draft))
                                .lineLimit(1)
                            Spacer(minLength: 4)
                            sidebarStatusIndicator(
                                status: status,
                                isNewIsland: true
                            )
                        }
                    }
                    .buttonStyle(.plain)

                    if !appModel.isDraftBlank(draft.id) || appModel.newIslandDrafts.count > 1 {
                        Button {
                            Task { await appModel.discardNewIslandDraft(draft.id) }
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .foregroundStyle(.tertiary)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(isEnglish ? "Close Draft" : "关闭草稿")
                    }
                }
            }

            Button {
                Task { await startNewIslandFromSidebar() }
            } label: {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    Label(isEnglish ? "New Island (AI)" : "新建小岛 (AI)", systemImage: "plus.circle")
                    Spacer(minLength: 4)
                    if appModel.newIslandDrafts.isEmpty {
                        EmptyView()
                    } else if appModel.newIslandDrafts.count >= HolmAppModel.maxConcurrentNewIslandDrafts {
                        Text("\(appModel.newIslandDrafts.count)/\(HolmAppModel.maxConcurrentNewIslandDrafts)")
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                }
            }

            Button {
                appModel.isSettingsPresented = true
            } label: {
                Label(isEnglish ? "AI Settings" : "AI 设置", systemImage: "cpu")
            }
        }
    }

    #if os(macOS)
    private var macOSSidebarActionsSection: some View {
        Section(isEnglish ? "Create & Manage" : "创造与维护") {
            ForEach(appModel.newIslandDrafts) { draft in
                macOSNewIslandDraftRow(draft)
                    .tag(HolmSidebarSelection.newIslandDraft(draft.id))
            }

            Button {
                Task { await startNewIslandFromSidebar() }
            } label: {
                macOSSidebarActionRow(
                    title: isEnglish ? "New Island" : "新建小岛",
                    systemImage: "sparkles",
                    accessibilityLabel: isEnglish ? "New Island" : "新建小岛",
                    status: .idle,
                    isNewIsland: true
                )
            }
            .buttonStyle(.plain)
            .selectionDisabled(true)
            .accessibilityHint(isEnglish ? "Open a new AI island draft" : "开启或复用新建小岛草稿")

            Button {
                appModel.isSettingsPresented = true
            } label: {
                let settingsTitle = appModel.showsBuiltInAIChrome
                    ? (isEnglish ? "AI Settings" : "AI 设置")
                    : (isEnglish ? "MCP & Settings" : "MCP 与设置")
                macOSSidebarActionRow(
                    title: settingsTitle,
                    systemImage: appModel.showsBuiltInAIChrome ? "cpu" : "slider.horizontal.3",
                    accessibilityLabel: settingsTitle,
                    status: .idle,
                    isNewIsland: false
                )
            }
            .buttonStyle(.plain)
            .selectionDisabled(true)
            .accessibilityHint(
                appModel.showsBuiltInAIChrome
                    ? (isEnglish ? "Open AI settings" : "打开 AI 设置")
                    : (isEnglish ? "Open MCP & Settings" : "打开 MCP 与设置")
            )
        }
    }

    private func macOSNewIslandDraftRow(_ draft: NewIslandDraft) -> some View {
        let status = appModel.shaperStatus(for: .newIsland(draft.id))
        let showClose = !appModel.isDraftBlank(draft.id) || appModel.newIslandDrafts.count > 1
        return HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: "sparkles")
                .font(.body)
                .foregroundStyle(Color.accentColor)
                .frame(width: 24, height: 28)

            VStack(alignment: .leading, spacing: 1) {
                Text(appModel.title(for: draft))
                    .font(.body)
                    .lineLimit(1)
                if status == .idle {
                    Text(isEnglish ? "Draft" : "草稿")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: 4)

            sidebarStatusIndicator(status: status, isNewIsland: true)

            if showClose {
                Button {
                    Task { await appModel.discardNewIslandDraft(draft.id) }
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                }
                .buttonStyle(.plain)
                .help(isEnglish ? "Close Draft" : "关闭草稿")
                .accessibilityLabel(isEnglish ? "Close Draft" : "关闭草稿")
            }
        }
        .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
        .padding(.vertical, 2)
        .contentShape(Rectangle())
    }

    private func macOSSidebarActionRow(
        title: String,
        systemImage: String,
        accessibilityLabel: String,
        status: ShaperCoordinator.SidebarStatus,
        isNewIsland: Bool
    ) -> some View {
        HStack(spacing: DesignTokens.Spacing.md) {
            Image(systemName: systemImage)
                .font(.body)
                .frame(width: 28, height: 28)

            Text(title)
                .font(.body)
                .lineLimit(1)

            Spacer(minLength: 4)

            sidebarStatusIndicator(status: status, isNewIsland: isNewIsland)
        }
        .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
        .padding(.vertical, 2)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityLabel(accessibilityLabel)
    }
    #endif

    @ViewBuilder
    private func islandContextMenuItems(for island: IslandSummary) -> some View {
        let index = appModel.store.islands.firstIndex { $0.islandId == island.islandId }
        let isFirst = (index == 0)
        let isLast = (index == appModel.store.islands.count - 1)

        if appModel.store.islands.count > 1 {
            Button {
                Task { await appModel.moveIslandToTop(island.islandId) }
            } label: {
                Label(
                    isEnglish ? "Move to Top" : "置顶",
                    systemImage: "arrow.up.to.line"
                )
            }
            .disabled(isFirst)

            Button {
                Task { await appModel.moveIsland(island.islandId, by: -1) }
            } label: {
                Label(
                    isEnglish ? "Move Up" : "上移",
                    systemImage: "arrow.up"
                )
            }
            .disabled(isFirst)

            Button {
                Task { await appModel.moveIsland(island.islandId, by: 1) }
            } label: {
                Label(
                    isEnglish ? "Move Down" : "下移",
                    systemImage: "arrow.down"
                )
            }
            .disabled(isLast)

            Divider()
        }

        Button {
            Task { await appModel.openExport(for: island.islandId) }
        } label: {
            Label(
                isEnglish ? "Export HTML / Share…" : "导出 HTML / 分享…",
                systemImage: "square.and.arrow.up"
            )
        }

        Button {
            Task { await appModel.openBatchImport(for: island.islandId) }
        } label: {
            Label(
                isEnglish ? "Batch Import Records…" : "批量导入记录…",
                systemImage: "square.and.arrow.down.on.square"
            )
        }

        Button {
            Task { await appModel.openTimeMachine(for: island.islandId) }
        } label: {
            Label(
                isEnglish ? "Version History…" : "版本历史…",
                systemImage: "clock.arrow.circlepath"
            )
        }

        Divider()

        Button(role: .destructive) {
            appModel.requestDeleteIsland(island)
        } label: {
            Label(
                isEnglish ? "Delete Island…" : "删除小岛…",
                systemImage: "trash"
            )
        }
    }

    @ViewBuilder
    private func sidebarStatusIndicator(
        status: ShaperCoordinator.SidebarStatus,
        isNewIsland: Bool
    ) -> some View {
        switch status {
        case .idle:
            EmptyView()
        case .running:
            HStack(spacing: 4) {
                ProgressView()
                    .controlSize(.mini)
                Text(
                    isNewIsland
                        ? (isEnglish ? "Creating…" : "生成中…")
                        : (isEnglish ? "Shaping…" : "塑形中…")
                )
                .font(.caption2)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            }
        case .previewReady:
            HStack(spacing: 4) {
                Circle()
                    .fill(Color.accentColor)
                    .frame(width: 7, height: 7)
                Text(isEnglish ? "Preview ready" : "预览待确认")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(Color.accentColor)
                    .lineLimit(1)
            }
        case .attention:
            HStack(spacing: 3) {
                Circle()
                    .fill(DesignTokens.toneColor(.warning))
                    .frame(width: 7, height: 7)
                Text(isEnglish ? "Needs attention" : "需要处理")
                    .font(.caption2)
                    .foregroundStyle(DesignTokens.toneColor(.warning))
                    .lineLimit(1)
            }
            .accessibilityLabel(isEnglish ? "Needs attention" : "需要处理")
        }
    }

    private func islandRowContent(_ island: IslandSummary) -> some View {
        let status = appModel.shaperStatus(for: .island(island.islandId))
        return HStack(spacing: DesignTokens.Spacing.md) {
            Image(systemName: IconRegistry.symbolName(for: island.icon))
                .font(.title3)
                .foregroundStyle(DesignTokens.accentColor(named: island.accent))
                .frame(width: 28, height: 28)
                .background(
                    DesignTokens.accentColor(named: island.accent).opacity(0.14),
                    in: RoundedRectangle(cornerRadius: 8)
                )

            VStack(alignment: .leading, spacing: 2) {
                Text(island.name)
                    .font(.headline)
                    .lineLimit(1)
                HStack(spacing: 6) {
                    Text("v\(island.schemaRev)")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                    Text("·")
                        .foregroundStyle(.secondary)
                    Text(isEnglish ? "\(island.recordCount) records" : "\(island.recordCount) 条记录")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: 4)

            sidebarStatusIndicator(status: status, isNewIsland: false)
        }
        .padding(.vertical, 2)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(island.name)
        .accessibilityValue(isEnglish ? "\(island.recordCount) records" : "\(island.recordCount) 条记录")
    }
}
