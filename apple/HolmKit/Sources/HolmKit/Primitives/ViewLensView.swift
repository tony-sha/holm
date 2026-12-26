import SwiftUI

/// Single-source-of-truth lens projection switcher (`[ 看板 | 四象限 | 书架 | 时间轴 | 列表 ]`).
/// Reuses one shared row dataset in memory — zero duplicate SQLite queries.
public struct HolmViewLensView: View {
    public let lenses: [ViewLensSpec]
    public let items: [ViewLensItem]
    public let cardLayout: MicroAtomNode?
    public let context: RenderContext
    public let onSelectItem: (@MainActor (ViewLensItem) -> Void)?

    @State private var selectedLensId: String
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        lenses: [ViewLensSpec],
        items: [ViewLensItem],
        cardLayout: MicroAtomNode? = nil,
        context: RenderContext,
        onSelectItem: (@MainActor (ViewLensItem) -> Void)? = nil
    ) {
        self.lenses = lenses
        self.items = items
        self.cardLayout = cardLayout
        self.context = context
        self.onSelectItem = onSelectItem
        let initial = lenses.first?.id ?? ViewLensMode.list.rawValue
        self._selectedLensId = State(initialValue: initial)
    }

    private var effectiveLenses: [ViewLensSpec] {
        if !lenses.isEmpty { return lenses }
        return ViewLensMode.allCases.map {
            ViewLensSpec(id: $0.rawValue, label: $0.localizedLabel, mode: $0)
        }
    }

    private var activeLens: ViewLensSpec {
        effectiveLenses.first(where: { $0.id == selectedLensId }) ?? effectiveLenses[0]
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let usesCustomTheme = themeSpec != .default

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.md) {
            // Compact top lens switcher
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(effectiveLenses) { lens in
                        let isSelected = lens.id == activeLens.id
                        Button {
                            selectLens(lens.id)
                        } label: {
                            HStack(spacing: 4) {
                                Image(systemName: lens.icon.map { IconRegistry.symbolName(for: $0) } ?? lens.mode.systemImage)
                                    .font(.caption2)
                                Text(lens.label)
                                    .font(.system(.caption, design: theme.bodyFontDesign, weight: isSelected ? .semibold : .medium))
                            }
                            .foregroundStyle(isSelected ? theme.accentForegroundColor : (usesCustomTheme ? theme.textSecondaryColor : .secondary))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(
                                isSelected ? theme.accentColor : (usesCustomTheme ? theme.subtleColor : DesignTokens.surfaceBackground),
                                in: Capsule()
                            )
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(lens.label)
                        .accessibilityValue(
                            isSelected
                                ? (HolmKitL10n.isEnglish() ? "Selected" : "已选中")
                                : (HolmKitL10n.isEnglish() ? "Not selected" : "未选中")
                        )
                        .accessibilityHint(
                            HolmKitL10n.isEnglish()
                                ? "Switches layout mode to \(lens.label)"
                                : "切换视图为\(lens.label)"
                        )
                        .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityLabel(HolmKitL10n.isEnglish() ? "View mode switcher" : "视图切换器")
                .accessibilityValue(activeLens.label)
            }
            .onKeyPress(.leftArrow) {
                stepLens(by: -1)
                return .handled
            }
            .onKeyPress(.rightArrow) {
                stepLens(by: 1)
                return .handled
            }

            // Projected view from the exact same `items` array (zero re-query)
            Group {
                switch activeLens.mode {
                case .kanban:
                    kanbanProjection(theme: theme)
                case .quadrant:
                    quadrantProjection
                case .shelf:
                    shelfProjection
                case .timeline:
                    timelineProjection
                case .list:
                    listProjection(theme: theme)
                }
            }
            .holmMotionAnimation(.easeInOut(duration: 0.18), value: activeLens.id)
        }
    }

    private func selectLens(_ id: String) {
        HolmReducedMotion.perform(.snappy(duration: 0.2), reduceMotion: reduceMotion) {
            selectedLensId = id
        }
    }

    private func stepLens(by delta: Int) {
        let list = effectiveLenses
        guard list.count > 1,
              let idx = list.firstIndex(where: { $0.id == activeLens.id }) else {
            return
        }
        let next = (idx + delta + list.count) % list.count
        selectLens(list[next].id)
    }

    private func kanbanProjection(theme: HolmResolvedTheme) -> some View {
        let orderedGroups = Array(NSOrderedSet(array: items.map(\.group))) as? [String] ?? []
        let columns = orderedGroups.map { group in
            KanbanColumnModel(key: group, label: group, count: items.filter { $0.group == group }.count)
        }
        let boardItems = items.map {
            KanbanItemModel(
                columnKey: $0.group,
                recordId: $0.id,
                title: $0.title,
                subtitle: $0.subtitle,
                trailing: $0.badge,
                onTap: $0.onTap
            )
        }
        return HolmKanbanBoardView(
            columns: columns,
            items: boardItems,
            tone: .accent,
            onMove: ActionInvocation(actionId: ""),
            context: context,
            onMoveItem: { _, _ in },
            onSelectItem: { picked in
                if let match = items.first(where: { $0.id == picked.recordId }) {
                    onSelectItem?(match)
                }
            }
        )
    }

    private var quadrantProjection: some View {
        let points = items.enumerated().map { idx, item in
            let defaultX = Double((idx * 37) % 100) / 100.0
            let defaultY = Double((idx * 53 + 20) % 100) / 100.0
            let x = item.xNorm ?? defaultX
            let y = item.yNorm ?? defaultY
            return QuadrantPointModel(
                recordId: item.id,
                label: item.title,
                xNorm: x,
                yNorm: y,
                rawX: x,
                rawY: y,
                onTap: item.onTap
            )
        }
        return HolmQuadrantBoardView(
            label: activeLens.label,
            points: points,
            context: context,
            onSelectPoint: { picked in
                if let match = items.first(where: { $0.id == picked.recordId }) {
                    onSelectItem?(match)
                }
            }
        )
    }

    private var shelfProjection: some View {
        let shelfItems = items.map {
            CoverItemModel(
                recordId: $0.id,
                title: $0.title,
                subtitle: $0.subtitle,
                coverAttachmentId: $0.coverAttachmentId,
                badge: $0.badge,
                onTap: $0.onTap
            )
        }
        let cache = context.store.localMediaCache
        return HolmCoverShelfView(
            columns: 3,
            tone: .accent,
            items: shelfItems,
            context: context,
            coverImageProvider: cache.map { c in { @Sendable id in c.loadThumbnailImage(attachmentId: id) } },
            onSelectItem: { picked in
                if let match = items.first(where: { $0.id == picked.recordId }) {
                    onSelectItem?(match)
                }
            }
        )
    }

    private var timelineProjection: some View {
        let entries = items.map {
            TimelineEntryModel(
                recordId: $0.id,
                dateLabel: $0.dateLabel ?? $0.group,
                title: $0.title,
                subtitle: $0.subtitle,
                badge: $0.badge,
                attachmentId: $0.coverAttachmentId
            )
        }
        let cache = context.store.localMediaCache
        return HolmTimelineView(
            props: TimelineProps(dateField: activeLens.dateField ?? "date", entries: entries),
            thumbnailLoader: cache.map { c in { id in c.loadThumbnailData(attachmentId: id) } },
            fullImageLoader: cache.map { c in { id in c.loadFullImageData(attachmentId: id) } }
        )
    }

    private func listProjection(theme: HolmResolvedTheme) -> some View {
        LazyVStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            if items.isEmpty {
                Text(HolmKitL10n.isEnglish() ? "No entries yet" : "暂无条目")
                    .font(.system(.footnote, design: theme.bodyFontDesign))
                    .foregroundStyle(theme.textSecondaryColor)
                    .frame(maxWidth: .infinity, minHeight: 80)
            } else {
                ForEach(items) { item in
                    Button {
                        guard !context.blocksBusinessInteraction else { return }
                        if let onSelectItem {
                            onSelectItem(item)
                        } else if let tap = item.onTap {
                            Task { await context.triggerAction(tap) }
                        }
                    } label: {
                        if let layout = cardLayout {
                            HolmMicroAtomView(
                                root: layout,
                                fieldValues: [
                                    "title": item.title,
                                    "subtitle": item.subtitle ?? "",
                                    "badge": item.badge ?? "",
                                    "group": item.group,
                                    "date": item.dateLabel ?? "",
                                ],
                                fallbackTone: item.badgeTone ?? .neutral,
                                thumbnailLoader: context.store.localMediaCache.map { c in { id in c.loadThumbnailData(attachmentId: id) } }
                            )
                            .padding(10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .holmThemedCard(theme: theme, radius: theme.radiusSM)
                        } else {
                            HStack(spacing: DesignTokens.Spacing.sm) {
                                if let icon = item.icon {
                                    Image(systemName: IconRegistry.symbolName(for: icon))
                                        .foregroundStyle(theme.accentColor)
                                }
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(item.title)
                                        .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .medium))
                                        .foregroundStyle(theme.textPrimaryColor)
                                    if let subtitle = item.subtitle, !subtitle.isEmpty {
                                        Text(subtitle)
                                            .font(.system(.caption, design: theme.bodyFontDesign))
                                            .foregroundStyle(theme.textSecondaryColor)
                                    }
                                }
                                Spacer()
                                if let badge = item.badge, !badge.isEmpty {
                                    Text(badge)
                                        .font(.system(.caption2, design: theme.bodyFontDesign, weight: .medium))
                                        .foregroundStyle(DesignTokens.toneColor(item.badgeTone ?? .accent, theme: theme))
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 2)
                                        .background(theme.subtleColor, in: Capsule())
                                }
                            }
                            .padding(.horizontal, 12)
                            .padding(.vertical, 10)
                            .background(theme.subtleColor, in: RoundedRectangle(cornerRadius: theme.radiusSM))
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityElement(children: .combine)
                    .accessibilityHint(HolmKitL10n.isEnglish() ? "Opens item details" : "打开此条目详情")
                }
            }
        }
    }
}
