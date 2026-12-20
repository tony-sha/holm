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
            ForEach(appModel.store.islands) { island in
                let displayIsland = SeedLocalizationOverlay.localizedSummary(
                    island,
                    language: appModel.appLanguage
                )
                if interactiveLinks {
                    NavigationLink(value: displayIsland.islandId) {
                        islandRowContent(displayIsland)
                    }
                } else {
                    islandRowContent(displayIsland)
                        .tag(HolmSidebarSelection.island(displayIsland.islandId))
                }
            }
        }
    }

    private var actionsSection: some View {
        Section(isEnglish ? "Create & Manage" : "创造与维护") {
            Button {
                Task { await appModel.openShaperForNewIsland() }
            } label: {
                Label(isEnglish ? "New Custom Island (AI)" : "新建自定义小岛 (AI)", systemImage: "sparkles")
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
                accessibilityLabel: isEnglish ? "New Custom Island (AI)" : "新建自定义小岛 (AI)"
            )
            .accessibilityHint(isEnglish ? "Open Shaper to create a new island" : "打开 Shaper 新建小岛流程")
            .tag(HolmSidebarSelection.newIsland)

            Button {
                appModel.isSettingsPresented = true
            } label: {
                macOSSidebarActionRow(
                    title: isEnglish ? "Models & Providers" : "模型与渠道中心",
                    systemImage: "cpu",
                    accessibilityLabel: isEnglish ? "Models & Providers" : "模型与渠道中心"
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
        accessibilityLabel: String
    ) -> some View {
        HStack(spacing: DesignTokens.Spacing.md) {
            Image(systemName: systemImage)
                .font(.body)
                .frame(width: 28, height: 28)

            Text(title)
                .font(.body)
                .lineLimit(1)

            Spacer(minLength: 0)
        }
        .frame(maxWidth: .infinity, minHeight: 32, alignment: .leading)
        .padding(.vertical, 2)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityLabel(accessibilityLabel)
    }
    #endif

    private func islandRowContent(_ island: IslandSummary) -> some View {
        HStack(spacing: DesignTokens.Spacing.md) {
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
                HStack(spacing: 6) {
                    Text("v\(island.schemaRev)")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                    Text("·")
                        .foregroundStyle(.secondary)
                    Text(isEnglish ? "\(island.recordCount) records" : "\(island.recordCount) 条记录")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
        .padding(.vertical, 2)
    }
}
