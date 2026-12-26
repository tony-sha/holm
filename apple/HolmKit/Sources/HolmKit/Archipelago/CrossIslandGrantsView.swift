import SwiftUI

/// Authorization state of a single recognized cross-island link's write capability.
public enum CrossIslandLinkAuthorizationState: Equatable, Sendable {
    /// Read-only query or navigation: no grant is ever required.
    case notRequired
    /// An active local grant row matches `(source, target, capability)`.
    case active(CrossIslandGrantRecord)
    /// A matching grant row exists but has been revoked.
    case revoked(CrossIslandGrantRecord)
    /// No grant row exists yet.
    case missing
}

/// Action offered for a recognized link row.
public enum CrossIslandLinkRowAction: Equatable, Sendable {
    case none
    case authorize
    case reauthorize
    case revoke
}

/// Management view for recognized cross-island links and device-local write grants.
public struct CrossIslandGrantsView: View {
    public let grants: [CrossIslandGrantRecord]
    /// Links recognized from each island's current head IR.
    public let links: [CrossIslandLinkRecord]
    /// Read failure message; when non-nil the last cached lists remain visible.
    public let loadError: String?
    public let islandNames: [String: String]
    public let filterSourceIslandId: String?
    public let onToggleGrant: (_ grant: CrossIslandGrantRecord, _ enabled: Bool) -> Void
    /// Direct grant/revoke from a recognized write link. Optional so older callers/tests keep compiling.
    public let onSetGrant: (
        (_ sourceIslandId: String,
         _ targetIslandId: String,
         _ capability: CrossIslandCapability,
         _ enabled: Bool,
         _ note: String?) -> Void
    )?
    public let onAddLinkToCurrentIsland: (() -> Void)?
    public let onCreateCrossIslandDashboard: (() -> Void)?
    public let onClose: (() -> Void)?

    public init(
        grants: [CrossIslandGrantRecord],
        islandNames: [String: String] = [:],
        filterSourceIslandId: String? = nil,
        onToggleGrant: @escaping (_ grant: CrossIslandGrantRecord, _ enabled: Bool) -> Void,
        links: [CrossIslandLinkRecord] = [],
        loadError: String? = nil,
        onSetGrant: (
            (_ sourceIslandId: String,
             _ targetIslandId: String,
             _ capability: CrossIslandCapability,
             _ enabled: Bool,
             _ note: String?) -> Void
        )? = nil,
        onAddLinkToCurrentIsland: (() -> Void)? = nil,
        onCreateCrossIslandDashboard: (() -> Void)? = nil,
        onClose: (() -> Void)? = nil
    ) {
        self.grants = grants
        self.links = links
        self.loadError = loadError
        self.islandNames = islandNames
        self.filterSourceIslandId = filterSourceIslandId
        self.onToggleGrant = onToggleGrant
        self.onSetGrant = onSetGrant
        self.onAddLinkToCurrentIsland = onAddLinkToCurrentIsland
        self.onCreateCrossIslandDashboard = onCreateCrossIslandDashboard
        self.onClose = onClose
    }

    var visibleGrants: [CrossIslandGrantRecord] {
        guard let filterSourceIslandId else { return grants }
        return grants.filter { $0.sourceIslandId == filterSourceIslandId }
    }

    var visibleLinks: [CrossIslandLinkRecord] {
        guard let filterSourceIslandId else { return links }
        return links.filter { $0.sourceIslandId == filterSourceIslandId }
    }

    var showsEmptyState: Bool {
        visibleLinks.isEmpty && visibleGrants.isEmpty && loadError == nil
    }

