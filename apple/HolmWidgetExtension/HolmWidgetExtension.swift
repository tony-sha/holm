import AppIntents
import HolmWidgetShared
import SwiftUI
import WidgetKit

struct HolmWidgetEntry: TimelineEntry {
    let date: Date
    let snapshot: WidgetSnapshot
    let isPlaceholder: Bool
}

struct HolmWidgetTimelineProvider: TimelineProvider {
    func placeholder(in context: Context) -> HolmWidgetEntry {
        HolmWidgetEntry(date: .now, snapshot: .placeholder, isPlaceholder: true)
    }

    func getSnapshot(in context: Context, completion: @escaping (HolmWidgetEntry) -> Void) {
        if let saved = WidgetSnapshotWriter.readSnapshot(), saved.pinnedIsland != nil {
            completion(HolmWidgetEntry(date: .now, snapshot: saved, isPlaceholder: false))
        } else {
            completion(HolmWidgetEntry(date: .now, snapshot: .placeholder, isPlaceholder: context.isPreview))
        }
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<HolmWidgetEntry>) -> Void) {
        let saved = WidgetSnapshotWriter.readSnapshot() ?? .empty()
        let entry = HolmWidgetEntry(date: .now, snapshot: saved, isPlaceholder: false)
        let nextRefresh = Calendar.current.date(byAdding: .minute, value: 30, to: .now) ?? .now.addingTimeInterval(1800)
        completion(Timeline(entries: [entry], policy: .after(nextRefresh)))
    }
}

struct HolmWidgetEntryView: View {
    @Environment(\.widgetFamily) private var family
    let entry: HolmWidgetEntry

    var body: some View {
        switch family {
        case .systemSmall:
            HolmSmallWidgetView(snapshot: entry.snapshot)
        case .systemMedium:
            HolmMediumWidgetView(snapshot: entry.snapshot)
        default:
            HolmSmallWidgetView(snapshot: entry.snapshot)
        }
    }
}

private struct HolmSmallWidgetView: View {
    let snapshot: WidgetSnapshot

    var body: some View {
        if let island = snapshot.pinnedIsland {
            let accent = widgetAccentColor(named: island.accent)
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 6) {
                    Image(systemName: island.icon)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(accent)
                    Text(island.name)
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                    Spacer(minLength: 0)
                }

                Spacer(minLength: 0)

                if let metric = island.metrics.first {
                    Text(metric.value)
                        .font(.title2.weight(.bold).monospacedDigit())
                        .foregroundStyle(accent)
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                    Text(metric.label)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                } else {
                    Text(island.pillText)
                        .font(.headline.weight(.semibold).monospacedDigit())
                        .foregroundStyle(accent)
                        .lineLimit(2)
                }

                if let progress = island.progress {
                    ProgressView(value: progress.ratio)
                        .tint(accent)
                }
            }
            .widgetURL(WidgetDeepLink.openIslandURL(islandId: island.id))
            .containerBackground(for: .widget) {
                Color(.systemBackground)
            }
        } else {
            emptyStateView
                .containerBackground(for: .widget) {
                    Color(.systemBackground)
                }
        }
    }

    private var emptyStateView: some View {
        VStack(alignment: .leading, spacing: 6) {
            Image(systemName: "circle.hexagongrid.fill")
                .font(.title3)
                .foregroundStyle(.tint)
            Spacer(minLength: 0)
            Text("打开 Holm")
                .font(.subheadline.weight(.semibold))
            Text("置顶常用小岛后即可在此查看")
                .font(.caption2)
                .foregroundStyle(.secondary)
                .lineLimit(2)
        }
        .widgetURL(URL(string: "holm://island/home"))
    }
}

private struct HolmMediumWidgetView: View {
    let snapshot: WidgetSnapshot

