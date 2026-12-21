#if os(macOS)
import HolmKit
import SwiftUI

/// macOS `MenuBarExtra(.window)` micro-view (v2):
/// Displays the pinned (or top-ordered) island's 1–2 core KPIs, up to 3 one-second quick-log buttons,
/// a single-line quick-note input bar, hotkey hint when enabled, and main window launcher.
public struct HolmMenuBarExtraView: View {
    @Bindable public var appModel: HolmAppModel
    @Environment(\.openWindow) private var openWindow
    @State private var quickNoteText: String = ""
    @FocusState private var isQuickNoteFocused: Bool

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    private var isEnglish: Bool {
        appModel.appLanguage.isEnglish()
    }

    private var pinnedIslandSelection: Binding<String> {
        Binding(
            get: { appModel.pinnedIslandId ?? "" },
            set: { newValue in
                appModel.pinnedIslandId = newValue.isEmpty ? nil : newValue
            }
        )
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
            if let snapshot = appModel.menuBarSnapshot {
                let accent = DesignTokens.accentColor(named: snapshot.accent)
                let metrics = extractMetricCards(from: snapshot.arena)
                let quickActions = extractQuickActions(from: snapshot.arena)

                headerView(snapshot: snapshot, accent: accent)

                if !metrics.isEmpty {
                    let columns = Array(
                        repeating: GridItem(.flexible(), spacing: DesignTokens.Spacing.sm),
                        count: metrics.count == 1 ? 1 : 2
                    )
                    LazyVGrid(columns: columns, spacing: DesignTokens.Spacing.sm) {
                        ForEach(Array(metrics.enumerated()), id: \.offset) { _, card in
                            metricCardView(card, accent: accent)
                        }
                    }
                }

                if !quickActions.isEmpty {
                    HStack(spacing: DesignTokens.Spacing.xs) {
                        ForEach(quickActions) { item in
                            Button {
                                triggerQuickAction(item.action)
                            } label: {
                                HStack(spacing: 4) {
                                    if let icon = item.icon, !icon.isEmpty {
                                        Image(systemName: IconRegistry.symbolName(for: icon))
                                            .font(.caption2)
                                    }
                                    Text(item.label)
                                        .font(.caption.weight(.medium))
                                        .lineLimit(1)
                                        .fixedSize(horizontal: true, vertical: false)
                                }
                                .padding(.horizontal, 2)
                                .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(item.isPrimary ? accent : accent.opacity(0.85))
                            .controlSize(.small)
                        }
                    }
                }

                quickNoteBar(snapshot: snapshot, accent: accent)

                Divider()
            } else {
                VStack(spacing: DesignTokens.Spacing.sm) {
                    ProgressView()
                        .controlSize(.small)
                    Text(isEnglish ? "Syncing island summary…" : "正在同步小岛状态…")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, minHeight: 88)
            }

            footerView
        }
        .padding(DesignTokens.Spacing.md)
        .frame(width: 376)
        .onAppear {
            if appModel.menuBarSnapshot == nil {
                Task {
                    await appModel.refreshMenuBarSnapshot()
                }
            }
        }
        .onChange(of: isQuickNoteFocused) { _, focused in
            appModel.globalHotkey.isTemporarilySuspended = focused
        }
        .onDisappear {
            if isQuickNoteFocused {
                appModel.globalHotkey.isTemporarilySuspended = false
            }
        }
    }

    @ViewBuilder
    private func headerView(snapshot: MenuBarSnapshot, accent: Color) -> some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Image(systemName: IconRegistry.symbolName(for: snapshot.sfSymbol))
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(accent)
                .frame(width: 26, height: 26)
                .background(accent.opacity(0.14), in: RoundedRectangle(cornerRadius: 7))

            VStack(alignment: .leading, spacing: 1) {
                Text(snapshot.islandName)
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(1)
                HStack(spacing: 4) {
                    if let pillIcon = snapshot.pillIcon, !pillIcon.isEmpty {
                        Text("\(pillIcon) \(snapshot.pillText)")
                    } else {
                        Text(snapshot.pillText)
                    }
                    if appModel.globalHotkey.isEnabled,
                       let shortcut = appModel.globalHotkey.shortcut {
                        Text("· \(shortcut.displayString)")
                            .foregroundStyle(.tertiary)
                    }
                }
                .font(.caption2.monospacedDigit())
                .foregroundStyle(.secondary)
            }

            Spacer(minLength: 4)

