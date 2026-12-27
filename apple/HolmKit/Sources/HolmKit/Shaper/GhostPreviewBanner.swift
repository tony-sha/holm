import SwiftUI

/// Deterministic 4-stage shaping progress used by Ghost / Shaper UI without layout shift.
public enum GhostShapeStage: Int, CaseIterable, Sendable, Equatable, Identifiable {
    case understandingIntent = 0
    case generatingStructure = 1
    case validatingGates = 2
    case renderingPreview = 3

    public var id: Int { rawValue }

    public var title: String {
        let isEn = HolmKitL10n.isEnglish()
        switch self {
        case .understandingIntent: return isEn ? "Understanding" : "理解意图"
        case .generatingStructure: return isEn ? "Generating" : "生成结构"
        case .validatingGates: return isEn ? "Validating" : "校验闸门"
        case .renderingPreview: return isEn ? "Preview" : "渲染预览"
        }
    }
}

/// Fixed, deterministic single-point refinement actions displayed on `GhostPreviewBanner`.
public enum GhostQuickRefineAction: String, CaseIterable, Sendable, Equatable, Identifiable {
    case compact
    case switchChart
    case simplify

    public var id: String { rawValue }

    public var label: String {
        let isEn = HolmKitL10n.isEnglish()
        switch self {
        case .compact: return isEn ? "Compact" : "更紧凑"
        case .switchChart: return isEn ? "Chart Style" : "换图表样式"
        case .simplify: return isEn ? "Simplify" : "简化字段"
        }
    }

    public var systemImage: String {
        switch self {
        case .compact: "rectangle.compress.vertical"
        case .switchChart: "chart.bar.xaxis"
        case .simplify: "line.3.horizontal.decrease.circle"
        }
    }

    public var instruction: String {
        switch self {
        case .compact:
            "压缩布局间距与次要副标题，优先使用紧凑网格与单行列表展示"
        case .switchChart:
            "在 bar → line → area → horizontal_bar 间循环切换图表样式，保持数据源与坐标轴不变"
        case .simplify:
            "精简非必填展示字段与冗余说明文本，不删除已有 Schema 持久化字段或存量数据"
        }
    }

    public func isEnabled(hasChart: Bool) -> Bool {
        switch self {
        case .switchChart: hasChart
        case .compact, .simplify: true
        }
    }

    public func helpText(hasChart: Bool) -> String {
        if self == .switchChart && !hasChart {
            return HolmKitL10n.isEnglish() ? "Current preview has no chart" : "当前预览不含图表"
        }
        return instruction
    }
}

/// Fixed-height, zero-layout-shift 4-stage progress bar for Shaper generation.
public struct ShaperStageProgressBar: View {
    public let currentStage: GhostShapeStage

    public init(currentStage: GhostShapeStage) {
        self.currentStage = currentStage
    }

    public var body: some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            ForEach(GhostShapeStage.allCases) { stage in
                let isDone = stage.rawValue < currentStage.rawValue
                let isCurrent = stage == currentStage
                VStack(spacing: 4) {
                    Capsule()
                        .fill(
                            isDone || isCurrent
                                ? DesignTokens.Brand.pineAccent
                                : Color.primary.opacity(0.10)
                        )
                        .frame(height: 3)
                    Text(stage.title)
                        .font(.caption2.weight(isCurrent ? .semibold : .regular))
                        .foregroundStyle(isCurrent ? .primary : .secondary)
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                }
                .frame(maxWidth: .infinity)
            }
        }
        .frame(height: 28)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(HolmKitL10n.isEnglish() ? "Shaping stage: \(currentStage.title)" : "塑形阶段：\(currentStage.title)")
    }
}

/// Pure deterministic diff summary formatter for Apple UI rendering from flat counts.
public enum GhostDiffSummaryFormatter: Sendable {
    public static func oneLineSummary(
        added: UInt32,
        modified: UInt32,
        moved: UInt32,
        removed: UInt32,
        schemaChanged: UInt32 = 0
    ) -> String {
        let isEn = HolmKitL10n.isEnglish()
        var parts: [String] = []
        if added > 0 { parts.append(isEn ? "+\(added) added" : "新增 \(added) 项") }
        if modified > 0 { parts.append(isEn ? "\(modified) modified" : "修改 \(modified) 项") }
        if moved > 0 { parts.append(isEn ? "\(moved) moved" : "移动 \(moved) 项") }
        if removed > 0 { parts.append(isEn ? "-\(removed) removed" : "移除 \(removed) 项") }
        if schemaChanged > 0 { parts.append(isEn ? "\(schemaChanged) schema" : "调整 \(schemaChanged) 项字段") }
        return parts.isEmpty ? (isEn ? "No changes" : "无变更") : parts.joined(separator: " · ")
    }
}

