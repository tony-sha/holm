import SwiftUI

/// Multi-island "Today Space" Bento home canvas (100% local aggregation, zero network).
///
/// Layout behavior:
/// - macOS / wide canvas: responsive Bento grid honoring `tileSpan` (`1 | 2 | full`).
/// - iOS narrow screens: graceful single-column vertical stack with zero squishing or truncation.
/// - Empty pin state: warm, gentle guidance to pin 2–6 favorite islands.
public struct TodaySpaceView: View {
    @Bindable public var store: TodaySpaceStore
    public let islands: [IslandSummary]
    public let agentController: AgentTalkController?
    /// Optional memory coordinator for the TalkBar's transparent `MemoryStatusCapsule` (Item 80).
    public let memoryCoordinator: ShaperCoordinator?
    public let onSelectIsland: (String) -> Void
    public let onOpenRoutineInbox: () -> Void
    public let onCreateIsland: (() -> Void)?
    /// Item103: whether the Shaper panel/inspector is currently presented.
    /// When true the Today Space talk bar is hidden because the panel embeds
    /// its own `AgentTalkBarView` on the shared controller. Defaults to false so
    /// existing callers/tests keep their historical behavior.
    public let isShaperPresented: Bool
    /// Controls visibility of the inline/bottom Talk Bar based on progressive disclosure policy.
    public let isBuiltInAIEnabled: Bool

    @State private var isPinEditorPresented: Bool = false
    @Environment(\.colorScheme) private var colorScheme

