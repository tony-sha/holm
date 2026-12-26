import SwiftUI

/// Compact 1-second model & profile switcher capsule placed in macOS/iOS toolbars
/// and the Shaper panel header.
public struct ModelQuickSwitcher: View {
    @Bindable public var store: ModelHubStore
    public let compact: Bool
    /// When true the capsule may shrink below its ideal width and tail-truncate the model title
    /// instead of forcing the surrounding row to overflow. Defaults to false so toolbar call sites
    /// keep their intrinsic-size behavior.
    public let allowsTitleTruncation: Bool
    public let onOpenSettings: () -> Void

    public init(
        store: ModelHubStore,
        compact: Bool = false,
        allowsTitleTruncation: Bool = false,
        onOpenSettings: @escaping () -> Void
    ) {
        self.store = store
        self.compact = compact
        self.allowsTitleTruncation = allowsTitleTruncation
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

    nonisolated public static func shouldShowReconnectAction(
        activeProfile: ModelProfile?,
        readiness: ReadinessState
    ) -> Bool {
        guard activeProfile != nil else { return false }
        switch readiness {
        case .offline, .error:
            return true
        case .ready, .probing, .unconfigured:
            return false
        }
    }

    public var body: some View {
        Menu {
            if Self.shouldShowReconnectAction(activeProfile: activeProfile, readiness: activeReadiness) {
                Button {
                    Task {
                        await store.reconnectActiveProfile()
                    }
                } label: {
                    Label(
                        HolmKitL10n.isEnglish() ? "Reconnect" : "重新连接",
                        systemImage: "arrow.clockwise"
                    )
                }
                .disabled(store.isDiscovering)

                Divider()
            }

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
                        Text(active.providerId == "local_gateway" ? "本机网关暂无可用模型" : "本机暂无已拉取模型，请先运行 ollama pull")
                    }
                }
            }

            Divider()