/// Docked bottom banner below the Shadow-DB Ghost preview Arena allowing users to inspect
/// real data, trigger deterministic quick refinements, hold-to-compare against the original
/// island view, and apply or discard changes.
///
/// Pure closure-driven view: intentionally holds no reference to `ShaperCoordinator`.
public struct GhostPreviewBanner: View {
    public let summary: String
    public let changeItems: [ChangeSummaryItem]
    public let canCompareOriginal: Bool
    public let isCompareLocked: Bool
    public let refinementRound: UInt32
    public let hasChart: Bool
    public let degradationNote: String?
    public let onQuickRefine: ((String) -> Void)?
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
        hasChart: Bool = false,
        degradationNote: String? = nil,
        onQuickRefine: ((String) -> Void)? = nil,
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
        self.hasChart = hasChart
        self.degradationNote = degradationNote
        self.onQuickRefine = onQuickRefine
        self.onHoldComparingChanged = onHoldComparingChanged
        self.onToggleCompareLock = onToggleCompareLock
        self.onApply = onApply
        self.onDiscard = onDiscard
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            if let trimmedNote = degradationNote?.trimmingCharacters(in: .whitespacesAndNewlines),
               !trimmedNote.isEmpty {
                HStack(spacing: 6) {
                    Image(systemName: "info.circle")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                    Text(trimmedNote)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, DesignTokens.Spacing.sm)
                .padding(.vertical, 5)
                .background(
                    Color.primary.opacity(0.04),
                    in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                )
                .help(trimmedNote)
                .accessibilityElement(children: .combine)
            }

            HStack(alignment: .center, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "theatermasks.fill")
                    .foregroundStyle(DesignTokens.Brand.pineAccent)

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(HolmKitL10n.isEnglish() ? "Sandbox Preview" : "沙箱效果预览")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(DesignTokens.Brand.inkPrimary)
                        if refinementRound > 0 {
                            Text(HolmKitL10n.isEnglish() ? "Round \(refinementRound + 1)" : "第 \(refinementRound + 1) 轮")
                                .font(.caption2.weight(.semibold).monospacedDigit())
                                .padding(.horizontal, 6)
                                .padding(.vertical, 1)
                                .background(DesignTokens.Brand.pineMist, in: Capsule())
                                .foregroundStyle(DesignTokens.Brand.pineAccent)
                        }
                    }
                    Text(summary)
                        .font(.caption)
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                        .lineLimit(1)
                        .help(summary)
                }

                Spacer(minLength: DesignTokens.Spacing.sm)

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
                    .tint(isCompareLocked ? DesignTokens.Brand.pineAccent : nil)
                    .help(isCompareLocked
                        ? (HolmKitL10n.isEnglish() ? "Unlock original comparison" : "取消锁定原版对照")
                        : (HolmKitL10n.isEnglish() ? "Lock original comparison" : "锁定对比原版视图"))
                    .accessibilityLabel(isCompareLocked
                        ? (HolmKitL10n.isEnglish() ? "Unlock original comparison" : "取消锁定原版对照")
                        : (HolmKitL10n.isEnglish() ? "Lock original comparison" : "锁定对比原版视图"))
                }

                Button(HolmKitL10n.isEnglish() ? "Discard" : "放弃", action: onDiscard)
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                Button(action: onApply) {
                    Text(HolmKitL10n.isEnglish() ? "Apply Changes" : "应用新版本")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(DesignTokens.Brand.pineForeground)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(DesignTokens.Brand.pineAccent, in: RoundedRectangle(cornerRadius: 7))
                }
                .buttonStyle(.plain)
            }

            if let onQuickRefine {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        ForEach(GhostQuickRefineAction.allCases) { action in
                            let enabled = action.isEnabled(hasChart: hasChart)
                            Button {
                                onQuickRefine(action.instruction)
                            } label: {
                                Label(action.label, systemImage: action.systemImage)
                                    .font(.caption.weight(.medium))
                                    .lineLimit(1)
                            }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            .disabled(!enabled)
                            .help(action.helpText(hasChart: hasChart))
                            .accessibilityLabel(action.label)
                            .accessibilityHint(action.helpText(hasChart: hasChart))
                        }
                    }
                }
            }

            if !changeItems.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        ForEach(changeItems) { item in
                            ChangeSummaryRow(item: item)
                                .padding(.horizontal, DesignTokens.Spacing.sm)
                                .padding(.vertical, DesignTokens.Spacing.xs)
                                .background(
                                    DesignTokens.cardBackground,
                                    in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                                )
                                .overlay(
                                    RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                                        .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                                )
                        }
                    }
                }
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background {
            ZStack {
                RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                    .fill(.regularMaterial)
                RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                    .fill(DesignTokens.Brand.cardSurface.opacity(0.96))
            }
        }
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.Brand.pineAccent.opacity(0.28), lineWidth: 1)
        )
        .shadow(color: Color.black.opacity(0.14), radius: 14, y: 5)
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
            Text(HolmKitL10n.isEnglish() ? "Hold to Compare" : "按住对比原版")
        }
        .font(.caption.weight(.medium))
        .foregroundStyle(isHoldComparing ? DesignTokens.Brand.pineForeground : DesignTokens.Brand.pineAccent)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(
            isHoldComparing ? DesignTokens.Brand.pineAccent : DesignTokens.Brand.cardSurface,
            in: Capsule()
        )
        .overlay(
            Capsule()
                .strokeBorder(
                    isHoldComparing ? DesignTokens.Brand.pineAccent : DesignTokens.Brand.hairlineBorder,
                    lineWidth: 1
                )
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
        .accessibilityLabel(HolmKitL10n.isEnglish() ? "Hold to Compare" : "按住对比原版")
        .accessibilityAddTraits(.isButton)
        .help(HolmKitL10n.isEnglish() ? "Hold to view original; release to return to sandbox preview" : "按住切换为原版视图，松手恢复沙箱预览")
    }
}
