import SwiftUI

/// Management view for viewing, enabling, and revoking device-local cross-island write grants.
public struct CrossIslandGrantsView: View {
    public let grants: [CrossIslandGrantRecord]
    public let islandNames: [String: String]
    public let filterSourceIslandId: String?
    public let onToggleGrant: (_ grant: CrossIslandGrantRecord, _ enabled: Bool) -> Void
    public let onAddLinkToCurrentIsland: (() -> Void)?
    public let onCreateCrossIslandDashboard: (() -> Void)?
    public let onClose: (() -> Void)?

    public init(
        grants: [CrossIslandGrantRecord],
        islandNames: [String: String] = [:],
        filterSourceIslandId: String? = nil,
        onToggleGrant: @escaping (_ grant: CrossIslandGrantRecord, _ enabled: Bool) -> Void,
        onAddLinkToCurrentIsland: (() -> Void)? = nil,
        onCreateCrossIslandDashboard: (() -> Void)? = nil,
        onClose: (() -> Void)? = nil
    ) {
        self.grants = grants
        self.islandNames = islandNames
        self.filterSourceIslandId = filterSourceIslandId
        self.onToggleGrant = onToggleGrant
        self.onAddLinkToCurrentIsland = onAddLinkToCurrentIsland
        self.onCreateCrossIslandDashboard = onCreateCrossIslandDashboard
        self.onClose = onClose
    }

    private var visibleGrants: [CrossIslandGrantRecord] {
        guard let filterSourceIslandId else { return grants }
        return grants.filter { $0.sourceIslandId == filterSourceIslandId }
    }

    public var body: some View {
        let isEnglish = HolmKitL10n.isEnglish()
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(isEnglish ? "Cross-Island Links & Permissions" : "跨岛联动与权限")
                        .font(.headline)
                    Text(
                        isEnglish
                            ? "Local-only write permissions. Revoking takes effect immediately."
                            : "跨岛写权限仅保存在本机，撤销后立即生效且永不同步。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                Spacer()
                if let onClose {
                    Button(isEnglish ? "Done" : "完成", action: onClose)
                        .buttonStyle(.bordered)
                        .controlSize(.small)
                }
            }
            .padding(DesignTokens.Spacing.lg)

            Divider()

            if visibleGrants.isEmpty {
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
            } else {
                ScrollView {
                    LazyVStack(spacing: DesignTokens.Spacing.sm) {
                        ForEach(visibleGrants) { grant in
                            grantRow(grant, isEnglish: isEnglish)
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
                    Image(systemName: "arrow.right")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                    Text(targetName)
                        .font(.subheadline.weight(.medium))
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