            Button {
                onOpenSettings()
            } label: {
                Label("打开 AI 设置…", systemImage: "slider.horizontal.3")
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
                    .frame(minWidth: 0)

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
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        // Fixed horizontal size keeps toolbar capsules at intrinsic width; when truncation is
        // allowed the menu must be compressible so its title ellipsizes instead of squeezing neighbors.
        .fixedSize(horizontal: !allowsTitleTruncation, vertical: false)
        #endif
        .help("切换模型配置或打开 AI 设置")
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

/// Compact reasoning-depth capsule placed next to `ModelQuickSwitcher` in toolbars and Shaper headers.
///
/// Strictly follows Design v2 Pillar B §3.3:
/// - State 1 (`explicitLevels`): displays current level or provider default and lists exact vendor levels.
/// - State 2 (`booleanToggle`): displays compact thinking toggle (`默认` / `开` / `关`).
/// - State 3 (`unsupportedOrOmitted` or `nil`): completely hidden (`EmptyView`) for zero visual noise.
public struct ReasoningEffortPill: View {
    @Bindable public var store: ModelHubStore
    public let compact: Bool

    public init(store: ModelHubStore, compact: Bool = true) {
        self.store = store
        self.compact = compact
    }

    nonisolated public static func isVisible(for capability: ModelReasoningCapability?) -> Bool {
        capability?.isConfigurable == true
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    private var activeCapability: ModelReasoningCapability? {
        store.activeReasoningCapability()
    }

    private var currentEffort: String? {
        guard let active = store.activeProfile else { return nil }
        let trimmedModel = active.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedModel.isEmpty else { return nil }
        let val = active.reasoningEffortByModel[trimmedModel]?.trimmingCharacters(in: .whitespacesAndNewlines)
        return (val?.isEmpty == false) ? val : nil
    }

    public var body: some View {
        if let capability = activeCapability, Self.isVisible(for: capability) {
            Menu {
                menuContent(for: capability)
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "brain")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(currentEffort == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(Color.accentColor))

                    Text(pillTitle(for: capability))
                        .font(compact ? .caption.weight(.medium) : .subheadline.weight(.medium))
                        .lineLimit(1)

                    Image(systemName: "chevron.down")
                        .font(.system(size: 9, weight: .semibold))
                        .foregroundStyle(.secondary)
                }
                .padding(.horizontal, compact ? 8 : 10)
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
            .buttonStyle(.plain)
            .menuIndicator(.hidden)
            .fixedSize(horizontal: true, vertical: false)
            #endif
            .help(isEnglish ? "Adjust model thinking depth" : "调整当前模型思考深度")
            .accessibilityLabel(isEnglish ? "Thinking depth" : "思考深度")
        }
    }

    @ViewBuilder
    private func menuContent(for capability: ModelReasoningCapability) -> some View {
        let selected = currentEffort

        Button {
            store.setActiveReasoningEffort(nil)
        } label: {
            let prefix = selected == nil ? "✓ " : ""
            Text("\(prefix)\(isEnglish ? "Default (Provider)" : "默认（跟随厂商）")")
        }

        Divider()

        switch capability.support {
        case .explicitLevels:
            ForEach(capability.availableLevels, id: \.self) { level in
                Button {
                    store.setActiveReasoningEffort(level)
                } label: {
                    let prefix = selected == level ? "✓ " : ""
                    let display = ModelReasoningCapability.localizedDisplayName(forLevel: level, isEnglish: isEnglish)
                    Text("\(prefix)\(display)")
                }
            }

        case .booleanToggle:
            if capability.parameterStyle == .openAiReasoningEffort {
                Button {
                    store.setActiveReasoningEffort(ModelReasoningCapability.booleanOnToken)
                } label: {
                    let prefix = selected == ModelReasoningCapability.booleanOnToken ? "✓ " : ""
                    Text("\(prefix)\(isEnglish ? "Enable Reasoning" : "开启推理")")
                }
                ForEach(ModelReasoningCapability.providerDeclaredEffortFallbackLevels, id: \.self) { level in
                    Button {
                        store.setActiveReasoningEffort(level)
                    } label: {
                        let prefix = selected == level ? "✓ " : ""
                        let display = ModelReasoningCapability.localizedDisplayName(forLevel: level, isEnglish: isEnglish)
                        Text("\(prefix)\(display)")
                    }
                }
            } else {
                Button {
                    store.setActiveReasoningEffort(ModelReasoningCapability.booleanOnToken)
                } label: {
                    let prefix = selected == ModelReasoningCapability.booleanOnToken ? "✓ " : ""
                    Text("\(prefix)\(isEnglish ? "Thinking On" : "开启思考")")
                }
                Button {
                    store.setActiveReasoningEffort(ModelReasoningCapability.booleanOffToken)
                } label: {
                    let prefix = selected == ModelReasoningCapability.booleanOffToken ? "✓ " : ""
                    Text("\(prefix)\(isEnglish ? "Thinking Off" : "关闭思考")")
                }
            }

        case .unsupportedOrOmitted:
            EmptyView()
        }
    }

    private func pillTitle(for capability: ModelReasoningCapability) -> String {
        switch capability.support {
        case .explicitLevels:
            guard let selected = currentEffort else {
                return isEnglish ? "Default" : "默认"
            }
            return ModelReasoningCapability.localizedDisplayName(forLevel: selected, isEnglish: isEnglish)

        case .booleanToggle:
            guard let selected = currentEffort else {
                return isEnglish ? "Think: Auto" : "思考：默认"
            }
            if selected == ModelReasoningCapability.booleanOnToken {
                return isEnglish ? "Think: On" : "思考：开"
            }
            if selected == ModelReasoningCapability.booleanOffToken {
                return isEnglish ? "Think: Off" : "思考：关"
            }
            return ModelReasoningCapability.localizedDisplayName(forLevel: selected, isEnglish: isEnglish)

        case .unsupportedOrOmitted:
            return ""
        }
    }
}
