import HolmKit
import SwiftUI

/// Shared island hub listing installed seed islands and custom Shaper-generated islands.
public struct HolmHubListView: View {
    @Bindable public var appModel: HolmAppModel
    public let onSelectIsland: ((String) -> Void)?

    public init(appModel: HolmAppModel, onSelectIsland: ((String) -> Void)? = nil) {
        self.appModel = appModel
        self.onSelectIsland = onSelectIsland
    }

    private var isEnglish: Bool {
        appModel.appLanguage.isEnglish()
    }

    public var body: some View {
        #if os(iOS)
        List {
            islandsSection(interactiveLinks: true)
            actionsSection
        }
        .navigationTitle(isEnglish ? "Holm Islands" : "Holm 群岛")
        #else
        List(selection: macOSSidebarSelection) {
            islandsSection(interactiveLinks: false)
            macOSSidebarActionsSection
        }
        .navigationTitle(isEnglish ? "Holm Islands" : "Holm 群岛")
        #endif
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
        }
    }

    private var actionsSection: some View {
        Section(isEnglish ? "Create & Manage" : "创造与维护") {
            Button {
                Task { await appModel.openShaperForNewIsland() }
            } label: {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    Label(isEnglish ? "New Custom Island (AI)" : "新建自定义小岛 (AI)", systemImage: "sparkles")
                    Spacer(minLength: 4)
                    sidebarStatusIndicator(
                        status: appModel.shaperStatus(for: .newIsland),
                        isNewIsland: true
                    )
                }
            }

            Button {
                appModel.isSettingsPresented = true
            } label: {
                Label(isEnglish ? "Models & Providers" : "模型与渠道中心", systemImage: "cpu")
            }
        }
    }

    #if os(macOS)
    private var macOSSidebarActionsSection: some View {
        Section(isEnglish ? "Create & Manage" : "创造与维护") {
            macOSSidebarActionRow(
                title: isEnglish ? "New Island" : "新建小岛",
                systemImage: "sparkles",
                accessibilityLabel: isEnglish ? "New Custom Island (AI)" : "新建自定义小岛 (AI)",
                status: appModel.shaperStatus(for: .newIsland),
                isNewIsland: true
            )
            .accessibilityHint(isEnglish ? "Open Shaper to create a new island" : "打开 Shaper 新建小岛流程")
            .tag(HolmSidebarSelection.newIsland)

            Button {
                appModel.isSettingsPresented = true
            } label: {
                macOSSidebarActionRow(
                    title: isEnglish ? "Models & Providers" : "模型与渠道中心",
                    systemImage: "cpu",
                    accessibilityLabel: isEnglish ? "Models & Providers" : "模型与渠道中心",
                    status: .idle,
                    isNewIsland: false
                )
            }
            .buttonStyle(.plain)
            .selectionDisabled(true)
            .accessibilityHint(isEnglish ? "Open Models & Providers settings" : "打开模型与渠道中心")
        }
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
                Text(isEnglish ? "Preview ready" : "预览就绪")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(Color.accentColor)
                    .lineLimit(1)
            }
        case .attention:
            Circle()
                .fill(DesignTokens.toneColor(.warning))
                .frame(width: 7, height: 7)
                .accessibilityLabel(isEnglish ? "Needs attention" : "需要留意")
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