    var body: some View {
        if let island = snapshot.pinnedIsland {
            let accent = widgetAccentColor(named: island.accent)
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Image(systemName: island.icon)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(accent)
                        .frame(width: 24, height: 24)
                        .background(accent.opacity(0.14), in: RoundedRectangle(cornerRadius: 6))

                    VStack(alignment: .leading, spacing: 1) {
                        Text(island.name)
                            .font(.subheadline.weight(.semibold))
                            .lineLimit(1)
                        Text(island.pillText)
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }

                    Spacer(minLength: 4)

                    if let progress = island.progress {
                        Text("\(Int((progress.ratio * 100).rounded()))%")
                            .font(.caption.weight(.semibold).monospacedDigit())
                            .foregroundStyle(accent)
                    }
                }

                if !island.metrics.isEmpty {
                    HStack(spacing: 10) {
                        ForEach(Array(island.metrics.prefix(2).enumerated()), id: \.offset) { _, metric in
                            VStack(alignment: .leading, spacing: 2) {
                                Text(metric.label)
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                Text(metric.value)
                                    .font(.headline.monospacedDigit())
                                    .foregroundStyle(metricToneColor(metric.toneName, accent: accent))
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.8)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 6)
                            .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 8))
                        }
                    }
                }

                if let progress = island.progress {
                    ProgressView(value: progress.ratio)
                        .tint(accent)
                }

                HStack(spacing: 8) {
                    let actions = Array(island.quickActions.prefix(2))
                    if !actions.isEmpty {
                        ForEach(actions) { action in
                            Button(
                                intent: QuickLogIslandIntent(
                                    islandId: island.id,
                                    actionId: action.actionId,
                                    quickNote: action.label
                                )
                            ) {
                                HStack(spacing: 4) {
                                    if let icon = action.icon, !icon.isEmpty {
                                        Image(systemName: icon)
                                            .font(.caption2)
                                    }
                                    Text(action.label)
                                        .font(.caption.weight(.medium))
                                        .lineLimit(1)
                                }
                                .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.bordered)
                            .tint(accent)
                            .controlSize(.small)
                        }
                    } else if let url = WidgetDeepLink.quickLogURL(islandId: island.id) {
                        Link(destination: url) {
                            Label("快速记一笔", systemImage: "plus.circle.fill")
                                .font(.caption.weight(.medium))
                                .frame(maxWidth: .infinity)
                        }
                    }
                }
            }
            .widgetURL(WidgetDeepLink.openIslandURL(islandId: island.id))
            .containerBackground(for: .widget) {
                Color(.systemBackground)
            }
        } else {
            HStack(spacing: 12) {
                Image(systemName: "circle.hexagongrid.fill")
                    .font(.title2)
                    .foregroundStyle(.tint)
                VStack(alignment: .leading, spacing: 3) {
                    Text("Holm 小组件")
                        .font(.subheadline.weight(.semibold))
                    Text("打开 Holm 并置顶小岛后，即可在这里查看进度并 1 秒快记。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                }
                Spacer(minLength: 0)
            }
            .widgetURL(URL(string: "holm://island/home"))
            .containerBackground(for: .widget) {
                Color(.systemBackground)
            }
        }
    }
}

private func widgetAccentColor(named name: String) -> Color {
    switch name.lowercased() {
    case "teal", "mint": return .teal
    case "green", "sage": return .green
    case "orange", "amber": return .orange
    case "red", "rose", "coral": return .red
    case "pink": return .pink
    case "purple", "violet": return .purple
    case "blue", "sky": return .blue
    case "brown", "clay": return .brown
    default: return .indigo
    }
}

private func metricToneColor(_ toneName: String, accent: Color) -> Color {
    switch toneName.lowercased() {
    case "positive": return .green
    case "warning": return .orange
    case "critical": return .red
    case "neutral": return .primary
    default: return accent
    }
}

struct HolmStatusWidget: Widget {
    let kind: String = "dev.holm.app.widget.status"

    var body: some WidgetConfiguration {
        StaticConfiguration(kind: kind, provider: HolmWidgetTimelineProvider()) { entry in
            HolmWidgetEntryView(entry: entry)
        }
        .configurationDisplayName("Holm 小岛速览")
        .description("在桌面查看置顶小岛指标进度，并一键快速记录。")
        .supportedFamilies([.systemSmall, .systemMedium])
    }
}

@main
struct HolmWidgetBundle: WidgetBundle {
    var body: some Widget {
        HolmStatusWidget()
    }
}
