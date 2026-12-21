import SwiftUI

/// Explicit authorization confirmation card/sheet shown when a cross-island write or action dispatch
/// is blocked by Holm's deny-by-default guard. Grants are device-local and revocable at any time.
public struct CrossIslandGrantPromptSheet: View {
    public let request: CrossIslandGrantRequest
    public let onAllow: () -> Void
    public let onDeny: () -> Void

    public init(
        request: CrossIslandGrantRequest,
        onAllow: @escaping () -> Void,
        onDeny: @escaping () -> Void
    ) {
        self.request = request
        self.onAllow = onAllow
        self.onDeny = onDeny
    }

    public var body: some View {
        let isEnglish = HolmKitL10n.isEnglish()
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.lg) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "shield.lefthalf.filled")
                    .font(.title2)
                    .foregroundStyle(Color.accentColor)
                VStack(alignment: .leading, spacing: 2) {
                    Text(isEnglish ? "Authorize Cross-Island Access" : "确认跨岛授权")
                        .font(.headline)
                    Text(isEnglish ? "Deny by default · revocable anytime" : "默认拒绝 · 可随时撤销")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            HStack(spacing: DesignTokens.Spacing.sm) {
                islandBadge(request.sourceIslandName)
                Image(systemName: "arrow.right")
                    .font(.caption.weight(.bold))
                    .foregroundStyle(.secondary)
                islandBadge(request.targetIslandName)
            }
            .padding(DesignTokens.Spacing.md)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                DesignTokens.cardBackground,
                in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
            )
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                    .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
            )

            VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
                Label(
                    request.capability.localizedTitle(isEnglish: isEnglish),
                    systemImage: request.capability.systemImage
                )
                .font(.subheadline.weight(.semibold))

                Text(request.capability.localizedSummary(isEnglish: isEnglish))
                    .font(.caption)
                    .foregroundStyle(.secondary)

                if let target = request.targetEntityOrAction, !target.isEmpty {
                    Text(
                        isEnglish
                            ? "Target: \(target)"
                            : "目标对象：\(target)"
                    )
                    .font(.caption.monospaced())
                    .foregroundStyle(.primary)
                }

                if !request.fieldNames.isEmpty {
                    Text(
                        isEnglish
                            ? "Fields: \(request.fieldNames.sorted().joined(separator: ", "))"
                            : "涉及字段：\(request.fieldNames.sorted().joined(separator: "、"))"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
            }

            VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                Label(
                    isEnglish
                        ? "Stored locally on this device only. Never synced over E2EE."
                        : "授权仅保存在本机 SQLite，永不跨设备同步。",
                    systemImage: "lock.fill"
                )
                .font(.caption2)
                .foregroundStyle(.secondary)

                if request.showSyncVersionNotice {
                    Label(
                        isEnglish
                            ? "Other devices need Holm v0.3.0 to sync this cross-island rule."
                            : "其他设备需升级到 Holm v0.3.0 以同步此跨岛规则。",
                        systemImage: "info.circle"
                    )
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
                }
            }

            HStack(spacing: DesignTokens.Spacing.md) {
                Button(role: .cancel, action: onDeny) {
                    Text(isEnglish ? "Not Now" : "暂不允许")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
                .keyboardShortcut(.cancelAction)

                Button(action: onAllow) {
                    Text(isEnglish ? "Allow" : "允许授权")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(DesignTokens.Spacing.xl)
        #if os(macOS)
        .frame(width: 420)
        #endif
    }

    private func islandBadge(_ name: String) -> some View {
        Text(name)
            .font(.subheadline.weight(.medium))
            .lineLimit(1)
            .padding(.horizontal, DesignTokens.Spacing.sm)
            .padding(.vertical, DesignTokens.Spacing.xs)
            .background(Color.accentColor.opacity(0.12), in: Capsule())
    }
}