    public init(
        store: TodaySpaceStore,
        islands: [IslandSummary],
        agentController: AgentTalkController? = nil,
        memoryCoordinator: ShaperCoordinator? = nil,
        onSelectIsland: @escaping (String) -> Void,
        onOpenRoutineInbox: @escaping () -> Void,
        onCreateIsland: (() -> Void)? = nil,
        isShaperPresented: Bool = false,
        isBuiltInAIEnabled: Bool = true
    ) {
        self.store = store
        self.islands = islands
        self.agentController = agentController
        self.memoryCoordinator = memoryCoordinator
        self.onSelectIsland = onSelectIsland
        self.onOpenRoutineInbox = onOpenRoutineInbox
        self.onCreateIsland = onCreateIsland
        self.isShaperPresented = isShaperPresented
        self.isBuiltInAIEnabled = isBuiltInAIEnabled
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.lg) {
                headerRow
                    .accessibilitySortPriority(40)

                #if os(macOS)
                if let agentController,
                   CanvasTalkBarVisibilityPolicy.shouldShowTodaySpaceBar(
                       isShaperPresented: isShaperPresented,
                       isBuiltInAIEnabled: isBuiltInAIEnabled
                   ) {
                    AgentTalkBarView(
                        controller: agentController,
                        islandId: nil,
                        islandName: nil,
                        style: .topBar,
                        entryMode: .talkBar,
                        memoryCoordinator: memoryCoordinator
                    )
                    .frame(maxWidth: .infinity, alignment: .center)
                    .accessibilitySortPriority(35)
                }
                #endif

                if !store.unreadBriefings.isEmpty {
                    unreadBriefingsStrip
                        .accessibilitySortPriority(20)
                }

                if store.isEmpty && !store.isLoading {
                    emptyStateView
                        .accessibilitySortPriority(30)
                } else {
                    bentoTilesSection
                        .accessibilitySortPriority(30)
                }

                if !store.todayTodos.isEmpty {
                    todayTodosSection
                        .accessibilitySortPriority(10)
                }
            }
            .padding(DesignTokens.Spacing.lg)
            .frame(maxWidth: 1080, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .center)
        }
        #if os(iOS)
        .scrollDismissesKeyboard(.immediately)
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if let agentController,
               CanvasTalkBarVisibilityPolicy.shouldShowTodaySpaceBar(
                   isShaperPresented: isShaperPresented,
                   isBuiltInAIEnabled: isBuiltInAIEnabled
               ) {
                AgentTalkBarView(
                    controller: agentController,
                    islandId: nil,
                    islandName: nil,
                    style: .floatingCapsule,
                    entryMode: .talkBar,
                    memoryCoordinator: memoryCoordinator
                )
                .padding(.horizontal, DesignTokens.Spacing.md)
                .padding(.vertical, DesignTokens.Spacing.sm)
            }
        }
        #endif
        .holmDismissKeyboardOnOutsideTap()
        .navigationTitle(isEnglish ? "Today" : "今天")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    isPinEditorPresented = true
                } label: {
                    Label(isEnglish ? "Manage" : "管理", systemImage: "square.grid.2x2")
                }
                .accessibilityLabel(isEnglish ? "Manage Today Space" : "管理今日空间")
                .accessibilityHint(isEnglish ? "Choose which islands appear in Today" : "选择要在今天展示的小岛")
            }
        }
        .task(id: islands.map { "\($0.islandId):\($0.recordCount):\($0.updatedAtMs)" }) {
            if let agentController {
                agentController.onPinIslandToTodaySpace = { [store, islands] targetIslandId in
                    if let summary = islands.first(where: { $0.islandId == targetIslandId }),
                       !store.pinnedIslandIds.contains(targetIslandId)
                    {
                        await store.togglePin(island: summary, availableIslands: islands)
                    } else {
                        await store.refresh(availableIslands: islands)
                    }
                }
            }
            store.reconcileWithAvailableIslands(islands)
            await store.refresh(availableIslands: islands)
        }
        .sheet(isPresented: $isPinEditorPresented) {
            TodaySpacePinEditorSheet(
                store: store,
                islands: islands,
                onDone: { isPinEditorPresented = false }
            )
        }
    }

    // MARK: - Header

    private var headerRow: some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 2) {
                Text(isEnglish ? "Today" : "今天")
                    .font(.title2.weight(.bold))
                Text(
                    isEnglish
                        ? "Recent notes and quiet signals from your islands"
                        : "你最近写下的记录与今日轻提醒"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }

            Spacer(minLength: 8)

            Button {
                onOpenRoutineInbox()
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "repeat.circle")
                        .font(.caption)
                    Text(isEnglish ? "Routines" : "自动任务")
                        .font(.caption.weight(.medium))
                    if store.unreadBriefingCount > 0 {
                        Text("\(store.unreadBriefingCount)")
                            .font(.caption2.weight(.bold).monospacedDigit())
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(Color.accentColor, in: Capsule())
                            .foregroundStyle(.white)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(DesignTokens.cardBackground, in: Capsule())
                .overlay(Capsule().strokeBorder(DesignTokens.subtleBorder, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .combine)
            .accessibilityLabel(isEnglish ? "Routines" : "自动任务")
            .accessibilityValue(
                store.unreadBriefingCount > 0
                    ? (isEnglish ? "\(store.unreadBriefingCount) unread" : "\(store.unreadBriefingCount) 条待看")
                    : (isEnglish ? "All caught up" : "暂无新动态")
            )
            .accessibilityHint(isEnglish ? "Opens local routines and follow-ups" : "打开自动任务与约定回访")
        }
    }

    // MARK: - Unread Routines Strip

    private var unreadBriefingsStrip: some View {
        Button {
            onOpenRoutineInbox()
        } label: {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "repeat.circle.fill")
                    .font(.title3)
                    .foregroundStyle(Color.accentColor)

                VStack(alignment: .leading, spacing: 2) {
                    Text(
                        isEnglish
                            ? "\(store.unreadBriefingCount) routine update\(store.unreadBriefingCount == 1 ? "" : "s") waiting"
                            : "有 \(store.unreadBriefingCount) 条自动任务动态待你看看"
                    )
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)

                    if let first = store.unreadBriefings.first {
                        Text(first.title)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }

                Spacer(minLength: 8)

                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.tertiary)
            }
            .padding(DesignTokens.Spacing.md)
            .background(Color.accentColor.opacity(0.08), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous)
                    .strokeBorder(Color.accentColor.opacity(0.24), lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityHint(isEnglish ? "Opens waiting routine updates" : "打开查看自动任务动态")
    }

    // MARK: - Bento Tiles (Responsive: Wide Grid on macOS, Vertical Stack on iOS Narrow)

    @ViewBuilder
    private var bentoTilesSection: some View {
        #if os(iOS)
        // Graceful single-column vertical stack prevents squishing or text truncation on narrow screens.
        LazyVStack(spacing: DesignTokens.Spacing.md) {
            ForEach(store.tiles) { tile in
                tileCard(tile)
            }
        }
        #else
        LazyVGrid(
            columns: [GridItem(.adaptive(minimum: 290, maximum: 520), spacing: DesignTokens.Spacing.md, alignment: .top)],
            spacing: DesignTokens.Spacing.md
        ) {
            ForEach(store.tiles) { tile in
                tileCard(tile)
            }
        }
        #endif
    }

    private func tileCard(_ tile: TodaySpaceTile) -> some View {
        let tileTheme = DesignTokens.resolveTheme(tile.themeSpec, isDark: colorScheme == .dark)
        let accent = tileTheme.accentColor

        return Button {
            onSelectIsland(tile.island.islandId)
        } label: {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                // Quiet eyebrow: icon + island name + calm todo indicator (no theme style label noise).
                HStack(spacing: 6) {
                    Image(systemName: IconRegistry.symbolName(for: tile.island.icon))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(accent)
                        .frame(width: 22, height: 22)
                        .background(accent.opacity(0.12), in: RoundedRectangle(cornerRadius: max(4, tileTheme.radiusSM), style: .continuous))

                    Text(tile.island.name)
                        .font(.system(.caption, design: tileTheme.headingFontDesign, weight: .semibold))
                        .foregroundStyle(tileTheme.textSecondaryColor)
                        .lineLimit(1)

                    if tile.isActiveRecently {
                        Circle()
                            .fill(accent)
                            .frame(width: 5, height: 5)
                    }

                    Spacer(minLength: 4)

                    if tile.openTodoCount > 0 {
                        Text(isEnglish ? "\(tile.openTodoCount) due" : "\(tile.openTodoCount) 待办")
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(DesignTokens.toneColor(.warning, theme: tileTheme).opacity(0.14), in: Capsule())
                            .foregroundStyle(DesignTokens.toneColor(.warning, theme: tileTheme))
                    }
                }

                // Content-first visual centerpiece: user's latest real record excerpt.
                if let excerpt = tile.latestExcerptTitle, !excerpt.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(excerpt)
                            .font(.system(.headline, design: tileTheme.headingFontDesign, weight: .semibold))
                            .foregroundStyle(tileTheme.textPrimaryColor)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)

                        if let sub = tile.latestExcerptSubtitle, !sub.isEmpty {
                            Text(sub)
                                .font(.system(.caption, design: tileTheme.bodyFontDesign))
                                .foregroundStyle(tileTheme.textSecondaryColor)
                                .lineLimit(1)
                        }
                    }
                    .padding(.top, 2)

                    if let leadMetric = tile.metrics.first {
                        HStack(spacing: 6) {
                            Text(leadMetric.label)
                                .font(.system(.caption2, design: tileTheme.bodyFontDesign))
                                .foregroundStyle(tileTheme.textTertiaryColor)
                                .lineLimit(1)
                            Text(leadMetric.value)
                                .font(.system(.caption, design: tileTheme.bodyFontDesign, weight: .semibold).monospacedDigit())
                                .foregroundStyle(accent)
                                .lineLimit(1)
                        }
                        .padding(.top, 2)
                    }
                } else if !tile.metrics.isEmpty {
                    HStack(alignment: .firstTextBaseline, spacing: DesignTokens.Spacing.md) {
                        ForEach(tile.metrics.prefix(2)) { metric in
                            VStack(alignment: .leading, spacing: 3) {
                                Text(metric.label)
                                    .font(.system(.caption2, design: tileTheme.bodyFontDesign))
                                    .foregroundStyle(tileTheme.textSecondaryColor)
                                    .lineLimit(1)
                                Text(metric.value)
                                    .font(.system(.title3, design: tileTheme.headingFontDesign, weight: .bold).monospacedDigit())
                                    .foregroundStyle(tileTheme.textPrimaryColor)
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.75)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .padding(.vertical, 2)
                } else {
                    Text(
                        isEnglish
                            ? "Open this island to jot down your first note."
                            : "点开写下第一条记录。"
                    )
                    .font(.system(.subheadline, design: tileTheme.bodyFontDesign))
                    .foregroundStyle(tileTheme.textSecondaryColor)
                    .lineLimit(2)
                    .padding(.vertical, 4)
                }

                Spacer(minLength: 2)

                HolmThemedDivider(theme: tileTheme)

                // Quiet footer: record count on left, short date tucked on right.
                HStack(spacing: 6) {
                    Text(
                        isEnglish
                            ? "\(tile.island.recordCount) records"
                            : "\(tile.island.recordCount) 条记录"
                    )
                    .font(.system(.caption2, design: tileTheme.bodyFontDesign).monospacedDigit())
                    .foregroundStyle(tileTheme.textTertiaryColor)

                    Spacer(minLength: 4)

                    if let shortDate = tile.lastUpdatedShortDate, !shortDate.isEmpty {
                        Text(shortDate)
                            .font(.system(.caption2, design: .monospaced).monospacedDigit())
                            .foregroundStyle(tileTheme.textTertiaryColor)
                    }
                }
            }
            .padding(tileTheme.cardPadding)
            .frame(maxWidth: .infinity, minHeight: 138, alignment: .topLeading)
            .holmThemedCard(theme: tileTheme, radius: tileTheme.radiusMD)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(tile.island.name)
        .accessibilityValue(Self.tileAccessibilityValue(tile: tile, isEnglish: isEnglish))
        .accessibilityHint(isEnglish ? "Double tap to open this island" : "轻点打开此小岛")
        .contextMenu {
            Button(role: .destructive) {
                Task {
                    await store.unpin(islandId: tile.island.islandId, availableIslands: islands)
                }
            } label: {
                Label(isEnglish ? "Unpin from Today" : "从今天取消置顶", systemImage: "pin.slash")
            }
        }
    }

    /// Builds concise VoiceOver value copy summarizing a Today Space tile's latest excerpt and metrics.
    public static func tileAccessibilityValue(tile: TodaySpaceTile, isEnglish: Bool) -> String {
        var parts: [String] = []
        if let excerpt = tile.latestExcerptTitle, !excerpt.isEmpty {
            parts.append(excerpt)
        }
        parts.append(isEnglish ? "\(tile.island.recordCount) records" : "\(tile.island.recordCount) 条记录")
        if tile.openTodoCount > 0 {
            parts.append(isEnglish ? "\(tile.openTodoCount) due" : "\(tile.openTodoCount) 条待办")
        }
        for metric in tile.metrics.prefix(2) {
            parts.append("\(metric.label) \(metric.value)")
        }
        if let shortDate = tile.lastUpdatedShortDate, !shortDate.isEmpty {
            parts.append(shortDate)
        }
        return parts.joined(separator: isEnglish ? ", " : "，")
    }

    // MARK: - Today's To-Dos

    private var todayTodosSection: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            Text(isEnglish ? "Today's To-Dos" : "今日待办提醒")
                .font(.headline)
                .accessibilityAddTraits(.isHeader)

            VStack(spacing: 0) {
                ForEach(store.todayTodos.prefix(6)) { todo in
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Button {
                            Task { await store.completeTodo(todo) }
                        } label: {
                            Image(systemName: "circle")
                                .font(.body)
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(isEnglish ? "Complete task: \(todo.title)" : "完成待办：\(todo.title)")
                        .accessibilityHint(isEnglish ? "Marks this reminder as done" : "将此待办标记为已完成")

                        VStack(alignment: .leading, spacing: 1) {
                            Text(todo.title)
                                .font(.subheadline)
                                .lineLimit(2)
                            if let note = todo.note, !note.isEmpty {
                                Text(note)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                        }
                        .accessibilityElement(children: .combine)

                        Spacer(minLength: 4)
                    }
                    .padding(.horizontal, DesignTokens.Spacing.md)
                    .padding(.vertical, 10)

                    if todo.id != store.todayTodos.prefix(6).last?.id {
                        Divider()
                    }
                }
            }
            .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.md, style: .continuous)
                    .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
            )
        }
    }

    // MARK: - Warm Empty State

    private var emptyStateView: some View {
        VStack(spacing: DesignTokens.Spacing.md) {
            Image(systemName: "square.grid.2x2")
                .font(.system(size: 36))
                .foregroundStyle(.secondary)

            Text(isEnglish ? "Your Today Space is clear" : "今日空间还没有置顶小岛")
                .font(.headline)

            Text(
                isEnglish
                    ? "Pin 2 to 6 islands to see your latest notes, streaks, and daily reminders at a glance."
                    : "选择 2 到 6 座常用小岛置顶，打开即可一览最近记录与今日提醒。"
            )
            .font(.callout)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
            .frame(maxWidth: 380)

            HStack(spacing: DesignTokens.Spacing.sm) {
                if !islands.isEmpty {
                    Button {
                        isPinEditorPresented = true
                    } label: {
                        Label(isEnglish ? "Pin Islands" : "挑选置顶小岛", systemImage: "pin")
                    }
                    .buttonStyle(.borderedProminent)
                }

                if let onCreateIsland {
                    Button {
                        onCreateIsland()
                    } label: {
                        Label(isEnglish ? "New Island" : "新建小岛", systemImage: "sparkles")
                    }
                    .buttonStyle(.bordered)
                }
            }
        }
        .padding(.vertical, 48)
        .padding(.horizontal, DesignTokens.Spacing.lg)
        .frame(maxWidth: .infinity)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.lg, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.lg, style: .continuous)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }
}

