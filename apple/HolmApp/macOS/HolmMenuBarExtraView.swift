#if os(macOS)
import HolmKit
import SwiftUI

/// macOS `MenuBarExtra(.window)` popover displaying the pinned island's key metrics,
/// quick action chips / primary toggle button, island pin selector, and main window launcher.
public struct HolmMenuBarExtraView: View {
    @Bindable public var appModel: HolmAppModel
    @Environment(\.openWindow) private var openWindow

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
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
                let chips = extractQuickChips(from: snapshot.arena)
                let quickButton = extractPrimaryQuickButton(from: snapshot.arena)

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

                if !chips.isEmpty || quickButton != nil {
                    VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                        if !chips.isEmpty {
                            FlowWrapChipsView(chips: chips, accent: accent) { invocation in
                                triggerQuickAction(invocation)
                            }
                        }

                        if let quickButton {
                            Button {
                                triggerQuickAction(quickButton.action)
                            } label: {
                                HStack(spacing: 6) {
                                    if let icon = quickButton.icon {
                                        Image(systemName: IconRegistry.symbolName(for: icon))
                                    }
                                    Text(quickButton.label)
                                }
                                .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(accent)
                            .controlSize(.small)
                        }
                    }
                }

                Divider()
            } else {
                VStack(spacing: DesignTokens.Spacing.sm) {
                    ProgressView()
                        .controlSize(.small)
                    Text("正在同步小岛状态...")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, minHeight: 88)
            }

            footerView
        }
        .padding(DesignTokens.Spacing.md)
        .frame(width: 320)
        .onAppear {
            if appModel.menuBarSnapshot == nil {
                Task {
                    await appModel.refreshMenuBarSnapshot()
                }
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
                }
                .font(.caption2.monospacedDigit())
                .foregroundStyle(.secondary)
            }

            Spacer(minLength: 4)

            Menu {
                Picker("钉选小岛", selection: pinnedIslandSelection) {
                    Text("跟随当前主窗口小岛").tag("")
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
            .help("切换菜单栏钉选小岛")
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
                Label("打开 Holm 主窗口", systemImage: "macwindow")
                    .font(.caption.weight(.medium))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)

            Spacer()

            Button {
                appModel.isMenuBarEnabled = false
            } label: {
                Text("隐藏图标")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            .help("隐藏菜单栏图标（可随时在主窗口 ⌘, 设置中重新开启）")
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
                if result.count == 4 {
                    break
                }
            }
        }
        return result
    }

    private func extractQuickChips(from arena: ResolvedArena) -> [ChipItemProps] {
        var result: [ChipItemProps] = []
        for node in arena.nodes {
            if case .actionChips = node.kind {
                for child in arena.children(of: node) {
                    if case let .chipItem(props) = child.kind {
                        result.append(props)
                    }
                }
            }
        }
        return result
    }

    private func extractPrimaryQuickButton(from arena: ResolvedArena) -> ButtonProps? {
        for node in arena.nodes {
            if case let .button(props) = node.kind,
               props.variant != .destructive,
               !props.disabled {
                return props
            }
        }
        return nil
    }
}

private struct FlowWrapChipsView: View {
    let chips: [ChipItemProps]
    let accent: Color
    let onTap: (ActionInvocation) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: DesignTokens.Spacing.xs) {
                ForEach(Array(chips.enumerated()), id: \.offset) { _, chip in
                    let tone = DesignTokens.toneColor(chip.tone, accent: accent)
                    Button {
                        onTap(chip.action)
                    } label: {
                        HStack(spacing: 4) {
                            if let icon = chip.icon {
                                Image(systemName: IconRegistry.symbolName(for: icon))
                                    .font(.caption2)
                            }
                            Text(chip.label)
                                .font(.caption.weight(.medium))
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(
                            chip.selected ? tone : tone.opacity(0.12),
                            in: Capsule()
                        )
                        .foregroundStyle(chip.selected ? Color.white : tone)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.vertical, 2)
        }
    }
}
#endif