            Menu {
                Picker(isEnglish ? "Pinned Island" : "钉选小岛", selection: pinnedIslandSelection) {
                    Text(isEnglish ? "Follow top / active island" : "跟随首位或当前小岛").tag("")
                    ForEach(appModel.store.islands) { island in
                        Text(island.name).tag(island.islandId)
                    }
                }
            } label: {
                Image(systemName: appModel.pinnedIslandId == nil ? "pin" : "pin.fill")
                    .font(.caption)
                    .foregroundStyle(appModel.pinnedIslandId == nil ? Color.secondary : accent)
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help(isEnglish ? "Switch pinned menu bar island" : "切换菜单栏钉选小岛")
        }
    }

    @ViewBuilder
    private func quickNoteBar(snapshot: MenuBarSnapshot, accent: Color) -> some View {
        HStack(spacing: DesignTokens.Spacing.xs) {
            TextField(
                isEnglish ? "Quick note…" : "快速记一笔…",
                text: $quickNoteText
            )
            .textFieldStyle(.roundedBorder)
            .font(.caption)
            .focused($isQuickNoteFocused)
            .onSubmit {
                submitQuickNote(islandId: snapshot.islandId)
            }

            Button {
                submitQuickNote(islandId: snapshot.islandId)
            } label: {
                Image(systemName: "arrow.up.circle.fill")
                    .font(.title3)
                    .foregroundStyle(
                        quickNoteText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                            ? Color.secondary.opacity(0.45)
                            : accent
                    )
            }
            .buttonStyle(.plain)
            .disabled(quickNoteText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            .help(isEnglish ? "Open quick log with this note" : "携带这段文字快速记录")
        }
    }

    @ViewBuilder
    private func metricCardView(_ card: MetricCardProps, accent: Color) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(card.label)
                .font(.caption2)
                .foregroundStyle(.secondary)
                .lineLimit(1)

            Text(card.value)
                .font(.headline.monospacedDigit())
                .foregroundStyle(DesignTokens.toneColor(card.tone, accent: accent))
                .lineLimit(1)
                .minimumScaleFactor(0.8)

            if let subtitle = card.subtitle, !subtitle.isEmpty {
                Text(subtitle)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(DesignTokens.Spacing.sm)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private var footerView: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Button {
                HolmMacWindowController.bringMainWindowToFront(openWindow: openWindow)
            } label: {
                Label(
                    isEnglish ? "Open Holm" : "打开 Holm 主窗口",
                    systemImage: "macwindow"
                )
                .font(.caption.weight(.medium))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)

            Spacer()

            Button {
                appModel.isMenuBarEnabled = false
            } label: {
                Text(isEnglish ? "Hide" : "隐藏图标")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            .help(
                isEnglish
                    ? "Hide menu bar icon (re-enable anytime in ⌘, Preferences)"
                    : "隐藏菜单栏图标（可随时在主窗口 ⌘, 偏好设置中重新开启）"
            )
        }
    }

    private func submitQuickNote(islandId: String) {
        let note = quickNoteText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !note.isEmpty else { return }
        quickNoteText = ""
        isQuickNoteFocused = false
        Task {
            await appModel.submitMenuBarQuickNote(note, for: islandId) {
                HolmMacWindowController.bringMainWindowToFront(openWindow: openWindow)
            }
        }
    }

    private func triggerQuickAction(_ invocation: ActionInvocation) {
        Task {
            await appModel.executeMenuBarAction(invocation) {
                HolmMacWindowController.bringMainWindowToFront(openWindow: openWindow)
            }
        }
    }

    private func extractMetricCards(from arena: ResolvedArena) -> [MetricCardProps] {
        var result: [MetricCardProps] = []
        for node in arena.nodes {
            if case let .metricCard(props) = node.kind {
                result.append(props)
                if result.count == 2 {
                    break
                }
            }
        }
        return result
    }

    private func extractQuickActions(from arena: ResolvedArena) -> [MenuBarQuickActionItem] {
        var result: [MenuBarQuickActionItem] = []

        for node in arena.nodes {
            if case let .button(props) = node.kind,
               props.variant != .destructive,
               !props.disabled {
                result.append(
                    MenuBarQuickActionItem(
                        id: "btn_\(result.count)",
                        label: props.label,
                        icon: props.icon,
                        action: props.action,
                        isPrimary: true
                    )
                )
                break
            }
        }

        for node in arena.nodes where result.count < 3 {
            if case .actionChips = node.kind {
                for child in arena.children(of: node) where result.count < 3 {
                    if case let .chipItem(props) = child.kind {
                        result.append(
                            MenuBarQuickActionItem(
                                id: "chip_\(result.count)",
                                label: props.label,
                                icon: props.icon,
                                action: props.action,
                                isPrimary: false
                            )
                        )
                    }
                }
            }
        }

        return result
    }
}

private struct MenuBarQuickActionItem: Identifiable {
    let id: String
    let label: String
    let icon: String?
    let action: ActionInvocation
    let isPrimary: Bool
}
#endif