// MARK: - Pin Editor Sheet (2–6 Islands Recommended)

private struct TodaySpacePinEditorSheet: View {
    @Bindable var store: TodaySpaceStore
    let islands: [IslandSummary]
    let onDone: () -> Void

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(islands) { island in
                        let isPinned = store.pinnedIslandIds.contains(island.islandId)
                        let isAtLimit = store.pins.count >= TodaySpaceStore.maxRecommendedPins && !isPinned
                        Button {
                            Task { await store.togglePin(island: island, availableIslands: islands) }
                        } label: {
                            HStack(spacing: DesignTokens.Spacing.sm) {
                                Image(systemName: IconRegistry.symbolName(for: island.icon))
                                    .foregroundStyle(DesignTokens.accentColor(named: island.accent))
                                    .frame(width: 24)

                                Text(island.name)
                                    .foregroundStyle(.primary)

                                Spacer()

                                Image(systemName: isPinned ? "pin.fill" : "pin")
                                    .foregroundStyle(isPinned ? Color.accentColor : Color.secondary)
                            }
                        }
                        .disabled(isAtLimit)
                        .accessibilityElement(children: .combine)
                        .accessibilityLabel(island.name)
                        .accessibilityValue(
                            isPinned
                                ? (isEnglish ? "Pinned" : "已置顶")
                                : (isEnglish ? "Not pinned" : "未置顶")
                        )
                        .accessibilityHint(
                            isAtLimit
                                ? (isEnglish ? "Maximum pinned islands reached" : "已达建议置顶数量上限")
                                : (isPinned
                                    ? (isEnglish ? "Double tap to unpin from Today Space" : "轻点取消置顶")
                                    : (isEnglish ? "Double tap to pin to Today Space" : "轻点置顶到今日空间"))
                        )
                        .accessibilityAddTraits(isPinned ? [.isSelected] : [])
                    }
                } header: {
                    Text(
                        isEnglish
                            ? "Pinned (\(store.pins.count)/\(TodaySpaceStore.maxRecommendedPins))"
                            : "已置顶（\(store.pins.count)/\(TodaySpaceStore.maxRecommendedPins)）"
                    )
                } footer: {
                    Text(
                        isEnglish
                            ? "Choose 2 to 6 islands for the best overview. Deleting an island removes it automatically."
                            : "建议置顶 2 到 6 座常用小岛。删除小岛后会自动从这里移除。"
                    )
                }

                if !store.pins.isEmpty {
                    Section {
                        Button(role: .destructive) {
                            Task { await store.clearAllPins(availableIslands: islands) }
                        } label: {
                            Text(isEnglish ? "Clear All Pins" : "清空全部置顶")
                        }
                    }
                }
            }
            .navigationTitle(isEnglish ? "Customize Today Space" : "管理置顶小岛")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEnglish ? "Done" : "完成") {
                        onDone()
                    }
                    .keyboardShortcut(.cancelAction)
                }
            }
        }
        .onKeyPress(.escape) {
            onDone()
            return .handled
        }
        #if os(macOS)
        .frame(minWidth: 380, minHeight: 400)
        #endif
    }
}