    public var body: some View {
        let isEnglish = HolmKitL10n.isEnglish()
        VStack(alignment: .leading, spacing: 0) {
            header(isEnglish: isEnglish)

            Divider()

            if showsEmptyState {
                emptyState(isEnglish: isEnglish)
            } else {
                ScrollView {
                    // VStack (not LazyVStack): the list is a bounded aggregate of
                    // head-IR links plus device-local grants, and every row must be
                    // materialized for VoiceOver and deterministic bitmap evidence.
                    VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
                        if let loadError, !loadError.isEmpty {
                            errorBanner(loadError, isEnglish: isEnglish)
                        }

                        if !visibleLinks.isEmpty {
                            sectionTitle(
                                isEnglish ? "Recognized cross-island links" : "已识别的跨岛联动",
                                count: visibleLinks.count
                            )
                            ForEach(visibleLinks) { link in
                                linkRow(link, isEnglish: isEnglish)
                            }
                        }

                        if !visibleGrants.isEmpty {
                            sectionTitle(
                                isEnglish ? "Write permission records" : "写入授权记录",
                                count: visibleGrants.count
                            )
                            ForEach(visibleGrants) { grant in
                                grantRow(grant, isEnglish: isEnglish)
                            }
                        }
                    }
                    .padding(DesignTokens.Spacing.lg)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 460, minHeight: 320)
        #endif
        .background(DesignTokens.surfaceBackground)
    }

    // MARK: - Header / states

    private func header(isEnglish: Bool) -> some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text(isEnglish ? "Cross-Island Links & Permissions" : "跨岛联动与权限")
                    .font(.headline)
                Text(
                    isEnglish
                        ? "Links are detected from each island's current version. Write permissions stay on this device, revoke immediately and never sync."
                        : "联动从各岛当前版本识别；写权限仅保存在本机，撤销后立即生效且永不同步。"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            }
            Spacer()
            if let onClose {
                Button(isEnglish ? "Done" : "完成", action: onClose)
                    .buttonStyle(.bordered)
                    .controlSize(.small)
            }
        }
        .padding(DesignTokens.Spacing.lg)
    }

    private func sectionTitle(_ title: String, count: Int) -> some View {
        HStack(spacing: DesignTokens.Spacing.xs) {
            Text(title)
                .font(.subheadline.weight(.semibold))
            Text("\(count)")
                .font(.caption2.weight(.semibold))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 6)
                .padding(.vertical, 1)
                .background(Color.secondary.opacity(0.12), in: Capsule())
        }
        .padding(.top, DesignTokens.Spacing.xs)
    }

    private func errorBanner(_ message: String, isEnglish: Bool) -> some View {
        HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.subheadline)
                .foregroundStyle(.orange)
            VStack(alignment: .leading, spacing: 2) {
                Text(isEnglish ? "Could not refresh links" : "无法刷新跨岛联动")
                    .font(.caption.weight(.semibold))
                Text(message)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .padding(DesignTokens.Spacing.md)
        .background(Color.orange.opacity(0.10), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(Color.orange.opacity(0.35), lineWidth: 1)
        )
    }

    private func emptyState(isEnglish: Bool) -> some View {
        ContentUnavailableView {
            Label(
                isEnglish ? "No Cross-Island Links Yet" : "还没有跨岛联动",
                systemImage: "link.circle"
            )
        } description: {
            Text(
                isEnglish
                    ? "Read-only summaries and links work without permission. Holm always asks before one island writes to another."
                    : "只读汇总与跳转无需授权。任何小岛要写入另一座小岛时，都会先请你确认。"
            )
        } actions: {
            if onAddLinkToCurrentIsland != nil || onCreateCrossIslandDashboard != nil {
                VStack(spacing: DesignTokens.Spacing.sm) {
                    if let onAddLinkToCurrentIsland {
                        Button(action: onAddLinkToCurrentIsland) {
                            Label(
                                isEnglish ? "Add Link with AI" : "用 AI 给当前小岛加联动",
                                systemImage: "sparkles"
                            )
                        }
                        .buttonStyle(.borderedProminent)
                    }
                    if let onCreateCrossIslandDashboard {
                        Button(action: onCreateCrossIslandDashboard) {
                            Label(
                                isEnglish ? "New Cross-Island Overview" : "新建跨岛今日总览",
                                systemImage: "square.grid.2x2"
                            )
                        }
                        .buttonStyle(.bordered)
                    }
                }
                .padding(.top, DesignTokens.Spacing.xs)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(DesignTokens.Spacing.xl)
    }

    // MARK: - Recognized link row

    func matchingGrant(for link: CrossIslandLinkRecord) -> CrossIslandGrantRecord? {
        guard let capability = link.capability else { return nil }
        return grants.first {
            $0.sourceIslandId == link.sourceIslandId
                && $0.targetIslandId == link.targetIslandId
                && $0.capability == capability
        }
    }

    func authorizationState(for link: CrossIslandLinkRecord) -> CrossIslandLinkAuthorizationState {
        guard link.requiresGrant else { return .notRequired }
        guard let grant = matchingGrant(for: link) else { return .missing }
        return grant.isActive ? .active(grant) : .revoked(grant)
    }

    func rowAction(for link: CrossIslandLinkRecord) -> CrossIslandLinkRowAction {
        switch authorizationState(for: link) {
        case .notRequired:
            return .none
        case .active:
            return .revoke
        case .revoked:
            return .reauthorize
        case .missing:
            return .authorize
        }
    }

    /// Note used when authorizing from a link: the existing grant note wins,
    /// otherwise the first structural subject, otherwise nil.
    func authorizationNote(for link: CrossIslandLinkRecord) -> String? {
        if let note = matchingGrant(for: link)?.note?.trimmingCharacters(in: .whitespacesAndNewlines),
           !note.isEmpty {
            return note
        }
        return link.targetSubjects.first
    }

    private func linkRow(_ link: CrossIslandLinkRecord, isEnglish: Bool) -> some View {
        let sourceName = islandNames[link.sourceIslandId] ?? link.sourceIslandId
        let targetName = islandNames[link.targetIslandId] ?? link.targetIslandId
        let state = authorizationState(for: link)
        let action = rowAction(for: link)

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .top, spacing: DesignTokens.Spacing.md) {
                Image(systemName: link.kind.systemImage)
                    .font(.subheadline)
                    .foregroundStyle(link.requiresGrant ? Color.accentColor : Color.secondary)
                    .frame(width: 24)
                    .padding(.top, 2)

                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: DesignTokens.Spacing.xs) {
                        Text(sourceName)
                            .font(.subheadline.weight(.medium))
                            .lineLimit(1)
                        Image(systemName: "arrow.right")
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                        Text(targetName)
                            .font(.subheadline.weight(.medium))
                            .lineLimit(1)
                    }

                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Text(link.kind.localizedTitle(isEnglish: isEnglish))
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(
                                (link.requiresGrant ? Color.accentColor : Color.secondary).opacity(0.12),
                                in: Capsule()
                            )
                        Text(link.kind.localizedSummary(isEnglish: isEnglish))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                            .fixedSize(horizontal: false, vertical: true)
                    }

                    subjectAndCountLine(link, isEnglish: isEnglish)
                }

                Spacer(minLength: DesignTokens.Spacing.xs)

                linkActionButton(link, action: action, isEnglish: isEnglish)
            }

            authorizationStatusLine(state, isEnglish: isEnglish)
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            DesignTokens.cardBackground,
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    @ViewBuilder
    private func subjectAndCountLine(_ link: CrossIslandLinkRecord, isEnglish: Bool) -> some View {
        let countText = isEnglish
            ? "\(link.referenceCount) reference\(link.referenceCount == 1 ? "" : "s")"
            : "出现 \(link.referenceCount) 次"
        if link.targetSubjects.isEmpty {
            Text(countText)
                .font(.caption2)
                .foregroundStyle(.tertiary)
        } else {
            HStack(alignment: .top, spacing: 4) {
                Text(isEnglish ? "Targets" : "对象")
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
                Text(link.targetSubjects.joined(separator: isEnglish ? ", " : "、"))
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                Text("·")
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
                Text(countText)
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
            }
        }
    }

    @ViewBuilder
    private func authorizationStatusLine(
        _ state: CrossIslandLinkAuthorizationState,
        isEnglish: Bool
    ) -> some View {
        switch state {
        case .notRequired:
            statusPill(
                isEnglish ? "No permission needed" : "无需授权",
                color: .secondary,
                systemImage: "checkmark.shield"
            )
        case .active:
            statusPill(
                isEnglish ? "Authorized" : "已授权",
                color: .green,
                systemImage: "checkmark.circle.fill"
            )
        case .revoked:
            statusPill(
                isEnglish ? "Authorization revoked" : "授权已撤销",
                color: .orange,
                systemImage: "minus.circle.fill"
            )
        case .missing:
            statusPill(
                isEnglish ? "Authorization needed" : "需要授权",
                color: .orange,
                systemImage: "exclamationmark.circle"
            )
        }
    }

    private func statusPill(_ text: String, color: Color, systemImage: String) -> some View {
        HStack(spacing: 4) {
            Image(systemName: systemImage)
                .font(.caption2)
            Text(text)
                .font(.caption2.weight(.medium))
        }
        .foregroundStyle(color)
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .background(color.opacity(0.12), in: Capsule())
    }

    @ViewBuilder
    private func linkActionButton(
        _ link: CrossIslandLinkRecord,
        action: CrossIslandLinkRowAction,
        isEnglish: Bool
    ) -> some View {
        switch action {
        case .none:
            EmptyView()
        case .revoke:
            Button(isEnglish ? "Revoke" : "撤销", role: .destructive) {
                revokeLink(link)
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        case .authorize:
            Button(isEnglish ? "Authorize" : "授权") {
                authorizeLink(link)
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
        case .reauthorize:
            Button(isEnglish ? "Authorize again" : "重新授权") {
                authorizeLink(link)
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
    }

    private func authorizeLink(_ link: CrossIslandLinkRecord) {
        guard let capability = link.capability else { return }
        let note = authorizationNote(for: link)
        if let onSetGrant {
            onSetGrant(link.sourceIslandId, link.targetIslandId, capability, true, note)
        } else if let grant = matchingGrant(for: link) {
            onToggleGrant(grant, true)
        }
    }

    private func revokeLink(_ link: CrossIslandLinkRecord) {
        guard let capability = link.capability else { return }
        let note = matchingGrant(for: link)?.note
        if let onSetGrant {
            onSetGrant(link.sourceIslandId, link.targetIslandId, capability, false, note)
        } else if let grant = matchingGrant(for: link) {
            onToggleGrant(grant, false)
        }
    }

    // MARK: - Historical grant row

    private func grantRow(_ grant: CrossIslandGrantRecord, isEnglish: Bool) -> some View {
        let sourceName = islandNames[grant.sourceIslandId] ?? grant.sourceIslandId
        let targetName = islandNames[grant.targetIslandId] ?? grant.targetIslandId
        return HStack(spacing: DesignTokens.Spacing.md) {
            Image(systemName: grant.capability.systemImage)
                .font(.subheadline)
                .foregroundStyle(grant.isActive ? Color.accentColor : Color.secondary)
                .frame(width: 24)

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: DesignTokens.Spacing.xs) {
                    Text(sourceName)
                        .font(.subheadline.weight(.medium))
                        .lineLimit(1)
                    Image(systemName: "arrow.right")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                    Text(targetName)
                        .font(.subheadline.weight(.medium))
                        .lineLimit(1)
                }

                HStack(spacing: DesignTokens.Spacing.sm) {
                    Text(grant.capability.localizedTitle(isEnglish: isEnglish))
                        .font(.caption)
                        .foregroundStyle(.secondary)

                    Text(
                        grant.isActive
                            ? (isEnglish ? "Active" : "已授权")
                            : (isEnglish ? "Revoked" : "已撤销")
                    )
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(grant.isActive ? Color.green : Color.secondary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(
                        (grant.isActive ? Color.green : Color.secondary).opacity(0.12),
                        in: Capsule()
                    )
                }

                if let note = grant.note, !note.isEmpty {
                    Text(note)
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                }
            }

            Spacer()

            Button(
                grant.isActive
                    ? (isEnglish ? "Revoke" : "撤销")
                    : (isEnglish ? "Restore" : "重新授权"),
                role: grant.isActive ? .destructive : nil
            ) {
                onToggleGrant(grant, !grant.isActive)
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
        .padding(DesignTokens.Spacing.md)
        .background(
            DesignTokens.cardBackground,
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }
}
