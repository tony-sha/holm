import SwiftUI

/// Compact 1-second model & profile switcher capsule placed in macOS/iOS toolbars
/// and the Shaper panel header.
public struct ModelQuickSwitcher: View {
    @Bindable public var store: ModelHubStore
    public let compact: Bool
    public let onOpenSettings: () -> Void

    public init(
        store: ModelHubStore,
        compact: Bool = false,
        onOpenSettings: @escaping () -> Void
    ) {
        self.store = store
        self.compact = compact
        self.onOpenSettings = onOpenSettings
    }

    private var activeProfile: ModelProfile? {
        store.activeProfile
    }

    private var activeReadiness: ReadinessState {
        store.activeReadiness
    }

    private var statusColor: Color {
        switch activeReadiness {
        case .ready:
            return DesignTokens.toneColor(.positive)
        case .offline:
            return DesignTokens.toneColor(.warning)
        case .error:
            return DesignTokens.toneColor(.critical)
        case .probing:
            return DesignTokens.toneColor(.accent)
        case .unconfigured:
            return .secondary
        }
    }

    private var capsuleTitle: String {
        guard let active = activeProfile else {
            return "未配置模型"
        }
        let cleanedModel = store.displayModelName(for: active)
        switch activeReadiness {
        case .offline:
            return compact ? "\(active.name) · 离线" : "\(active.name) · 离线"
        case .unconfigured:
            if active.modelId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                return compact ? "未指定模型" : "\(active.name) · 未指定模型"
            }
            return compact ? "未配置模型" : "\(active.name) · 未配置密钥"
        case .probing:
            return compact ? cleanedModel : "\(active.name) · 测试中"
        case .ready, .error:
            if compact {
                return cleanedModel
            }
            return "\(active.name) · \(cleanedModel)"
        }
    }

    private var unconfiguredEnvDiscoveries: [EnvKeyDiscovery] {
        store.discoverySnapshot.envKeys.filter { store.existingEnvProfile(for: $0) == nil }
    }

    private var unconfiguredLocalDiscoveries: [LocalServiceDiscovery] {
        store.discoverySnapshot.localServices.filter { store.existingLocalProfile(for: $0) == nil }
    }

    public var body: some View {
        Menu {
            // Section 1: Saved Profiles
            if !store.profiles.isEmpty {
                Section("已保存配置") {
                    ForEach(store.profiles) { profile in
                        Button {
                            store.switchActiveProfile(id: profile.id)
                        } label: {
                            let isActive = profile.id == store.activeProfileId
                            let modelLabel = store.displayModelName(for: profile)
                            let readiness = store.readinessByProfileId[profile.id] ?? .unconfigured
                            let prefix = isActive ? "✓ " : ""
                            let statusSuffix = profileStatusSuffix(readiness)
                            Text("\(prefix)\(profile.name) · \(modelLabel)\(statusSuffix)")
                        }
                    }
                }
            }

            // Section 2: Discovered Local Services & Env Keys not yet saved
            if !unconfiguredLocalDiscoveries.isEmpty || !unconfiguredEnvDiscoveries.isEmpty {
                Section("添加渠道（添加后需选择模型）") {
                    ForEach(unconfiguredLocalDiscoveries) { service in
                        Button {
                            _ = try? store.importLocalServiceAsProfile(service, preferredModelId: nil)
                        } label: {
                            let modelCount = service.models.count
                            let detail = modelCount > 0 ? "\(modelCount) 个模型" : "暂无模型"
                            Label("\(service.displayName)（\(detail)）", systemImage: "desktopcomputer")
                        }
                    }

                    ForEach(unconfiguredEnvDiscoveries) { envItem in
                        Button {
                            _ = try? store.importEnvDiscoveryAsProfile(envItem)
                        } label: {
                            Label("\(envItem.displayName) · \(envItem.maskedPreview)", systemImage: "terminal")
                        }
                    }
                }
            }

            // Section 3: Models for Active Profile (local discovered models for local providers, curated/remote for cloud)
            if let active = activeProfile {
                let modelOptions = quickSwitchModelOptions(for: active)
                if !modelOptions.isEmpty {
                    Section(active.isLocalProvider ? "本机可用模型" : "当前渠道模型快切") {
                        ForEach(modelOptions) { option in
                            Button {
                                if option.rawId != active.modelId {
                                    store.switchActiveModel(modelId: option.rawId)
                                }
                            } label: {
                                let prefix = option.rawId == active.modelId ? "✓ " : ""
                                let tagSuffix = option.providerTag.map { " · \($0)" } ?? ""
                                Text("\(prefix)\(option.displayName)\(tagSuffix) (\(option.tier.displayName))")
                            }
                        }
                    }
                } else if active.isLocalProvider {
                    Section("本机可用模型") {
                        Text(active.providerId == "magpie" ? "Magpie 本机网关暂无可用模型" : "本机暂无已拉取模型，请先运行 ollama pull")
                    }
                }
            }

            Divider()

            Button {
                onOpenSettings()
            } label: {
                Label("管理模型与渠道设置…", systemImage: "slider.horizontal.3")
            }
        } label: {
            HStack(spacing: 6) {
                Circle()
                    .fill(statusColor)
                    .frame(width: 7, height: 7)

                Text(capsuleTitle)
                    .font(compact ? .caption.weight(.medium) : .subheadline.weight(.medium))
                    .lineLimit(1)
                    .truncationMode(.tail)

                Image(systemName: "chevron.down")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, compact ? 9 : 11)
            .padding(.vertical, compact ? 4 : 5)
            .background(
                DesignTokens.cardBackground,
                in: RoundedRectangle(cornerRadius: DesignTokens.Radius.pill)
            )
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.pill)
                    .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
            )
        }
        #if os(macOS)
        .menuStyle(.borderlessButton)
        .fixedSize(horizontal: true, vertical: false)
        #endif
        .help("切换模型配置或打开模型与渠道中心")
    }

    private func profileStatusSuffix(_ readiness: ReadinessState) -> String {
        switch readiness {
        case .ready:
            return " ●"
        case .offline:
            return "（离线）"
        case .error:
            return "（异常）"
        case .unconfigured:
            return "（未配置）"
        case .probing:
            return "（测活中）"
        }
    }

    private func quickSwitchModelOptions(for profile: ModelProfile) -> [MergedModelOption] {
        let all = store.mergedModels(for: profile, searchQuery: "")
        if profile.isLocalProvider {
            return all
        }
        let recommended = all.filter { $0.isRecommended || $0.rawId == profile.modelId }
        let extras = all.filter { !$0.isRecommended && $0.rawId != profile.modelId }.prefix(6)
        return recommended + extras
    }
}
