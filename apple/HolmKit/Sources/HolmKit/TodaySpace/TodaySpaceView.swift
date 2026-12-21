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
    public let onSelectIsland: (String) -> Void
    public let onOpenRoutineInbox: () -> Void
    public let onCreateIsland: (() -> Void)?

    @State private var isPinEditorPresented: Bool = false

    public init(
        store: TodaySpaceStore,
        islands: [IslandSummary],
        onSelectIsland: @escaping (String) -> Void,
        onOpenRoutineInbox: @escaping () -> Void,
        onCreateIsland: (() -> Void)? = nil
    ) {
        self.store = store
        self.islands = islands
        self.onSelectIsland = onSelectIsland
        self.onOpenRoutineInbox = onOpenRoutineInbox
        self.onCreateIsland = onCreateIsland
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.lg) {
                headerRow

                if !store.unreadBriefings.isEmpty {
                    unreadBriefingsStrip
                }

                if store.isEmpty && !store.isLoading {
                    emptyStateView
                } else {
                    bentoTilesSection
                }

                if !store.todayTodos.isEmpty {
                    todayTodosSection
                }
            }
            .padding(DesignTokens.Spacing.lg)
            .frame(maxWidth: 1080, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .center)
        }
        .navigationTitle(isEnglish ? "Today Space" : "今日空间")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    isPinEditorPresented = true
                } label: {
                    Label(isEnglish ? "Customize" : "管理置顶", systemImage: "square.grid.2x2")
                }
            }
        }
        .task(id: islands.map(\.islandId)) {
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
                Text(isEnglish ? "Today Space" : "今日空间")
                    .font(.title2.weight(.bold))
                Text(
                    isEnglish
                        ? "Live local overview across your pinned islands"
                        : "本地实时汇集你置顶的小岛动态与今日提醒"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }

            Spacer(minLength: 8)

            Button {
                onOpenRoutineInbox()
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "tray.full")
                        .font(.caption)
                    Text(isEnglish ? "Briefings" : "例行简报")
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
        }
    }

    // MARK: - Unread Routine Briefing Strip

    private var unreadBriefingsStrip: some View {
        Button {
            onOpenRoutineInbox()
        } label: {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "sparkles.rectangle.stack.fill")
                    .font(.title3)
                    .foregroundStyle(Color.accentColor)

                VStack(alignment: .leading, spacing: 2) {
                    Text(
                        isEnglish
                            ? "\(store.unreadBriefingCount) unread routine briefing\(store.unreadBriefingCount == 1 ? "" : "s")"
                            : "有 \(store.unreadBriefingCount) 条未读例行简报"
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
        let accent = DesignTokens.accentColor(named: tile.island.accent)
        return Button {
            onSelectIsland(tile.island.islandId)
        } label: {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    Image(systemName: IconRegistry.symbolName(for: tile.island.icon))
                        .font(.title3)
                        .foregroundStyle(accent)
                        .frame(width: 34, height: 34)
                        .background(accent.opacity(0.14), in: RoundedRectangle(cornerRadius: 10, style: .continuous))

                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 6) {
                            Text(tile.island.name)
                                .font(.headline)
                                .foregroundStyle(.primary)
                                .lineLimit(1)

                            if tile.isActiveRecently {
                                Circle()
                                    .fill(DesignTokens.toneColor(.positive))
                                    .frame(width: 6, height: 6)
                            }
                        }

                        Text(
                            isEnglish
                                ? "\(tile.island.recordCount) records"
                                : "\(tile.island.recordCount) 条记录"
                        )
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    }

                    Spacer(minLength: 4)

                    if tile.openTodoCount > 0 {
                        Text(isEnglish ? "\(tile.openTodoCount) due" : "\(tile.openTodoCount) 待办")
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 3)
                            .background(DesignTokens.toneColor(.warning).opacity(0.15), in: Capsule())
                            .foregroundStyle(DesignTokens.toneColor(.warning))
                    }
                }

                if tile.metrics.isEmpty {
                    Text(
                        isEnglish
                            ? "Open this island to log today's update."
                            : "点开记一笔，实时指标会自动汇到这里。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                } else {
                    HStack(alignment: .top, spacing: DesignTokens.Spacing.md) {
                        ForEach(tile.metrics.prefix(2)) { metric in
                            VStack(alignment: .leading, spacing: 3) {
                                Text(metric.label)
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                Text(metric.value)
                                    .font(.title3.weight(.bold).monospacedDigit())
                                    .foregroundStyle(.primary)
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.75)
                                if let ratio = metric.progressRatio {
                                    GeometryReader { geo in
                                        ZStack(alignment: .leading) {
                                            Capsule().fill(accent.opacity(0.14))
                                            Capsule()
                                                .fill(accent)
                                                .frame(width: max(4, geo.size.width * ratio))
                                        }
                                    }
                                    .frame(height: 5)
                                    .clipped()
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                }

                if tile.isAutoSuggested {
                    Text(isEnglish ? "Suggested · Pin in Customize" : "自动推荐 · 可在「管理置顶」调整")
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                }
            }
            .padding(DesignTokens.Spacing.md)
            .frame(maxWidth: .infinity, minHeight: 132, alignment: .topLeading)
            .background(
                LinearGradient(
                    colors: [DesignTokens.cardBackground, accent.opacity(0.05)],
                    startPoint: .topLeading,
                    endPoint: .bottomTrailing
                ),
                in: RoundedRectangle(cornerRadius: DesignTokens.Radius.lg, style: .continuous)
            )
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.lg, style: .continuous)
                    .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button(role: .destructive) {
                Task {
                    await store.unpin(islandId: tile.island.islandId, availableIslands: islands)
                }
            } label: {
                Label(isEnglish ? "Unpin from Today Space" : "从今日空间取消置顶", systemImage: "pin.slash")
            }
        }
    }

    // MARK: - Today's To-Dos

    private var todayTodosSection: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            Text(isEnglish ? "Today's To-Dos" : "今日待办提醒")
                .font(.headline)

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
                    ? "Pin 2 to 6 islands to see live metrics, active streaks, and daily reminders at a glance."
                    : "选择 2 到 6 座常用小岛置顶，打开即可一览实时指标、待办与例行简报。"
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
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 380, minHeight: 400)
        #endif
    }
}
