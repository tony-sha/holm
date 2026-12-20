import SwiftUI

/// Docked bottom banner below the Shadow-DB Ghost preview Arena allowing users to inspect
/// real data, hold-to-compare against the original island view, and apply or discard changes.
public struct GhostPreviewBanner: View {
    public let summary: String
    public let changeItems: [ChangeSummaryItem]
    public let canCompareOriginal: Bool
    public let isCompareLocked: Bool
    public let refinementRound: UInt32
    public let onHoldComparingChanged: ((Bool) -> Void)?
    public let onToggleCompareLock: (() -> Void)?
    public let onApply: () -> Void
    public let onDiscard: () -> Void

    @State private var isHoldComparing: Bool = false

    public init(
        summary: String,
        changeItems: [ChangeSummaryItem],
        canCompareOriginal: Bool = false,
        isCompareLocked: Bool = false,
        refinementRound: UInt32 = 0,
        onHoldComparingChanged: ((Bool) -> Void)? = nil,
        onToggleCompareLock: (() -> Void)? = nil,
        onApply: @escaping () -> Void,
        onDiscard: @escaping () -> Void
    ) {
        self.summary = summary
        self.changeItems = changeItems
        self.canCompareOriginal = canCompareOriginal
        self.isCompareLocked = isCompareLocked
        self.refinementRound = refinementRound
        self.onHoldComparingChanged = onHoldComparingChanged
        self.onToggleCompareLock = onToggleCompareLock
        self.onApply = onApply
        self.onDiscard = onDiscard
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .center, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "theatermasks.fill")
                    .foregroundStyle(.indigo)

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text("Ghost 沙箱真实数据预览")
                            .font(.subheadline.weight(.semibold))
                        if refinementRound > 0 {
                            Text("第 \(refinementRound + 1) 轮")
                                .font(.caption2.weight(.semibold))
                                .padding(.horizontal, 6)
                                .padding(.vertical, 1)
                                .background(Color.indigo.opacity(0.16), in: Capsule())
                                .foregroundStyle(.indigo)
                        }
                    }
                    Text(summary)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                Spacer(minLength: 8)

                if canCompareOriginal {
                    holdToCompareControl

                    Button {
                        onToggleCompareLock?()
                    } label: {
                        Image(systemName: isCompareLocked ? "lock.fill" : "lock.open")
                            .font(.caption)
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .tint(isCompareLocked ? .indigo : nil)
                    .help(isCompareLocked ? "取消锁定原版对照" : "锁定对比原版视图")
                    .accessibilityLabel(isCompareLocked ? "取消锁定原版对照" : "锁定对比原版视图")
                }

                Button("放弃", action: onDiscard)
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                Button("应用新版本", action: onApply)
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .tint(.indigo)
            }

            if !changeItems.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        ForEach(changeItems) { item in
                            ChangeSummaryRow(item: item)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: 8))
                        }
                    }
                }
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(Color.indigo.opacity(0.1), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(Color.indigo.opacity(0.3), lineWidth: 1)
        )
        .padding(.horizontal, DesignTokens.Spacing.md)
        .padding(.vertical, DesignTokens.Spacing.sm)
        .onChange(of: canCompareOriginal) { _, canCompare in
            if !canCompare && isHoldComparing {
                isHoldComparing = false
                onHoldComparingChanged?(false)
            }
        }
        .onDisappear {
            if isHoldComparing {
                isHoldComparing = false
                onHoldComparingChanged?(false)
            }
        }
    }

    private var holdToCompareControl: some View {
        HStack(spacing: 5) {
            Image(systemName: isHoldComparing ? "eye.fill" : "eye")
            Text("按住对比原版")
        }
        .font(.caption.weight(.medium))
        .foregroundStyle(isHoldComparing ? .white : .indigo)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(
            isHoldComparing ? Color.indigo : DesignTokens.cardBackground,
            in: Capsule()
        )
        .overlay(
            Capsule()
                .strokeBorder(Color.indigo.opacity(0.35), lineWidth: 1)
        )
        .contentShape(Capsule())
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { _ in
                    if !isHoldComparing {
                        isHoldComparing = true
                        onHoldComparingChanged?(true)
                    }
                }
                .onEnded { _ in
                    if isHoldComparing {
                        isHoldComparing = false
                        onHoldComparingChanged?(false)
                    }
                }
        )
        .accessibilityElement(children: .combine)
        .accessibilityLabel("按住对比原版")
        .accessibilityAddTraits(.isButton)
        .help("按住切换为原版视图，松手恢复 Ghost 预览")
    }
}
