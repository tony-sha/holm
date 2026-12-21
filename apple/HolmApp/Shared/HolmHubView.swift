import HolmKit
import SwiftUI

/// Shared island hub listing installed seed islands and custom Shaper-generated islands.
public struct HolmHubListView: View {
    @Bindable public var appModel: HolmAppModel
    public let isTodaySpaceActive: Bool
    public let unreadBriefingCount: Int
    public let onOpenTodaySpace: (() -> Void)?
    public let onOpenRoutineInbox: (() -> Void)?
    public let onSelectIsland: ((String) -> Void)?

    public init(
        appModel: HolmAppModel,
        isTodaySpaceActive: Bool = false,
        unreadBriefingCount: Int = 0,
        onOpenTodaySpace: (() -> Void)? = nil,
        onOpenRoutineInbox: (() -> Void)? = nil,
        onSelectIsland: ((String) -> Void)? = nil
    ) {
        self.appModel = appModel
        self.isTodaySpaceActive = isTodaySpaceActive
        self.unreadBriefingCount = unreadBriefingCount
        self.onOpenTodaySpace = onOpenTodaySpace
        self.onOpenRoutineInbox = onOpenRoutineInbox
        self.onSelectIsland = onSelectIsland
    }

    private var isEnglish: Bool {
        appModel.appLanguage.isEnglish()
    }

    public var body: some View {
        #if os(iOS)
        List {
            if onOpenTodaySpace != nil || onOpenRoutineInbox != nil {
                overviewSection
            }
            islandsSection(interactiveLinks: true)
            actionsSection
        }
        .navigationTitle(isEnglish ? "Holm Islands" : "Holm 群岛")
        #else
        List(selection: macOSSidebarSelection) {
            if onOpenTodaySpace != nil || onOpenRoutineInbox != nil {
                overviewSection
            }
            islandsSection(interactiveLinks: false)
            macOSSidebarActionsSection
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
                            .foregroundStyle(isTodaySpaceActive ? Color.accentColor : Color.secondary)
                            .frame(width: 24, height: 24)
                        Text(isEnglish ? "Today Space" : "今日空间")
                            .font(.body.weight(isTodaySpaceActive ? .semibold : .regular))
                            .foregroundStyle(isTodaySpaceActive ? Color.accentColor : Color.primary)
                        Spacer(minLength: 4)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                #if os(macOS)
                .selectionDisabled(true)
                #endif
            }

            if let onOpenRoutineInbox {
                Button {
                    onOpenRoutineInbox()
                } label: {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Image(systemName: "tray.full")
                            .font(.body)
                            .foregroundStyle(Color.secondary)
                            .frame(width: 24, height: 24)
                        Text(isEnglish ? "Routine Briefings" : "例行简报")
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
            }
        }
    }

    #if os(macOS)
    private var macOSSidebarSelection: Binding<HolmSidebarSelection?> {
        Binding(
            get: { appModel.sidebarSelection },
            set: { selection in
                guard let selection, selection != appModel.sidebarSelection else { return }
                switch selection {
                case let .island(islandId):
                    Task {
                        await appModel.selectIsland(islandId)
                        onSelectIsland?(islandId)
                    }
                case let .newIslandDraft(draftId):
                    Task { await appModel.selectNewIslandDraft(draftId) }
                case .newIsland:
                    Task { await appModel.openShaperForNewIsland() }
                }
            }
        )
    }
    #endif

    @ViewBuilder
    private func islandsSection(interactiveLinks: Bool) -> some View {
        Section(isEnglish ? "My Islands" : "我的小岛") {
            #if os(iOS)
            if appModel.store.islands.isEmpty && !appModel.store.isLoading {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                    Text(isEnglish ? "No islands yet" : "还没有小岛")
                        .font(.subheadline.weight(.semibold))
                    Text(
                        isEnglish
                            ? "Create a new island with AI, or restore the 3 built-in starter islands."
                            : "让 Shaper 新建一座专属小岛，或一键恢复 3 座内置小岛。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    Button(isEnglish ? "Restore 3 Built-in Islands" : "恢复 3 座内置小岛") {
                        Task { await appModel.restoreBuiltInSeeds() }
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(appModel.isRestoringSeeds)
                }
                .padding(.vertical, 4)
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
                Task { await appModel.openShaperForNewIsland() }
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
                Label(isEnglish ? "Models & Providers" : "模型与渠道", systemImage: "cpu")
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
                Task { await appModel.openShaperForNewIsland() }
            } label: {
                macOSSidebarActionRow(
                    title: isEnglish ? "New Island" : "新建小岛",
                    systemImage: "sparkles",
                    accessibilityLabel: isEnglish ? "New Island (AI)" : "新建小岛 (AI)",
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
                macOSSidebarActionRow(
                    title: isEnglish ? "Models & Providers" : "模型与渠道",
                    systemImage: "cpu",
                    accessibilityLabel: isEnglish ? "Models & Providers" : "模型与渠道",
                    status: .idle,
                    isNewIsland: false
                )
            }
            .buttonStyle(.plain)
            .selectionDisabled(true)
            .accessibilityHint(isEnglish ? "Open Models & Providers settings" : "打开模型与渠道设置")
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
    }
}
