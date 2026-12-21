import Foundation
import SwiftUI

/// Flat Swift preview summary passed into `BlueprintClonePreviewView` before committing an import.
public struct BlueprintClonePreviewInfo: Sendable, Equatable {
    public let originalIslandId: String
    public let resolvedIslandId: String
    public let renamedDueToConflict: Bool
    public let islandName: String
    public let themeStyle: BlueprintThemeStyle
    public let entityCount: Int
    public let viewCount: Int
    public let reminderCount: Int
    public let crossIslandWriteCount: Int
    public let collidingLocalIslandIds: [String]
    public let strippedExternalKeys: [String]

    public init(
        originalIslandId: String,
        resolvedIslandId: String,
        renamedDueToConflict: Bool,
        islandName: String,
        themeStyle: BlueprintThemeStyle,
        entityCount: Int,
        viewCount: Int,
        reminderCount: Int,
        crossIslandWriteCount: Int = 0,
        collidingLocalIslandIds: [String] = [],
        strippedExternalKeys: [String] = []
    ) {
        self.originalIslandId = originalIslandId
        self.resolvedIslandId = resolvedIslandId
        self.renamedDueToConflict = renamedDueToConflict
        self.islandName = islandName
        self.themeStyle = themeStyle
        self.entityCount = entityCount
        self.viewCount = viewCount
        self.reminderCount = reminderCount
        self.crossIslandWriteCount = crossIslandWriteCount
        self.collidingLocalIslandIds = collidingLocalIslandIds
        self.strippedExternalKeys = strippedExternalKeys
    }
}

/// 1-second preview and safety confirmation view displayed when opening a `holm://` blueprint link.
public struct BlueprintClonePreviewView: View {
    public let preview: BlueprintClonePreviewInfo
    public let isEnglish: Bool
    public let onConfirm: () -> Void
    public let onCancel: () -> Void

    public init(
        preview: BlueprintClonePreviewInfo,
        isEnglish: Bool = false,
        onConfirm: @escaping () -> Void,
        onCancel: @escaping () -> Void
    ) {
        self.preview = preview
        self.isEnglish = isEnglish
        self.onConfirm = onConfirm
        self.onCancel = onCancel
    }

    public var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: DesignTokens.Spacing.lg) {
                VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
                    Text(preview.themeStyle.displayName(isEnglish: isEnglish))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(preview.themeStyle.posterPalette.accent)
                    Text(preview.islandName)
                        .font(.title2.weight(.bold))
                    Text(preview.resolvedIslandId)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                }

                HStack(spacing: DesignTokens.Spacing.md) {
                    summaryBadge(
                        title: isEnglish ? "Entities" : "实体",
                        value: "\(preview.entityCount)"
                    )
                    summaryBadge(
                        title: isEnglish ? "Views" : "视图",
                        value: "\(preview.viewCount)"
                    )
                    summaryBadge(
                        title: isEnglish ? "Reminders" : "提醒",
                        value: "\(preview.reminderCount)"
                    )
                }

                if preview.renamedDueToConflict {
                    warningBox(
                        icon: "arrow.triangle.branch",
                        text: isEnglish
                            ? "ID '\(preview.originalIslandId)' already exists locally. Importing as '\(preview.resolvedIslandId)'."
                            : "本地已存在 ID「\(preview.originalIslandId)」，将安全重命名为「\(preview.resolvedIslandId)」。"
                    )
                }

                if !preview.collidingLocalIslandIds.isEmpty {
                    warningBox(
                        icon: "exclamationmark.triangle.fill",
                        text: isEnglish
                            ? "References local island ID(s): \(preview.collidingLocalIslandIds.joined(separator: ", ")). All cross-island write permissions remain OFF."
                            : "引用了与本地重名的小岛：\(preview.collidingLocalIslandIds.joined(separator: "、"))。所有跨岛写权限默认关闭。"
                    )
                }

                HStack(spacing: DesignTokens.Spacing.sm) {
                    Image(systemName: "checkmark.shield.fill")
                        .foregroundStyle(DesignTokens.toneColor(.positive))
                    Text(
                        isEnglish
                            ? "Sanitized blueprint: 0 personal records, all embedded grants stripped."
                            : "已脱敏蓝图：0 个人记录，已剥离一切外部授权状态。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }

                Spacer(minLength: 0)

                HStack {
                    Button(isEnglish ? "Cancel" : "取消", action: onCancel)
                        .buttonStyle(.bordered)
                    Spacer()
                    Button(isEnglish ? "Clone Island" : "1 秒克隆小岛", action: onConfirm)
                        .buttonStyle(.borderedProminent)
                }
            }
            .padding(DesignTokens.Spacing.lg)
            .navigationTitle(isEnglish ? "Clone Blueprint" : "克隆蓝图")
        }
    }

    private func summaryBadge(title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title)
                .font(.caption)
                .foregroundStyle(.secondary)
            Text(value)
                .font(.headline.monospacedDigit())
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(DesignTokens.Spacing.md)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
    }

    private func warningBox(icon: String, text: String) -> some View {
        HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
            Image(systemName: icon)
                .foregroundStyle(DesignTokens.toneColor(.warning))
            Text(text)
                .font(.caption)
                .foregroundStyle(.primary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(DesignTokens.Spacing.md)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            DesignTokens.toneColor(.warning).opacity(0.10),
            in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
        )
    }
}
